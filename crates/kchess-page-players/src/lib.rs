//! Players: look up any Lichess player — their profile, whether they are
//! online, your record against them, their rating history, their record in a speed, and their
//! recent games and tournaments — and follow, challenge, message or watch them. A Chess.com
//! player is looked up too, with their rating, best rating and record in each speed (`chesscom`).
//! Or look a player up on FIDE's rating lists, for their FIDE ratings and history (`fide`).
//! Challenge opens Play on Lichess, Watch opens Watch and a tournament opens Tournaments, each
//! through the shell (`kchess_ui_nav::link`), never naming the page.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::space;
use kchess_ui::text;

mod cards;
mod chesscom;
mod fide;
mod message;
mod notes;
mod rating_speeds;
mod tournaments;

use kchess_contracts::calls;
use kchess_contracts::check::{MessageText, PresenceUsers, Username};
use kchess_contracts::types::{
    ActivityDay, Crosstable, GameSite, LeaderboardEntry, LichessGame, LichessRelation, PerfResult,
    PerfStats, PerfType, RelationAction, Reply, TopList, UserPresence,
};
use kchess_ui_app::loading::{Epoch, Loading, Turn};
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_app::prefs::ViewPreference;
use kchess_ui_nav::link::{Link, follow as follow_link};
use kchess_ui_nav::page::PageView;
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{FidePlayer, LeaderboardCategory, LeaderboardTitles, LichessUser};
use kchess_domain::perf::{Perf, Speed};
use kchess_ui::direction::h_flex;

use kchess_ui::icon;
use kchess_ui::theme::{Palette, radii};
use kchess_ui_app::core::AppCore;
use kchess_ui_board::game_rows::{RowDetail, game_row};
use kchess_ui_board::widgets::{self, Choice, Look};
use kchess_ui_data::player_search::{self, NameField, NameGroup, NameMatches, player_link};
use kchess_ui_data::rating_history::{Retry, has_points};
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, side_padding};
use message::MessageDialog;
use rating_speeds::RatingSpeeds;

fn titles() -> impl Iterator<Item = LeaderboardTitles> {
    LeaderboardTitles::ALL
        .iter()
        .copied()
        .filter(|title| !matches!(title, LeaderboardTitles::All | LeaderboardTitles::Titled))
}

/// Rating categories with a Lichess leaderboard: every one but correspondence.
fn board_perfs() -> impl Iterator<Item = Perf> {
    Perf::ALL
        .into_iter()
        .filter(|perf| *perf != Perf::Speed(Speed::Correspondence))
}

/// The rating categories with their names, in `PERF_TYPES` order.
fn perfs() -> impl Iterator<Item = (&'static str, &'static str)> {
    use kchess_domain::misc::constants::PERF_TYPES;
    use kchess_domain::records::ratings::perf_label;
    PERF_TYPES
        .iter()
        .map(|key| (*key, perf_label(key).unwrap_or(key)))
}

/// The rating category a key of `PERF_TYPES` (or of the leaderboard) names; blitz for any other.
fn perf_type(key: &str) -> PerfType {
    PerfType::ALL
        .iter()
        .copied()
        .find(|perf| perf.as_str() == key)
        .unwrap_or(PerfType::Blitz)
}

/// The speeds a player has games in, most played first.
fn played_perfs(profile: &LichessUser) -> Vec<(&'static str, &'static str)> {
    profile.played(perfs())
}

/// "12 h" or "40 min" of play.
fn hours(seconds: f64) -> String {
    let hours = seconds / 3600.;
    if hours >= 1. {
        format!("{} h", hours.round())
    } else {
        text::players::min(&((seconds / 60.).round()))
    }
}

fn local_date(millis: f64) -> String {
    kchess_ui::dates::local(millis)
        .map(|date| kchess_ui::locale::format(kchess_ui::locale::Form::Date, date.datetime()))
        .unwrap_or_else(|| "?".into())
}

/// The open player's actions, as their buttons offer them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Follow,
    Challenge,
    Message,
    Watch,
}

/// Follow a player with the active account.
fn follow(name: String, window: &mut Window, cx: &mut App) {
    kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| {
        accounts.follow(name, window, cx, |_, _, _| {})
    });
}

pub struct PlayersPage {
    /// Where players are looked up.
    site: GameSite,
    /// The Chess.com player open, when `site` is Chess.com.
    chesscom: Option<kchess_contracts::types::ChesscomPlayer>,
    /// The speed of the Chess.com player's record.
    chesscom_speed: kchess_contracts::types::ChesscomSpeed,
    /// The scroll of the list inside it, kept to the list (`widgets::nested_scroll`).
    list_scroll: widgets::NestedScroll,
    input: Entity<InputState>,
    profile: Option<LichessUser>,
    /// `UserPresence`, once known.
    status: Option<UserPresence>,
    perf: String,
    perf_select: Entity<SelectState<Vec<Choice>>>,
    stats: Option<PerfStats>,
    /// `stats`' load, in the chosen speed.
    stats_loading: Loading,
    /// `Crosstable` between the active account and the player.
    record: Option<Crosstable>,
    /// What could not be read beside the profile, so "none" is not implied.
    extras_failed: Vec<text::Message>,
    games: Option<Vec<LichessGame>>,
    games_error: bool,
    /// The tournaments they played and organised.
    events: tournaments::PlayerEvents,
    history: Entity<RatingSpeeds>,
    /// `ActivityDay`s, once Lichess sent them.
    days: Option<Vec<ActivityDay>>,
    days_error: bool,
    /// `LichessRelation` of the online account with the player; None without one to ask.
    relation: Option<LichessRelation>,
    /// The online account `record` and `relation` were read as, so switching accounts reads them
    /// again rather than showing another account's.
    extras_account: Option<String>,
    /// Each read of `record` and `relation`; answers to an older one are dropped.
    account_epoch: Epoch,
    /// The active account's private notes about the player; None until read.
    notes: Option<Vec<kchess_contracts::types::PlayerNote>>,
    notes_loading: Loading,
    /// Lichess refused the notes for want of a permission.
    /// The leaderboard shown while no player is open.
    board: Option<Vec<LeaderboardEntry>>,
    /// Every category's top ten, shown instead while All categories is chosen.
    tops: Option<Vec<TopList>>,
    /// `board`'s load.
    board_loading: Loading,
    board_perf: LeaderboardCategory,
    board_select: Entity<SelectState<Vec<Choice>>>,
    board_title: LeaderboardTitles,
    title_select: Entity<SelectState<Vec<Choice>>>,
    /// The `board_loading` request whose titles `title_select` offers.
    title_choices_for: Option<Turn>,
    /// `PlayerSuggestion`s for what is typed.
    names: NameMatches,
    /// Each lookup of a player: the profile, and the requests that follow from it, which count
    /// only while it is the latest.
    profile_loading: Loading,
    /// The search looks in FIDE's rating lists rather than among Lichess's players.
    fide_search: bool,
    /// The FIDE player open, in place of a Lichess one.
    fide: Option<FidePlayer>,
    /// Each lookup of a FIDE player: the card, and their history after it.
    fide_loading: Loading,
    fide_history: Entity<RatingSpeeds>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for PlayersPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PlayersPage {
    /// Typing a name looks it up; Return picks the row chosen, or the name typed.
    fn name_field(&mut self, field: NameField, window: &mut Window, cx: &mut Context<Self>) {
        match field {
            // The row chosen in the list under the field, or else the name typed.
            NameField::Entered(entered) if self.fide_search => self.enter_fide(entered, window, cx),
            NameField::Entered(Some(name)) => self.pick(name, window, cx),
            NameField::Entered(None) => self.lookup(None, window, cx),
            NameField::Changed => {
                // A message about what was typed before goes with it.
                self.profile_loading.clear_error();
                self.fide_loading.clear_error();
                if self.fide_search {
                    self.search_fide(cx)
                } else {
                    self.search_names(cx)
                }
            }
        }
    }

    /// A speed chosen for the record.
    fn perf_chosen(
        &mut self,
        _: Entity<SelectState<Vec<Choice>>>,
        event: &SelectEvent<Vec<Choice>>,
        cx: &mut Context<Self>,
    ) {
        if let SelectEvent::Confirm(Some(value)) = event
            && self.site == GameSite::Chesscom
        {
            self.choose_chesscom_speed(value, cx);
        } else if let SelectEvent::Confirm(Some(value)) = event
            && *value != self.perf.as_str()
        {
            self.perf = value.to_string();
            self.load_stats(cx);
        }
    }

    /// A speed chosen for the leaderboard, kept for next time.
    fn board_chosen(
        &mut self,
        _: Entity<SelectState<Vec<Choice>>>,
        event: &SelectEvent<Vec<Choice>>,
        cx: &mut Context<Self>,
    ) {
        if let SelectEvent::Confirm(Some(value)) = event
            && let Some(chosen) = LeaderboardCategory::from_key(value)
            && chosen != self.board_perf
        {
            self.board_perf = chosen;
            kchess_ui_app::prefs::set(cx, ViewPreference::LeaderboardPerf(Some(chosen)));
            self.load_board(cx);
        }
    }

    fn fide_search(cx: &mut Context<Self>) -> bool {
        kchess_ui_app::prefs::observe(cx, |prefs| {
            (
                prefs.players_recent.clone(),
                prefs.chesscom_players_recent.clone(),
            )
        });
        kchess_ui_app::prefs::get(cx).players_fide == Some(true)
    }

    fn relabel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = self.field_name();
        self.input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
        });
        self.board_select.update(cx, |select, cx| {
            kchess_ui::relabel::relabel_select(select, board_choices(), window, cx)
        });
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> PlayersPage {
        let fide_search = Self::fide_search(cx);
        let hint =
            [text::players::LICHESS_USERNAME, text::players::FIDE_PLAYER][usize::from(fide_search)];
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let perf_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let history =
            cx.new(|cx| RatingSpeeds::new(text::players::BUILT_FROM_THE_LAST_200_RATED, cx));
        let fide_history = cx.new(RatingSpeeds::fide);
        let accounts = kchess_ui_app::accounts::handle(cx);
        let board_perf = kchess_ui_app::prefs::get(cx)
            .leaderboard_perf
            .unwrap_or(LeaderboardCategory::Perf(Perf::Speed(Speed::Blitz)));
        let board_items = board_choices();
        let chosen = SharedString::from(board_perf.as_str());
        let board_select = cx.new(|cx| {
            let mut select = SelectState::new(board_items, None, window, cx);
            select.set_selected_value(&chosen, window, cx);
            select
        });
        let board_title = kchess_ui_app::prefs::get(cx)
            .leaderboard_title
            .unwrap_or(LeaderboardTitles::All);
        let title_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        kchess_ui::relabel::on_change(window, cx, Self::relabel);
        let subscriptions = vec![
            player_search::follow_name_field(
                &input,
                |page: &mut Self| &mut page.names,
                true,
                window,
                cx,
                Self::name_field,
            ),
            cx.subscribe(&perf_select, Self::perf_chosen),
            cx.subscribe(&board_select, Self::board_chosen),
            cx.subscribe(
                &title_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event
                        && let Some(filter) = LeaderboardTitles::from_key(value)
                    {
                        this.show_titles(filter, cx);
                    }
                },
            ),
            cx.observe(&accounts, |this, _, cx| {
                this.account_changed(cx);
                cx.notify();
            }),
        ];
        PlayersPage {
            site: GameSite::Lichess,
            chesscom: None,
            chesscom_speed: kchess_contracts::types::ChesscomSpeed::Blitz,
            list_scroll: widgets::NestedScroll::new(),
            input,
            profile: None,
            status: None,
            perf: "blitz".into(),
            perf_select,
            stats: None,
            stats_loading: Loading::default(),
            record: None,
            extras_failed: Vec::new(),
            games: None,
            games_error: false,
            events: tournaments::PlayerEvents::default(),
            history,
            days: None,
            days_error: false,
            relation: None,
            extras_account: None,
            account_epoch: Epoch::default(),
            notes: None,
            notes_loading: Loading::default(),
            board: None,
            tops: None,
            board_loading: Loading::default(),
            board_perf,
            board_select,
            board_title,
            title_select,
            title_choices_for: None,
            names: NameMatches::default(),
            profile_loading: Loading::default(),
            fide_search,
            fide: None,
            fide_loading: Loading::default(),
            fide_history,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
        .with_board(cx)
    }

    fn with_board(mut self, cx: &mut Context<Self>) -> Self {
        self.load_board(cx);
        self
    }

    /// The leaderboard of the chosen category, while no player is open.
    fn load_board(&mut self, cx: &mut Context<Self>) {
        self.board = None;
        self.tops = None;
        let LeaderboardCategory::Perf(perf) = self.board_perf else {
            let tops = cx.global::<AppCore>().lookup(calls::TopPlayers {});
            self.board_loading.load(
                cx,
                "players",
                |this: &mut Self| &mut this.board_loading,
                tops,
                |this, answer, _| this.tops = answer.ok(),
            );
            cx.notify();
            return;
        };
        let board = cx.global::<AppCore>().lookup(calls::Leaderboard {
            perf: perf_type(perf.key()),
        });
        self.board_loading.load(
            cx,
            "players",
            |this: &mut Self| &mut this.board_loading,
            board,
            |this, answer, cx| {
                this.board = answer.ok();
                kchess_ui::with_window(cx, Self::sync_title_choices);
            },
        );
        cx.notify();
    }

    /// The leaderboard of one category, chosen from All categories.
    fn show_category(&mut self, perf: Perf, window: &mut Window, cx: &mut Context<Self>) {
        let category = LeaderboardCategory::Perf(perf);
        let chosen = SharedString::from(category.as_str());
        self.board_select.update(cx, |select, cx| {
            select.set_selected_value(&chosen, window, cx)
        });
        self.board_perf = category;
        kchess_ui_app::prefs::set(cx, ViewPreference::LeaderboardPerf(Some(category)));
        self.load_board(cx);
    }

    /// Show only the leaderboard's players with `filter` (`all`, `titled` or one title).
    fn show_titles(&mut self, filter: LeaderboardTitles, cx: &mut Context<Self>) {
        if filter != self.board_title {
            self.board_title = filter;
            kchess_ui_app::prefs::set(cx, ViewPreference::LeaderboardTitle(Some(filter)));
            // The chosen filter is offered even when the board has none of its players.
            self.title_choices_for = None;
            kchess_ui::with_window(cx, Self::sync_title_choices);
            cx.notify();
        }
    }

    /// Offer the titles the loaded leaderboard has, each with how many of its players hold it:
    /// as it comes, and as the filter changes.
    fn sync_title_choices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(board) = &self.board else {
            return;
        };
        if self.title_choices_for == Some(self.board_loading.current()) {
            return;
        }
        self.title_choices_for = Some(self.board_loading.current());
        let items = title_choices(board, self.board_title);
        let chosen = SharedString::from(self.board_title.as_str());
        self.title_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&chosen, window, cx);
        });
    }

    /// Players whose names start with what is typed, once typing settles.
    fn search_names(&mut self, cx: &mut Context<Self>) {
        // Chess.com has no search to ask: only the names known here are offered.
        if self.site != GameSite::Lichess {
            self.names.forget();
            return;
        }
        let typed = self.input.read(cx).value().to_string();
        let shown = self.shown_name();
        self.names.search(
            &typed,
            shown.as_deref(),
            |page: &mut Self| &mut page.names,
            cx,
        );
    }

    /// A profile link opened elsewhere (`/players?name=`): look the Lichess player up, unless
    /// shown.
    #[doc(hidden)]
    pub fn show_player(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_fide(false, window, cx);
        self.choose_site(GameSite::Lichess, window, cx);
        let shown = self.profile.as_ref().map(|p| p.username.as_str());
        if shown.is_some_and(|shown| shown.eq_ignore_ascii_case(name)) {
            return;
        }
        let name = name.to_string();
        self.input
            .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
        self.lookup(Some(name), window, cx);
    }

    /// A name offered under the field: looked up on the site chosen.
    fn pick_name(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.site == GameSite::Lichess {
            return self.show_player(&name, window, cx);
        }
        self.input
            .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
        self.lookup_chesscom(name, window, cx);
    }

    /// Back from a player to the leaderboard: the profile, and any look-up still on its way, go,
    /// and the field is emptied for the next name.
    fn show_leaderboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_loading.stop();
        self.profile = None;
        self.fide_loading.stop();
        self.fide = None;
        self.names.clear();
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        if self.board.is_none() && self.tops.is_none() && !self.board_loading.busy() {
            self.load_board(cx);
        }
        cx.notify();
    }

    fn active_account(cx: &App) -> Option<String> {
        kchess_ui_app::accounts::handle(cx).read(cx).active(cx)
    }

    /// `lookup`: the profile first, then everything else about the player at once.
    fn lookup(&mut self, name: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let name = name.unwrap_or_else(|| self.input.read(cx).value().trim().to_string());
        if self.site == GameSite::Chesscom {
            return self.lookup_chesscom(name, window, cx);
        }
        if !kchess_ui_board::game::is_username(&name) {
            // This search replaces one still on its way: its answer would show that profile
            // under this error and put its name back in the box over what was typed.
            self.profile_loading.refuse(if name.is_empty() {
                text::players::ENTER_A_LICHESS_USERNAME
            } else {
                text::players::LICHESS_USERNAMES_ARE_230_LETTERS_DIGITS
            });
            cx.notify();
            return;
        }
        let turn = self.profile_loading.start();
        // A Lichess player replaces a FIDE one, and any look-up of one on its way.
        self.fide_loading.stop();
        self.fide = None;
        self.stats_loading.stop();
        self.stats = None;
        self.record = None;
        self.status = None;
        self.extras_failed.clear();
        self.games = None;
        self.games_error = false;
        self.events = tournaments::PlayerEvents::default();
        self.days = None;
        self.days_error = false;
        self.relation = None;
        self.account_epoch.invalidate();
        self.names.clear();
        self.history.update(cx, |history, cx| history.clear(cx));
        cx.notify();
        let profile = cx.global::<AppCore>().lookup(calls::Profile {
            username: Username(name.clone()),
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            let found = profile.await;
            this.update_in(cx, |this, window, cx| {
                if !this.profile_loading.settle(turn, "players", &found) {
                    return;
                }
                match found {
                    Ok(found) => this.found(found, window, cx),
                    Err(_) => this.profile = None,
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    fn found(&mut self, found: LichessUser, window: &mut Window, cx: &mut Context<Self>) {
        let username = found.username.clone();
        self.input.update(cx, |input, cx| {
            input.set_value(username.clone(), window, cx)
        });
        player_search::remember(GameSite::Lichess, &username, cx);
        let current = found.perfs.clone();
        self.history
            .update(cx, |history, cx| history.set_current(current, cx));
        let perfs = played_perfs(&found);
        self.perf = perfs.first().map_or("blitz", |(key, _)| key).to_string();
        let items: Vec<Choice> = perfs
            .iter()
            .map(|(key, label)| Choice::new(*key, *label))
            .collect();
        let perf = SharedString::from(self.perf.clone());
        self.perf_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&perf, window, cx);
        });
        self.profile = Some(found);
        self.load_stats(cx);
        self.load_extras(&username, cx);
        self.load_activity(cx);
        self.load_events(cx);
        self.load_days(&username, cx);
    }

    /// What the player did lately on Lichess.
    fn load_days(&mut self, username: &str, cx: &mut Context<Self>) {
        let epoch = self.profile_loading.current();
        let days = cx.global::<AppCore>().lookup(calls::Activity {
            username: Username(username.to_string()),
        });
        let task = cx.spawn(async move |this, cx| {
            let answer = days.await;
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(days) => this.days = Some(days),
                    Err(cause) => {
                        kchess_ui_app::loading::failure("players", &cause);
                        this.days_error = true;
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    /// Block or unblock the player as the online account; blocking asks first.
    fn toggle_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(username), Some(relation)) = (self.username(), self.relation) else {
            return;
        };
        let blocking = !relation.blocking;
        let account_epoch = self.account_epoch.current();
        let page = cx.entity().downgrade();
        let apply = move |window: &mut Window, cx: &mut App| {
            let page = page.clone();
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| {
                accounts.set_relation(
                    username.clone(),
                    if blocking {
                        RelationAction::Block
                    } else {
                        RelationAction::Unblock
                    },
                    window,
                    cx,
                    move |took, _, cx| {
                        if took {
                            page.update(cx, |page, cx| {
                                // Another account or player since: its relation is read anew.
                                if !page.account_epoch.is_current(account_epoch) {
                                    return;
                                }
                                let following = !blocking && relation.following;
                                page.relation = Some(LichessRelation {
                                    following,
                                    blocking,
                                });
                                cx.notify();
                            })
                            .ok();
                        }
                    },
                )
            });
        };
        if !blocking {
            apply(window, cx);
            return;
        }
        let name = self.username().unwrap_or_default();
        let account = Self::active_account(cx).unwrap_or_default();
        kchess_ui_board::widgets::confirm_danger(
            window,
            cx,
            text::players::block_2(&name),
            text::players::stops_seeing_their_messages_challenges_and(&account),
            text::players::BLOCK,
            apply,
        );
    }

    /// Your record against them, and whether they are online.
    fn load_extras(&mut self, username: &str, cx: &mut Context<Self>) {
        let epoch = self.profile_loading.current();
        let core = cx.global::<AppCore>().clone();
        self.load_account_extras(username, cx);
        let presence = core.lookup(calls::Presence {
            usernames: PresenceUsers(vec![username.to_string()]),
        });
        let key = username.to_lowercase();
        let task = cx.spawn(async move |this, cx| {
            let answer = presence.await;
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(report) => this.status = report.users.get(&key).cloned(),
                    Err(cause) => {
                        kchess_ui_app::loading::failure("players", &cause);
                        this.extras_failed.push(text::players::ONLINE_STATUS);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    /// The online account changed while a player is open: their record and relation were the
    /// other account's, so read them again as this one.
    fn account_changed(&mut self, cx: &mut Context<Self>) {
        let Some(username) = self.username() else {
            return;
        };
        let now = Self::active_account(cx);
        let same = match (&now, &self.extras_account) {
            (Some(now), Some(before)) => now.eq_ignore_ascii_case(before),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.load_account_extras(&username, cx);
        }
    }

    /// The online account's record against the player and how it stands with them on Lichess.
    fn load_account_extras(&mut self, username: &str, cx: &mut Context<Self>) {
        let account_epoch = self.account_epoch.start();
        self.record = None;
        self.relation = None;
        self.extras_failed
            .retain(|failed| *failed != text::players::YOUR_RECORD);
        self.extras_account = Self::active_account(cx);
        self.notes = None;
        self.notes_loading.stop();
        let Some(me) = self
            .extras_account
            .clone()
            .filter(|me| !me.eq_ignore_ascii_case(username))
        else {
            return;
        };
        // Kid mode on Lichess keeps no notes.
        if !kchess_ui_app::accounts::handle(cx).read(cx).kid_mode(cx) {
            self.load_notes(me.clone(), username, cx);
        }
        let core = cx.global::<AppCore>().clone();
        let relation = core.lookup(calls::Relation {
            account: Username(me.clone()),
            username: Username(username.to_string()),
        });
        let task = cx.spawn(async move |this, cx| {
            let answer = relation.await.warn_on_err();
            this.update(cx, |this, cx| {
                if this.account_epoch.is_current(account_epoch)
                    && let Some(Reply::Done(relation)) = answer
                {
                    this.relation = Some(relation);
                    cx.notify();
                }
            })
            .ok();
        });
        self.account_epoch.hold(task);
        let crosstable = core.lookup(calls::Crosstable {
            a: Username(me),
            b: Username(username.to_string()),
        });
        let task = cx.spawn(async move |this, cx| {
            let answer = crosstable.await;
            this.update(cx, |this, cx| {
                if !this.account_epoch.is_current(account_epoch) {
                    return;
                }
                match answer {
                    Ok(record) => this.record = Some(record),
                    Err(cause) => {
                        kchess_ui_app::loading::failure("players", &cause);
                        this.extras_failed.push(text::players::YOUR_RECORD);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.account_epoch.hold(task);
    }

    /// Their record in the chosen speed.
    fn load_stats(&mut self, cx: &mut Context<Self>) {
        let Some(username) = self.username() else {
            return;
        };
        self.stats = None;
        let stats = cx.global::<AppCore>().lookup(calls::PlayerPerf {
            username: Username(username),
            perf: perf_type(&self.perf),
        });
        self.stats_loading.load(
            cx,
            "players",
            |this: &mut Self| &mut this.stats_loading,
            stats,
            |this, answer, _| this.stats = answer.ok(),
        );
        cx.notify();
    }

    /// Lichess's rating history (or one rebuilt from their recent
    /// rated games when it sends none) and their recent games.
    fn load_activity(&mut self, cx: &mut Context<Self>) {
        let Some(username) = self.username() else {
            return;
        };
        let epoch = self.profile_loading.current();
        self.games = None;
        self.games_error = false;
        let core = cx.global::<AppCore>().clone();
        let games = core.lookup(calls::RecentGames {
            username: Username(username.clone()),
            rated: None,
        });
        let task = cx.spawn(async move |this, cx| {
            let answer = games.await;
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(games) => this.games = Some(games),
                    // Lichess sometimes answers "not found" for every player's games.
                    Err(cause) => {
                        kchess_ui_app::loading::failure("players", &cause);
                        this.games_error = true;
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
        let official = core.lookup(calls::RatingHistory {
            username: Username(username.clone()),
        });
        let task = cx.spawn(async move |this, cx| {
            let official = official.await.warn_on_err().unwrap_or_default();
            let rebuilt = if has_points(&official) {
                None
            } else {
                let rated = core.lookup(calls::RecentGames {
                    username: Username(username),
                    rated: Some(true),
                });
                let rated = rated.await.warn_on_err().unwrap_or_default();
                Some(kchess_domain::records::ratings::rating_series(
                    rated.iter().filter_map(LichessGame::rated_game),
                ))
            };
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                let withheld = this.withheld(cx);
                this.history.update(cx, |history, cx| {
                    history.set(official, rebuilt.unwrap_or_default(), cx);
                    history.set_withheld(withheld, cx);
                });
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    /// Rated games on the profile but nothing to chart: Lichess withheld the data.
    fn withheld(&self, cx: &mut Context<Self>) -> Option<(SharedString, Retry)> {
        let played = self
            .profile
            .as_ref()
            .is_some_and(|profile| !played_perfs(profile).is_empty());
        let page = cx.entity().downgrade();
        played.then(|| {
            let retry: Retry = Rc::new(move |_, cx| {
                page.update(cx, |page, cx| page.load_activity(cx)).ok();
            });
            (
                SharedString::from(text::players::LICHESS_ISNT_SENDING_THIS_PLAYERS_RATING),
                retry,
            )
        })
    }

    /// The player open on either site, as spelled there.
    fn shown_name(&self) -> Option<String> {
        self.username()
            .or_else(|| self.chesscom.as_ref().map(|player| player.username.clone()))
    }

    #[doc(hidden)]
    pub fn username(&self) -> Option<String> {
        self.profile
            .as_ref()
            .map(|profile| profile.username.clone())
    }

    /// Run an action as its button does, if it is still allowed.
    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        let Some(username) = self.username() else {
            return;
        };
        match action {
            Action::Follow => follow(username, window, cx),
            Action::Challenge => follow_link(Link::ChallengePlayer(username), window, cx),
            Action::Message => self.open_message(window, cx),
            // Lichess finds the game they are playing.
            Action::Watch => follow_link(Link::WatchPlayer(username), window, cx),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn show_profile(&mut self, profile: LichessUser, cx: &mut Context<Self>) {
        self.profile = Some(profile);
        cx.notify();
    }

    fn open_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if kchess_ui_app::accounts::handle(cx).read(cx).kid_mode(cx) {
            return;
        }
        let (Some(username), Some(account)) = (self.username(), Self::active_account(cx)) else {
            return;
        };
        let dialog = cx.new(|cx| MessageDialog::new(account, username.clone(), window, cx));
        let field = dialog.read(cx).text.clone();
        kchess_ui_board::widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title(text::players::message_3(&username))
                .w(DialogSize::Small)
                .child(dialog.clone())
        });
        window.defer(cx, move |window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx));
        });
    }
}

/// Whether a player with `title` passes the leaderboard's `filter`.
fn title_shown(filter: LeaderboardTitles, title: Option<&str>) -> bool {
    match filter {
        LeaderboardTitles::All => true,
        LeaderboardTitles::Titled => {
            title.is_some_and(|title| title != LeaderboardTitles::Bot.as_str())
        }
        filter => title == Some(filter.as_str()),
    }
}

/// The leaderboard's title filters: everyone, the titled, and each title its players hold, with
/// how many; `chosen` is kept even when none hold it.
fn title_choices(board: &[LeaderboardEntry], chosen: LeaderboardTitles) -> Vec<Choice> {
    let held = |filter: LeaderboardTitles| {
        board
            .iter()
            .filter(|entry| title_shown(filter, entry.title.as_deref()))
            .count()
    };
    let titled = held(LeaderboardTitles::Titled);
    let mut choices = vec![Choice::new(
        LeaderboardTitles::All.as_str(),
        text::players::ALL_PLAYERS,
    )];
    if titled > 0 || chosen == LeaderboardTitles::Titled {
        choices.push(Choice::new(
            LeaderboardTitles::Titled.as_str(),
            text::players::titled_2(titled),
        ));
    }
    choices.extend(titles().filter_map(|title| {
        let count = held(title);
        let name = title.as_str();
        (count > 0 || chosen == title).then(|| Choice::new(name, format!("{name} ({count})")))
    }));
    choices
}

impl Render for PlayersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let followed: Vec<String> = kchess_ui_app::accounts::handle(cx)
            .read(cx)
            .tracked()
            .into_iter()
            .map(|friend| friend.username)
            .collect();
        let search = self.search(&followed, cx, &palette);
        let narrow = !kchess_ui_nav::size_class::SizeClass::of_page(window).is_expanded_or_larger();
        let fide = self
            .fide
            .as_ref()
            .map(|player| self.fide_card(player, &palette));
        let body = self.profile.clone().map(|profile| {
            let profile_card = self.profile_card(&profile, cx, &palette);
            let record = self.record_card(&palette, cx);
            let notes = self.notes_card(&palette, cx);
            let games = self.games_card(cx, &palette);
            let events = self.events_card(cx, &palette);
            let days = self.days_card(narrow, &palette);
            if narrow {
                v_flex()
                    .gap(space::L)
                    .child(profile_card)
                    .child(record)
                    .children(notes)
                    .child(games)
                    .child(events)
                    .child(days)
            } else {
                // Record is a sidebar beside the profile and the games; activity runs under both.
                v_flex()
                    .gap(space::L)
                    .child(
                        h_flex()
                            .items_start()
                            .gap(space::L)
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(space::L)
                                    .child(profile_card)
                                    .child(games),
                            )
                            .child(
                                v_flex()
                                    .w(px(380.))
                                    .flex_none()
                                    .gap(space::L)
                                    .child(record)
                                    .child(events)
                                    .children(notes),
                            ),
                    )
                    .child(days)
            }
        });
        let body = body.or_else(|| {
            let player = self.chesscom.as_ref()?;
            let profile_card = self.chesscom_profile_card(player, &palette);
            let record = self.chesscom_record_card(player, &palette);
            Some(if narrow {
                v_flex().gap(space::L).child(profile_card).child(record)
            } else {
                h_flex()
                    .items_start()
                    .gap(space::L)
                    .child(div().flex_1().min_w_0().child(profile_card))
                    .child(div().w(px(380.)).flex_none().child(record))
            })
        });
        let open = self.profile.is_some() || self.fide.is_some();
        let board = (self.site == GameSite::Lichess && !open && kchess_ui_app::network::online(cx))
            .then(|| self.board_card(&palette, cx));
        div()
            .id("players-page")
            .track_focus(&self.focus)
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(space::L)
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(search)
                    .children(board)
                    .children(fide)
                    .children(body),
            )
    }
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::ActionInfo;
        match self {
            Action::Follow => ActionInfo::new(
                "players:follow",
                text::players::FOLLOW_PLAYER,
                "user-plus",
                "friend add",
            ),
            Action::Challenge => ActionInfo::new(
                "players:challenge",
                text::players::CHALLENGE,
                "swords",
                "play game invite",
            ),
            Action::Message => ActionInfo::new(
                "players:message",
                text::players::MESSAGE,
                "message-circle",
                "send write",
            ),
            Action::Watch => {
                ActionInfo::new("players:watch", text::PAGE_WATCH, "tv", "spectate game")
            }
        }
    }
}

impl PageView for PlayersPage {
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Players;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        PlayersPage::new(window, cx)
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.input.clone()]
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        let Some(username) = self.username() else {
            return Vec::new();
        };
        let accounts = kchess_ui_app::accounts::handle(cx).read(cx);
        let followed = accounts
            .all()
            .iter()
            .any(|account| account.username.eq_ignore_ascii_case(&username));
        let not_me = accounts
            .active(cx)
            .as_deref()
            .is_none_or(|me| !me.eq_ignore_ascii_case(&username));
        let mut actions = Vec::new();
        if !followed && !accounts.busy {
            actions.push(Action::Follow);
        }
        if !accounts.connected().is_empty() && not_me {
            actions.push(Action::Challenge);
            // Kid mode on Lichess allows no messages.
            if !accounts.kid_mode(cx) {
                actions.push(Action::Message);
            }
        }
        if self.status.as_ref().is_some_and(|status| status.playing) {
            actions.push(Action::Watch);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }
}

/// A player's profile on Players.
pub fn open_player(username: &str, window: &mut Window, cx: &mut App) {
    let username = username.to_string();
    kchess_ui_nav::shell::show::<PlayersPage>(window, cx, move |players, window, cx| {
        players.show_player(&username, window, cx)
    });
}

/// A FIDE player's card on Players, by their FIDE id.
pub fn open_fide_player(id: u64, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<PlayersPage>(window, cx, move |players, window, cx| {
        players.show_fide(id, window, cx)
    });
}

#[cfg(test)]
mod tests;

fn board_choices() -> Vec<Choice> {
    std::iter::once(Choice::new(
        LeaderboardCategory::Top.as_str(),
        text::players::ALL_CATEGORIES,
    ))
    .chain(board_perfs().map(|perf| Choice::new(perf.key(), text::speed_text(perf.label()))))
    .collect()
}
