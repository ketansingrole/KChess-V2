//! Finding and opening broadcasts: the search, a tournament and its rounds, leaving it, stepping
//! through its boards, and Analyse.

use super::draw::analyse_board;
use super::organise::ALL_ROUNDS;
use super::{Broadcasts, SEARCH_DELAY, want_covers};
use crate::core::AppCore;
use crate::widgets::Choice;
use crate::{Pending, WatchPage, origin_of};
use futures::FutureExt as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{BroadcastQuery, LichessId, Username};
use kchess_ui::text;
use std::time::Duration;

impl WatchPage {
    /// A search, once typing pauses.
    pub(crate) fn search(&mut self, cx: &mut Context<Self>) {
        let broadcasts = &mut self.broadcasts;
        let query = broadcasts.query.read(cx).value().trim().to_string();
        broadcasts.results.clear();
        cx.notify();
        if query.is_empty() {
            broadcasts.searching.stop();
            broadcasts._search = None;
            return;
        }
        broadcasts.directory.creator = None;
        self.find(query, 1, SEARCH_DELAY, cx);
    }

    /// Page `page` of a creator's broadcasts the search shows.
    pub(super) fn search_page(&mut self, page: u32, cx: &mut Context<Self>) {
        let query = self.broadcasts.query.read(cx).value().trim().to_string();
        self.find(query, page, Duration::ZERO, cx);
    }

    /// Broadcasts named by `query`, or made by "@name" (page `page` of theirs), after `delay`.
    fn find(&mut self, query: String, page: u32, delay: Duration, cx: &mut Context<Self>) {
        let broadcasts = &mut self.broadcasts;
        let turn = broadcasts.searching.start();
        let core = cx.global::<AppCore>().clone();
        let creator = query.strip_prefix('@').map(|name| name.trim().to_string());
        broadcasts._search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let answer = match &creator {
                Some(name) => core
                    .request(calls::build(|| {
                        Ok(calls::UserBroadcasts {
                            username: Username::new(name.clone())?,
                            page: Some(kchess_contracts::check::Bounded::new(u64::from(page))?),
                        })
                    }))
                    .await
                    .map(|page| (page.items.clone(), Some(page))),
                None => core
                    .request(calls::build(|| {
                        Ok(calls::Broadcasts {
                            query: Some(BroadcastQuery::new(query)?),
                        })
                    }))
                    .await
                    .map(|found| (found, None)),
            };
            this.update(cx, |this, cx| {
                let broadcasts = &mut this.broadcasts;
                if !broadcasts.searching.settle(turn, "watch", &answer) {
                    return;
                }
                if let Ok((found, page)) = answer {
                    want_covers(&found, cx);
                    broadcasts.results = found;
                    broadcasts.directory.creator = creator.zip(page);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// The broadcast round being followed, for the tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn broadcast_round(&self) -> String {
        self.broadcasts.round.clone()
    }

    /// Whether the account runs the open tournament, so its menu offers the organiser's tools,
    /// for the tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn organises_broadcast(&self, cx: &App) -> bool {
        self.broadcasts
            .tour
            .as_ref()
            .is_some_and(|tour| self.broadcasts.directory.owns(&tour.id, cx))
    }

    /// The broadcast board open, for the tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn broadcast_board(&self) -> String {
        self.broadcasts.selected.clone()
    }

    /// The tournament, at its default round (or the live one, or the last).
    pub(super) fn open_tour(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tour_at(id, None, String::new(), window, cx);
    }

    /// The tournament at `round` when it has that round (a link's), with `game` selected.
    pub(crate) fn open_tour_at(
        &mut self,
        id: String,
        wanted: Option<String>,
        game: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.broadcasts.redo = None;
        self.broadcasts.tabs.reset();
        self.stop(cx);
        self.check_owner(cx);
        let epoch = self.epoch.current();
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::BroadcastTour {
                id: LichessId::new(id)?,
            })
        }));
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.epoch.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(tour) => {
                        let linked = wanted
                            .as_ref()
                            .and_then(|wanted| tour.rounds.iter().find(|r| r.id == *wanted));
                        let round = linked
                            .or_else(|| kchess_games::broadcast::opening_round(&tour))
                            .map(|r| r.id.clone());
                        let linked = linked.is_some();
                        // Every live round at once, while there is more than none.
                        let all = tour
                            .rounds
                            .iter()
                            .any(|r| r.ongoing)
                            .then(|| Choice::new(ALL_ROUNDS, text::watch::ALL_LIVE_ROUNDS));
                        let items: Vec<Choice> = all
                            .into_iter()
                            .chain(tour.rounds.iter().map(|r| {
                                let label = if r.ongoing {
                                    text::watch::round_live(&r.name)
                                } else if r.finished {
                                    r.name.clone()
                                } else {
                                    text::watch::round_upcoming(&r.name)
                                };
                                Choice::new(r.id.clone(), label)
                            }))
                            .collect();
                        this.broadcasts
                            .round_select
                            .update(cx, |select, cx| select.set_items(items, window, cx));
                        this.broadcasts.tour = Some(tour);
                        if let Some(round) = round {
                            let game = if linked { game.clone() } else { String::new() };
                            this.open_round(round, game, window, cx);
                        }
                    }
                    Err(cause) => {
                        this.error = Some(kchess_ui_app::loading::failed("watch", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.epoch.hold(task);
    }

    /// A round's live feed; `game` stays selected once its board arrives.
    pub(crate) fn open_round(
        &mut self,
        round: String,
        game: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.target = None;
        let broadcasts = &mut self.broadcasts;
        broadcasts.round = round.clone();
        broadcasts.games.clear();
        broadcasts.clocks.clear();
        broadcasts.previews.clear();
        broadcasts.selected = game;
        broadcasts.ply = None;
        broadcasts.ended = false;
        let shown = SharedString::from(round.clone());
        broadcasts.round_select.update(cx, |select, cx| {
            select.set_selected_value(&shown, window, cx)
        });
        // Every live round: the tournament's, or its group's, in one feed.
        let whole = (round == ALL_ROUNDS).then(|| {
            let tour = broadcasts.tour.as_ref();
            (
                tour.map(|tour| tour.id.clone()).unwrap_or_default(),
                tour.and_then(|tour| tour.group.as_ref())
                    .map(|group| group.id.clone()),
            )
        });
        self.start_feed(
            Pending::Round,
            move |core| match whole {
                Some((tour, group)) => core
                    .request(calls::build(|| {
                        Ok(calls::WatchBroadcastTour {
                            tour_id: LichessId::new(tour)?,
                            group_id: group.map(LichessId::new).transpose()?,
                        })
                    }))
                    .boxed_local(),
                None => core
                    .request(calls::build(|| {
                        Ok(calls::WatchBroadcast {
                            round_id: LichessId::new(round)?,
                        })
                    }))
                    .boxed_local(),
            },
            |this, session, cx| {
                this.round_session = Some(session);
                this.replay_early(cx);
                this.broadcasts.redraw(cx);
            },
            |_| {},
            cx,
        );
    }

    pub(crate) fn leave_tour(&mut self, cx: &mut Context<Self>) {
        let broadcasts = &mut self.broadcasts;
        broadcasts.redo = None;
        broadcasts.tabs.reset();
        broadcasts.tour = None;
        broadcasts.round.clear();
        // No board stays selected: its keys belong to the tour just left.
        broadcasts.selected.clear();
        broadcasts.games.clear();
        broadcasts.clocks.clear();
        broadcasts.ended = false;
        self.stop(cx);
        // The engine searched the board left with the tour.
        self.engine_changed(cx);
    }

    /// A swipe steps out of a broadcast's board, then its tournament, before leaving the page;
    /// forward returns to what it left while that is still there.
    pub(crate) fn can_step(&self, direction: kchess_ui_nav::swipe::Direction) -> bool {
        if self.tab != crate::Tab::Broadcasts {
            return false;
        }
        let broadcasts = &self.broadcasts;
        if direction < 0 {
            return !broadcasts.selected.is_empty() || broadcasts.tour.is_some();
        }
        match &broadcasts.redo {
            Some((tour, game)) if !game.is_empty() => {
                broadcasts.tour.as_ref().map(|t| t.id.as_str()) == Some(tour.as_str())
                    && broadcasts.selected.is_empty()
                    && broadcasts.games.iter().any(|g| g.id == *game)
            }
            Some(_) => broadcasts.tour.is_none(),
            None => false,
        }
    }

    pub(crate) fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tour_id = |broadcasts: &Broadcasts| {
            broadcasts
                .tour
                .as_ref()
                .map(|tour| tour.id.clone())
                .unwrap_or_default()
        };
        if direction < 0 {
            let tour = tour_id(&self.broadcasts);
            if !self.broadcasts.selected.is_empty() {
                let game = std::mem::take(&mut self.broadcasts.selected);
                self.broadcasts.redo = Some((tour, game));
            } else if self.broadcasts.tour.is_some() {
                self.leave_tour(cx);
                self.broadcasts.redo = Some((tour, String::new()));
            }
        } else if let Some((tour, game)) = self.broadcasts.redo.take() {
            if game.is_empty() {
                self.open_tour(tour, window, cx);
            } else {
                self.broadcasts.select_game(game, cx);
            }
        }
        // The engine follows the board shown, as a card or Back does: a swipe out of a board left it
        // searching the board left, and one back into it showed it starting with nothing asked.
        self.engine_changed(cx);
        cx.notify();
    }

    /// Back from the board open to the round's boards.
    pub(crate) fn all_boards(&mut self, cx: &mut Context<Self>) {
        self.broadcasts.selected.clear();
        self.broadcasts.redo = None;
        self.broadcasts.return_to_game();
        self.engine_changed(cx);
    }

    /// The board open, on the analysis board at the move shown; once this page is no longer being
    /// updated, as leaving Watch tells it it is hidden.
    pub(crate) fn analyse_broadcast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(game) = self.broadcasts.current() else {
            return;
        };
        let pgn = game.pgn.clone();
        let origin = origin_of(&game.white, &game.black);
        let (ply, orientation) = (self.broadcasts.shown_ply(), self.broadcasts.orientation);
        window.defer(cx, move |window, cx| {
            analyse_board(pgn, ply, orientation, origin, window, cx)
        });
    }
}
