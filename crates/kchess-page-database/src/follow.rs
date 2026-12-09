//! What the page follows: the filters, order and fields it is shown with, and the databases on
//! this computer, with the one shown.

use super::search::{sort_key, sort_of, speed_of, structure_of};
use super::{DatabasePage, store};
use crate::game_db::{GameDbEvent, GameDbHandle};
use crate::live_game::Refused;
use crate::widgets::{self, Choice};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;
use kchess_contracts::types::{DatabaseInfo, GameDbSide};

impl DatabasePage {
    /// What the page follows: its filters, its order, its text filters and the databases.
    pub(super) fn subscribe(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let mut subscriptions = Self::subscribe_filters(
            &self.database_select,
            &self.side_select,
            &self.rating_select,
            &self.speed_select,
            &self.structure_select,
            cx,
        );
        subscriptions.extend(Self::subscribe_order(
            &self.sort_select,
            &self.size_select,
            cx,
        ));
        subscriptions.extend(Self::subscribe_inputs(
            [
                &self.player_input,
                &self.event_input,
                &self.from_input,
                &self.to_input,
                &self.min_moves_input,
                &self.max_moves_input,
                &self.material_input,
                &self.pieces_input,
            ],
            cx,
        ));
        subscriptions.extend(Self::follow_databases(window, cx));
        subscriptions
    }

    /// The filters' choices: the database, the side, the rating, the speed and the structure.
    fn subscribe_filters(
        database: &Entity<SelectState<Vec<Choice>>>,
        side: &Entity<SelectState<Vec<Choice>>>,
        rating: &Entity<SelectState<Vec<Choice>>>,
        speed: &Entity<SelectState<Vec<Choice>>>,
        structure: &Entity<SelectState<Vec<Choice>>>,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe(database, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.choose_database(value.to_string(), cx);
                }
            }),
            cx.subscribe(side, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.side = match value.as_ref() {
                        "white" => GameDbSide::White,
                        "black" => GameDbSide::Black,
                        _ => GameDbSide::Either,
                    };
                    this.reload(cx);
                }
            }),
            cx.subscribe(rating, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.min_elo = value.parse::<u32>().ok().filter(|elo| *elo > 0);
                    this.reload(cx);
                }
            }),
            cx.subscribe(speed, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.speed = speed_of(value);
                    this.reload(cx);
                }
            }),
            cx.subscribe(
                structure,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        this.structure = structure_of(value);
                        this.reload(cx);
                    }
                },
            ),
        ]
    }

    /// The order and the page's size, kept for the next time the page opens.
    fn subscribe_order(
        sort: &Entity<SelectState<Vec<Choice>>>,
        size: &Entity<SelectState<Vec<Choice>>>,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe(sort, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.sort = sort_of(value);
                    let key = sort_key(this.sort);
                    store(cx, |kept| kept.sort = Some(key.to_string()));
                    this.reload(cx);
                }
            }),
            cx.subscribe(size, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event
                    && let Ok(size) = value.parse::<usize>()
                {
                    this.page_size = size;
                    store(cx, |kept| kept.page_size = Some(size));
                    this.reload(cx);
                }
            }),
        ]
    }

    /// The text filters: typing keeps the last answer's games until the next one comes.
    fn subscribe_inputs(
        inputs: [&Entity<InputState>; 8],
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        inputs
            .into_iter()
            .map(|input| {
                cx.subscribe(input, |this, _, event: &InputEvent, cx| {
                    // Typing keeps the last answer's games until the next one comes, where a choice
                    // clears them (`reload`): cleared, they flashed the loading line at each key.
                    if let InputEvent::Change = event {
                        this.typed(cx);
                    }
                })
            })
            .collect()
    }

    /// Help lent again, and the databases: their list, their imports' progress and what each
    /// import, copy or tidy did.
    fn follow_databases(window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        // Opened as the app starts, the page asks before Lichess has answered whether a game is
        // in progress: refused, its games are listed once help is lent.
        let mut subscriptions = vec![Refused::watch(cx, |this| &mut this.refused, Self::load)];
        let databases = cx.global::<GameDbHandle>().0.clone();
        subscriptions.push(cx.observe_in(&databases, window, |this, _, window, cx| {
            this.sync_databases(window, cx);
            // The page draws the databases' import progress too, and a page is a cached view:
            // GPUI draws it again only when it is notified, whatever it read while drawing.
            cx.notify();
        }));
        subscriptions.push(cx.subscribe_in(
            &databases,
            window,
            |this, _, event: &GameDbEvent, window, cx| match event {
                GameDbEvent::PlayerInstalled { database, username } => {
                    this.show_database(database.clone(), username.clone(), window, cx)
                }
                GameDbEvent::LichessInstalled { database } => {
                    this.show_database(database.clone(), String::new(), window, cx)
                }
                GameDbEvent::Copied { database, added } => window.push_notification(
                    Notification::success(format!(
                        "{} copied to {}",
                        widgets::format_counted(*added as f64, "game", "games"),
                        database.name
                    )),
                    cx,
                ),
                // The page that asked (Tournaments, Watch) says so.
                GameDbEvent::TournamentDownloaded { .. }
                | GameDbEvent::BroadcastDownloaded { .. } => {}
                GameDbEvent::GamesDeleted { database, removed } if *removed > 0 => {
                    let database = database.clone();
                    window.push_notification(
                        widgets::action_notification(
                            Notification::new().title(format!(
                                "{} deleted",
                                widgets::format_counted(*removed as f64, "game", "games")
                            )),
                            "undo-delete-games",
                            "Undo",
                            move |_, cx| {
                                let db = cx.global::<GameDbHandle>().0.clone();
                                db.update(cx, |db, cx| db.restore_deleted(database.clone(), cx));
                            },
                        ),
                        cx,
                    );
                }
                GameDbEvent::GamesDeleted { .. } => {}
                GameDbEvent::GamesRestored { added } => window.push_notification(
                    Notification::success(format!(
                        "{} put back",
                        widgets::format_counted(*added as f64, "game", "games")
                    )),
                    cx,
                ),
                GameDbEvent::DuplicatesRemoved { removed } => window.push_notification(
                    Notification::success(format!(
                        "{} removed",
                        widgets::format_counted(*removed as f64, "duplicate", "duplicates")
                    )),
                    cx,
                ),
            },
        ));
        subscriptions
    }

    pub(super) fn databases<'a>(&self, cx: &'a App) -> &'a [DatabaseInfo] {
        cx.global::<GameDbHandle>().0.read(cx).databases(cx)
    }

    pub(super) fn shown_database<'a>(&self, cx: &'a App) -> Option<&'a DatabaseInfo> {
        let id = self.database.as_deref()?;
        self.databases(cx).iter().find(|info| info.id == id)
    }

    /// The picker follows the databases listed: one imported, renamed or deleted elsewhere
    /// joins, changes or leaves it, and a database gone is replaced by the first one left.
    pub(super) fn sync_databases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let listed: Vec<(String, String)> = self
            .databases(cx)
            .iter()
            .map(|info| (info.id.clone(), info.name.clone()))
            .collect();
        if listed == self.listed {
            // Its games changed: the same page is read again, the last one if it went.
            if self.edited(cx) != self.read_from {
                self.load(cx);
            }
            return;
        }
        self.listed = listed.clone();
        let chosen = self
            .database
            .clone()
            .filter(|id| listed.iter().any(|(listed, _)| listed == id))
            .or_else(|| listed.first().map(|(id, _)| id.clone()));
        let items: Vec<Choice> = listed
            .iter()
            .map(|(id, name)| Choice::new(id.clone(), name.clone()))
            .collect();
        self.database_select.update(cx, |state, cx| {
            state.set_items(items, window, cx);
            if let Some(id) = &chosen {
                state.set_selected_value(&SharedString::from(id.clone()), window, cx);
            }
        });
        // A database's count changed (an import added to it): its pages are read again too.
        self.database = chosen;
        self.reload(cx);
    }

    fn choose_database(&mut self, id: String, cx: &mut Context<Self>) {
        if self.database.as_deref() == Some(id.as_str()) {
            return;
        }
        let kept = id.clone();
        store(cx, |prefs| prefs.database = Some(kept));
        self.database = Some(id);
        self.reload(cx);
    }
}
