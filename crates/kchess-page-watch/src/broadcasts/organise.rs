//! Broadcasts beyond Lichess's featured list: its official ones, a creator's, and your own; a
//! tournament's games downloaded into a database; and running a broadcast of your own (the
//! event, its rounds, games sent to a round, a round reset).

use super::*;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::notification::Notification;
use kchess_contracts::check::Username;
use kchess_contracts::types::{
    BroadcastForm, BroadcastInfo, BroadcastPage, BroadcastRoundForm, BroadcastRoundRef,
    BroadcastScope, BroadcastSource, BroadcastSourceKind, BroadcastVisibility, MyBroadcastRound,
    Reply,
};
use kchess_ui_board::game_db::GameDbHandle;
use std::collections::HashSet;

/// Which broadcasts the directory lists.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum Filter {
    /// Lichess's featured list.
    #[default]
    Top,
    Official,
    /// The active account's.
    Mine,
}

/// The round choice that follows every live round of the tournament at once.
pub(super) const ALL_ROUNDS: &str = "all-live-rounds";

/// The lists beyond the featured one, and what the active account runs.
#[derive(Default)]
pub(super) struct Directory {
    pub(super) filter: Filter,
    official: Option<Vec<BroadcastSummary>>,
    /// The active account's broadcasts, a page at a time, with the rounds it may edit.
    mine: Option<BroadcastPage>,
    my_rounds: Vec<MyBroadcastRound>,
    /// Lichess asked the account to connect again before it lists its rounds.
    mine_reconnect: bool,
    reads: Loading,
    /// The tournaments the active account runs, and which account that is.
    owned: HashSet<String>,
    owner: Option<String>,
    /// A creator's search ("@name"): whose, and the page shown.
    pub(super) creator: Option<(String, BroadcastPage)>,
}

/// The active account, when one is connected.
pub(super) fn account(cx: &App) -> Option<String> {
    crate::accounts::handle(cx).read(cx).active(cx)
}

/// What a broadcast the account is in looks like in a list.
fn round_card(round: &MyBroadcastRound) -> BroadcastSummary {
    BroadcastSummary {
        players: None,
        tour_id: round.tour_id.clone(),
        tour_name: round.tour_name.clone(),
        description: None,
        image: None,
        round_id: Some(round.round_id.clone()),
        round_name: Some(round.round_name.clone()),
        ongoing: round.ongoing,
        starts_at: round.starts_at,
        section: if round.ongoing {
            BroadcastSection::Active
        } else if round.finished {
            BroadcastSection::Past
        } else {
            BroadcastSection::Upcoming
        },
    }
}

impl Directory {
    /// The broadcasts listed under Mine: the account's own, then those it was let into.
    pub(super) fn mine(&self) -> Vec<BroadcastSummary> {
        let mut list: Vec<BroadcastSummary> = self
            .mine
            .as_ref()
            .map(|page| page.items.clone())
            .unwrap_or_default();
        let first_page = self.mine.as_ref().is_none_or(|page| page.page <= 1);
        if first_page {
            for round in &self.my_rounds {
                if !list.iter().any(|item| item.tour_id == round.tour_id) {
                    list.push(round_card(round));
                }
            }
        }
        list
    }

    pub(super) fn official(&self) -> Option<&Vec<BroadcastSummary>> {
        self.official.as_ref()
    }

    pub(super) fn busy(&self) -> bool {
        self.reads.busy()
    }

    pub(super) fn error(&self) -> Option<&SharedString> {
        self.reads.error()
    }

    /// Whether the active account runs tournament `tour`.
    pub(super) fn owns(&self, tour: &str, cx: &App) -> bool {
        self.owner.is_some() && self.owner == account(cx) && self.owned.contains(tour)
    }

    /// The account's own tournaments and rounds it may edit: the account changed or they were
    /// never read.
    fn owned_out_of_date(&self, cx: &App) -> bool {
        self.owner != account(cx)
    }
}

impl WatchPage {
    /// Shows the broadcasts `filter` lists, reading them afresh.
    pub(super) fn choose_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.broadcasts.directory.filter = filter;
        match filter {
            Filter::Top => {
                self.broadcasts.directory.reads.stop();
                self.broadcasts.load(cx);
            }
            Filter::Official => {
                let call = cx.global::<AppCore>().request(calls::OfficialBroadcasts {});
                self.broadcasts.directory.reads.load(
                    cx,
                    "watch",
                    |this: &mut WatchPage| &mut this.broadcasts.directory.reads,
                    call,
                    |this, answer, _| {
                        if let Ok(list) = answer {
                            this.broadcasts.directory.official = Some(list);
                        }
                    },
                );
            }
            Filter::Mine => self.load_mine(1, cx),
        }
        cx.notify();
    }

    /// The account's broadcasts, page `page`, and the rounds it may edit.
    pub(super) fn load_mine(&mut self, page: u32, cx: &mut Context<Self>) {
        let Some(account) = account(cx) else {
            return;
        };
        let core = cx.global::<AppCore>().clone();
        let own = core.request(calls::UserBroadcasts {
            username: Username(account.clone()),
            page: Some(kchess_contracts::check::Bounded(u64::from(page))),
        });
        let rounds = core.request(calls::MyBroadcastRounds {
            account: Username(account.clone()),
        });
        let call = async move { own.await.map(|own| (own, rounds)) };
        self.broadcasts.directory.reads.load(
            cx,
            "watch",
            |this: &mut WatchPage| &mut this.broadcasts.directory.reads,
            call,
            move |this, answer, cx| {
                let Ok((own, rounds)) = answer else {
                    return;
                };
                let directory = &mut this.broadcasts.directory;
                if directory.owner.as_deref() != Some(account.as_str()) {
                    directory.owned.clear();
                }
                directory.owner = Some(account.clone());
                directory
                    .owned
                    .extend(own.items.iter().map(|item| item.tour_id.clone()));
                directory.mine = Some(own);
                this.adopt_my_rounds(rounds, cx);
            },
        );
    }

    /// Reads which rounds the account may edit, once they are answered: only while the list they
    /// came with is still the latest one asked for. Asked for one account, then another, the first
    /// account's rounds once arrived last and were listed and editable as the second's.
    fn adopt_my_rounds(
        &mut self,
        rounds: impl std::future::Future<
            Output = Result<Reply<Vec<MyBroadcastRound>>, kchess_contracts::CoreError>,
        > + 'static,
        cx: &mut Context<Self>,
    ) {
        let turn = self.broadcasts.directory.reads.current();
        cx.spawn(async move |this, cx| {
            let answer = rounds.await;
            this.update(cx, |this, cx| {
                let directory = &mut this.broadcasts.directory;
                if !directory.reads.is_current(turn) {
                    return;
                }
                match answer {
                    Ok(Reply::Done(rounds)) => {
                        directory.mine_reconnect = false;
                        directory.owned.extend(
                            rounds
                                .iter()
                                .filter(|round| round.writeable)
                                .map(|round| round.tour_id.clone()),
                        );
                        directory.my_rounds = rounds;
                    }
                    Ok(Reply::NeedsReconnect) => directory.mine_reconnect = true,
                    Err(cause) => directory
                        .reads
                        .show_error(kchess_ui_app::loading::failure("watch", &cause)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The account's tournaments, read once a tournament opens while they are out of date, so
    /// its organiser tools show.
    pub(super) fn check_owner(&mut self, cx: &mut Context<Self>) {
        if self.broadcasts.directory.owned_out_of_date(cx) && !self.broadcasts.directory.busy() {
            self.load_mine(1, cx);
        }
    }

    /// The directory's filter pills: Top, Official and, with an account, Mine.
    pub(super) fn filter_pills(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let mut filters = vec![Filter::Top, Filter::Official];
        if account(cx).is_some() {
            filters.push(Filter::Mine);
        }
        let selected = filters
            .iter()
            .position(|filter| *filter == self.broadcasts.directory.filter)
            .unwrap_or(0);
        let pills = filters
            .iter()
            .map(|filter| widgets::Pill {
                icon: None,
                label: SharedString::new_static(match filter {
                    Filter::Top => "Top",
                    Filter::Official => "Official",
                    Filter::Mine => "Mine",
                }),
                badge: None,
                disabled: false,
            })
            .collect();
        let page = cx.entity().downgrade();
        widgets::header_pills(
            "broadcast-filter",
            pills,
            selected,
            move |index, _, cx| {
                let filter = filters[index];
                page.update(cx, |this, cx| this.choose_filter(filter, cx))
                    .ok();
            },
            palette,
        )
        .into_any_element()
    }

    /// Mine's notices: Lichess wants the account connected again, or it has no broadcast yet.
    pub(super) fn mine_notice(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let directory = &self.broadcasts.directory;
        if directory.mine_reconnect {
            let account = account(cx).unwrap_or_default();
            return Some(
                widgets::reconnect_banner(
                    "broadcast-mine-reconnect",
                    format!("Connect @{account} again to allow running broadcasts"),
                    false,
                )
                .into_any_element(),
            );
        }
        (directory.mine.is_some() && directory.mine().is_empty()).then(|| {
            widgets::empty_state(icon("radio"), "No broadcasts yet", None, palette)
                .child(self.new_broadcast_button(cx))
                .into_any_element()
        })
    }

    /// Mine's or a creator's pages, when there is more than one.
    pub(super) fn creator_pager(&self, mine: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let directory = &self.broadcasts.directory;
        let page = if mine {
            directory.mine.as_ref()?
        } else {
            &directory.creator.as_ref()?.1
        };
        (page.pages > 1).then(|| {
            widgets::pager(
                if mine {
                    "broadcast-mine-pages"
                } else {
                    "broadcast-creator-pages"
                },
                page.page.saturating_sub(1) as usize,
                page.pages as usize,
                cx.listener(move |this, page: &usize, _, cx| {
                    let page = *page as u32 + 1;
                    if mine {
                        this.load_mine(page, cx);
                    } else {
                        this.search_page(page, cx);
                    }
                }),
            )
            .into_any_element()
        })
    }

    /// New broadcast, for the active account.
    pub(super) fn new_broadcast_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("broadcast-new")
            .small()
            .outline()
            .icon(icon("plus"))
            .label("New broadcast")
            .on_click(cx.listener(|this, _, window, cx| this.edit_event(false, window, cx)))
    }

    /// The open tournament's menu: its downloads and, for its organiser, its tools.
    pub(super) fn tour_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tour = self.broadcasts.tour.as_ref()?;
        let owner = self.broadcasts.directory.owns(&tour.id, cx);
        let round = Some(self.broadcasts.round.clone())
            .filter(|round| !round.is_empty() && round != ALL_ROUNDS);
        let page = cx.entity().downgrade();
        Some(
            Button::new("broadcast-menu")
                .ghost()
                .small()
                .icon(icon("ellipsis"))
                .accessibility_label("Broadcast")
                .dropdown_menu(move |menu, _, _| {
                    let act = |action: fn(&mut WatchPage, &mut Window, &mut Context<WatchPage>)| {
                        let page = page.clone();
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            page.update(cx, |this, cx| action(this, window, cx)).ok();
                        }
                    };
                    let mut menu = menu;
                    if round.is_some() {
                        menu = menu.item(PopupMenuItem::new("Download round").on_click(act(
                            |this, window, cx| this.download(BroadcastScope::Round, window, cx),
                        )));
                    }
                    menu = menu.item(PopupMenuItem::new("Download event").on_click(act(
                        |this, window, cx| this.download(BroadcastScope::Tour, window, cx),
                    )));
                    if owner {
                        menu = menu
                            .separator()
                            .item(PopupMenuItem::new("Edit event").on_click(act(
                                |this, window, cx| this.edit_event(true, window, cx),
                            )))
                            .item(PopupMenuItem::new("Add round").on_click(act(
                                |this, window, cx| this.edit_round(false, window, cx),
                            )));
                        if round.is_some() {
                            menu = menu
                                .item(PopupMenuItem::new("Edit round").on_click(act(
                                    |this, window, cx| this.edit_round(true, window, cx),
                                )))
                                .item(
                                    PopupMenuItem::new("Send games").on_click(act(
                                        |this, window, cx| this.send_games(window, cx),
                                    )),
                                )
                                .item(PopupMenuItem::new("Reset round").on_click(act(
                                    |this, window, cx| this.reset_round(window, cx),
                                )));
                        }
                    }
                    menu
                })
                .into_any_element(),
        )
    }

    /// The open round's games, or every round's, into a database the person picks.
    fn download(&mut self, scope: BroadcastScope, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tour) = self.broadcasts.tour.as_ref() else {
            return;
        };
        let (id, name) = match scope {
            BroadcastScope::Round => {
                let round = self.broadcasts.round.clone();
                let name = tour.rounds.iter().find(|r| r.id == round).map_or_else(
                    || tour.name.clone(),
                    |r| format!("{} {}", tour.name, r.name),
                );
                (round, name)
            }
            BroadcastScope::Tour => (tour.id.clone(), tour.name.clone()),
        };
        let ask = kchess_ui_board::database_target::Ask {
            title: "Download games",
            choices: kchess_ui_board::database_target::targets(
                cx.global::<GameDbHandle>().0.read(cx).databases(cx),
                None,
            ),
            kind: "Database",
            first: None,
            name,
            confirm: "Download".to_string(),
            glyph: "download",
        };
        kchess_ui_board::database_target::open(ask, window, cx, move |into, name, _, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            db.update(cx, |db, cx| {
                db.install_broadcast(scope, id.clone(), into.clone(), name.clone(), cx)
            });
        });
    }

    /// The event form: a new broadcast, or the open one's (`editing`).
    fn edit_event(&mut self, editing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = account(cx) else {
            return;
        };
        let tour = if editing {
            let Some(tour) = self.broadcasts.tour.clone() else {
                return;
            };
            Some(tour)
        } else {
            None
        };
        let page = cx.entity().downgrade();
        let title = if editing {
            "Edit event"
        } else {
            "New broadcast"
        };
        let dialog = cx.new(|cx| EventDialog::new(page, account, tour, window, cx));
        widgets::open_dialog(window, cx, move |dialog_box, _, _| {
            dialog_box.title(title).w(px(520.)).child(dialog.clone())
        });
    }

    /// The round form: a new round of the open tournament, or the open round (`editing`).
    fn edit_round(&mut self, editing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(account), Some(tour)) = (account(cx), self.broadcasts.tour.as_ref()) else {
            return;
        };
        let round = if editing {
            let round = self.broadcasts.round.clone();
            let Some(round) = tour.rounds.iter().find(|r| r.id == round).cloned() else {
                return;
            };
            Some(round)
        } else {
            None
        };
        let page = cx.entity().downgrade();
        let tour = tour.id.clone();
        let title = if editing { "Edit round" } else { "Add round" };
        let dialog = cx.new(|cx| RoundDialog::new(page, account, tour, round, window, cx));
        widgets::open_dialog(window, cx, move |dialog_box, _, _| {
            dialog_box.title(title).w(px(480.)).child(dialog.clone())
        });
    }

    /// Games as PGN sent to the open round.
    fn send_games(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = account(cx) else {
            return;
        };
        let round = self.broadcasts.round.clone();
        kchess_ui_board::broadcast_push::open(account, Some(round), None, window, cx);
    }

    /// Asks, then removes every game of the open round.
    fn reset_round(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(account), Some(tour)) = (account(cx), self.broadcasts.tour.as_ref()) else {
            return;
        };
        let round = self.broadcasts.round.clone();
        let name = tour
            .rounds
            .iter()
            .find(|r| r.id == round)
            .map_or_else(String::new, |r| r.name.clone());
        let tour = tour.id.clone();
        let page = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            "Reset round?",
            format!("Every game of {name} is removed from Lichess."),
            "Reset",
            move |window, cx| {
                let reset = cx.global::<AppCore>().request(calls::ResetBroadcastRound {
                    account: Username(account.clone()),
                    round_id: LichessId(round.clone()),
                });
                let (page, tour, round) = (page.clone(), tour.clone(), round.clone());
                let account = account.clone();
                window
                    .spawn(cx, async move |cx| {
                        let answer = reset.await;
                        cx.update(|window, cx| match answer {
                            Ok(Reply::Done(_)) => {
                                window.push_notification("Round reset", cx);
                                page.update(cx, |this, cx| {
                                    this.open_tour_at(tour, Some(round), String::new(), window, cx)
                                })
                                .ok();
                            }
                            Ok(Reply::NeedsReconnect) => window.push_notification(
                                Notification::error(format!(
                                    "Connect @{account} again to allow running broadcasts"
                                ))
                                .title("Lichess needs a new permission"),
                                cx,
                            ),
                            Err(cause) => window.push_notification(
                                Notification::error(kchess_ui_app::loading::failure(
                                    "watch", &cause,
                                ))
                                .title("Could not reset the round"),
                                cx,
                            ),
                        })
                        .ok();
                    })
                    .detach();
            },
        );
    }

    /// A tournament the account just made or changed: it is the account's, and opens.
    fn adopt_tour(
        &mut self,
        tour: String,
        round: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.broadcasts.directory.owned.insert(tour.clone());
        if self.broadcasts.directory.owner.is_none() {
            self.broadcasts.directory.owner = account(cx);
        }
        self.open_tour_at(tour, round, String::new(), window, cx);
    }
}

/// A one-line field of a form.
fn line(
    window: &mut Window,
    cx: &mut App,
    value: Option<String>,
    placeholder: &'static str,
) -> Entity<InputState> {
    cx.new(|cx| {
        let state = InputState::new(window, cx).placeholder(placeholder);
        match value {
            Some(value) => state.default_value(value),
            None => state,
        }
    })
}

/// A choice of a form, `chosen` at first.
fn choices(
    items: Vec<Choice>,
    chosen: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SelectState<Vec<Choice>>> {
    let state = cx.new(|cx| SelectState::new(items, None, window, cx));
    if let Some(chosen) = chosen {
        let chosen = SharedString::from(chosen.to_string());
        state.update(cx, |state, cx| {
            state.set_selected_value(&chosen, window, cx)
        });
    }
    state
}

/// A field's text, trimmed; `None` when empty.
fn text(state: &Entity<InputState>, cx: &App) -> Option<String> {
    Some(state.read(cx).value().trim().to_string()).filter(|text| !text.is_empty())
}

/// A switch with its label before it.
fn switch_row(
    id: &'static str,
    label: &'static str,
    on: bool,
    toggle: impl Fn(&mut EventDialog, bool) + 'static,
    cx: &mut Context<EventDialog>,
) -> Div {
    h_flex()
        .justify_between()
        .text_size(px(14.))
        .child(label)
        .child(
            Switch::new(id)
                .large()
                .checked(on)
                .accessibility_label(label)
                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                    toggle(this, *on);
                    cx.notify();
                })),
        )
}

/// A broadcast's event: its name, what it says of itself, who sees it and what it shows.
pub(super) struct EventDialog {
    page: WeakEntity<WatchPage>,
    account: String,
    /// The tournament being changed: Lichess empties what an edit leaves out, so what the form
    /// does not show is sent back as it was.
    editing: Option<BroadcastTourDetail>,
    name: Entity<InputState>,
    format: Entity<InputState>,
    location: Entity<InputState>,
    time_control: Entity<InputState>,
    website: Entity<InputState>,
    description: Entity<TextareaState>,
    visibility: Entity<SelectState<Vec<Choice>>>,
    show_scores: bool,
    show_rating_diffs: bool,
    team_table: bool,
    saving: Loading,
    reconnect: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventDialog {
    fn new(
        page: WeakEntity<WatchPage>,
        account: String,
        editing: Option<BroadcastTourDetail>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let info = editing
            .as_ref()
            .map(|tour| tour.info.clone())
            .unwrap_or_default();
        let name = line(window, cx, editing.as_ref().map(|t| t.name.clone()), "Name");
        let format = line(window, cx, info.format.clone(), "Format");
        let location = line(window, cx, info.location.clone(), "Location");
        let time_control = line(window, cx, info.time_control.clone(), "Time control");
        let website = line(window, cx, info.website.clone(), "Website");
        let description = cx.new(|cx| {
            let state = TextareaState::new(window, cx)
                .rows(3)
                .placeholder("Description");
            match editing.as_ref().and_then(|t| t.description.clone()) {
                Some(text) => state.default_value(text),
                None => state,
            }
        });
        // Lichess does not say who sees a broadcast: an edit asks again rather than make a
        // private one public.
        let visibility = choices(
            vec![
                Choice::new(BroadcastVisibility::Public.as_str(), "Everyone"),
                Choice::new(
                    BroadcastVisibility::Unlisted.as_str(),
                    "Anyone with the link",
                ),
                Choice::new(BroadcastVisibility::Private.as_str(), "Only you"),
            ],
            editing
                .is_none()
                .then_some(BroadcastVisibility::Public.as_str()),
            window,
            cx,
        );
        let subscriptions = vec![
            cx.observe(&name, |_, _, cx| cx.notify()),
            cx.observe(&visibility, |_, _, cx| cx.notify()),
        ];
        EventDialog {
            page,
            account,
            team_table: editing.as_ref().is_some_and(|tour| tour.team_table),
            editing,
            name,
            format,
            location,
            time_control,
            website,
            description,
            visibility,
            show_scores: true,
            show_rating_diffs: true,
            saving: Loading::default(),
            reconnect: false,
            _subscriptions: subscriptions,
        }
    }

    fn visibility(&self, cx: &App) -> Option<BroadcastVisibility> {
        let chosen = self.visibility.read(cx).selected_value()?;
        BroadcastVisibility::ALL
            .iter()
            .copied()
            .find(|visibility| visibility.as_str() == chosen.as_ref())
    }

    fn form(&self, cx: &App) -> Option<BroadcastForm> {
        let kept = self
            .editing
            .as_ref()
            .map(|tour| tour.info.clone())
            .unwrap_or_default();
        let description = self.description.read(cx).value().trim().to_string();
        Some(BroadcastForm {
            name: text(&self.name, cx)?,
            info: BroadcastInfo {
                format: text(&self.format, cx),
                location: text(&self.location, cx),
                time_control: text(&self.time_control, cx),
                website: text(&self.website, cx),
                ..kept
            },
            description: (!description.is_empty()).then_some(description),
            show_scores: self.show_scores,
            show_rating_diffs: self.show_rating_diffs,
            team_table: self.team_table,
            visibility: self.visibility(cx)?,
        })
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.form(cx) else {
            return;
        };
        if self.saving.busy() {
            return;
        }
        let turn = self.saving.start();
        self.reconnect = false;
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let account = Username(self.account.clone());
        let editing = self.editing.as_ref().map(|tour| tour.id.clone());
        let save = async move {
            match editing {
                Some(id) => core
                    .request(calls::UpdateBroadcast {
                        account,
                        tour_id: LichessId(id.clone()),
                        form,
                    })
                    .await
                    .map(|reply| match reply {
                        Reply::Done(_) => Reply::Done(id),
                        Reply::NeedsReconnect => Reply::NeedsReconnect,
                    }),
                None => core
                    .request(calls::CreateBroadcast { account, form })
                    .await
                    .map(|reply| match reply {
                        Reply::Done(tour) => Reply::Done(tour.id),
                        Reply::NeedsReconnect => Reply::NeedsReconnect,
                    }),
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = save.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle(turn, "watch", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(tour)) => {
                        window.close_dialog(cx);
                        this.page
                            .update(cx, |page, cx| page.adopt_tour(tour, None, window, cx))
                            .ok();
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for EventDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let ready = self.form(cx).is_some();
        let field = |label: &'static str, state: &Entity<InputState>| {
            widgets::field(label, Input::new(state).aria_label(label), None, &palette)
        };
        let pair = |a: Div, b: Div| h_flex().gap(px(16.)).child(a.flex_1()).child(b.flex_1());
        let editing = self.editing.is_some();
        v_flex()
            .gap(px(14.))
            .child(field("Name", &self.name))
            .child(pair(
                field("Format", &self.format),
                field("Location", &self.location),
            ))
            .child(pair(
                field("Time control", &self.time_control),
                field("Website", &self.website),
            ))
            .child(widgets::field(
                "Description",
                Textarea::new(&self.description).aria_label("Description"),
                None,
                &palette,
            ))
            .child(widgets::field(
                "Who can see it",
                Select::new(&self.visibility)
                    .accessibility_label("Who can see it")
                    .placeholder("Choose who can see it"),
                None,
                &palette,
            ))
            .child(switch_row(
                "broadcast-scores",
                "Show scores",
                self.show_scores,
                |this, on| this.show_scores = on,
                cx,
            ))
            .child(switch_row(
                "broadcast-rating-diffs",
                "Show rating changes",
                self.show_rating_diffs,
                |this, on| this.show_rating_diffs = on,
                cx,
            ))
            .child(switch_row(
                "broadcast-team-table",
                "Team standings",
                self.team_table,
                |this, on| this.team_table = on,
                cx,
            ))
            .when(self.reconnect, |form| {
                form.child(widgets::reconnect_banner(
                    "broadcast-event-reconnect",
                    format!(
                        "Connect @{} again to allow running broadcasts",
                        self.account
                    ),
                    true,
                ))
            })
            .child(widgets::dialog_footer(
                self.saving
                    .error()
                    .cloned()
                    .map(|error| ("broadcast-event-error", error)),
                None,
                [
                    Button::new("broadcast-event-cancel")
                        .ghost()
                        .label("Cancel")
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("broadcast-event-save")
                        .primary()
                        .icon(icon(if editing { "check" } else { "plus" }))
                        .label(if editing { "Save" } else { "Create broadcast" })
                        .loading(self.saving.busy())
                        .disabled(!ready || self.saving.busy())
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}

/// An edit's source choice that leaves the round's source as it is.
const KEEP_SOURCE: &str = "keep";

/// A round's form: its name, where its games come from, when it starts and how long moves wait.
pub(super) struct RoundDialog {
    page: WeakEntity<WatchPage>,
    account: String,
    tour: String,
    editing: Option<BroadcastRoundRef>,
    name: Entity<InputState>,
    source: Entity<SelectState<Vec<Choice>>>,
    value: Entity<TextareaState>,
    starts: Entity<InputState>,
    delay: Entity<InputState>,
    saving: Loading,
    reconnect: bool,
    _subscriptions: Vec<Subscription>,
}

impl RoundDialog {
    fn new(
        page: WeakEntity<WatchPage>,
        account: String,
        tour: String,
        editing: Option<BroadcastRoundRef>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = line(
            window,
            cx,
            editing.as_ref().map(|r| r.name.clone()),
            "Round 1",
        );
        let mut sources = Vec::new();
        if editing.is_some() {
            sources.push(Choice::new(KEEP_SOURCE, "As it is"));
        }
        sources.extend([
            Choice::new(BroadcastSourceKind::Push.as_str(), "Sent from KChess"),
            Choice::new(BroadcastSourceKind::Url.as_str(), "A PGN address"),
            Choice::new(BroadcastSourceKind::Urls.as_str(), "Several PGN addresses"),
            Choice::new(BroadcastSourceKind::Ids.as_str(), "Lichess games"),
            Choice::new(
                BroadcastSourceKind::Users.as_str(),
                "Lichess players' games",
            ),
        ]);
        let first = if editing.is_some() {
            KEEP_SOURCE
        } else {
            BroadcastSourceKind::Push.as_str()
        };
        let source = choices(sources, Some(first), window, cx);
        let value = cx.new(|cx| TextareaState::new(window, cx).rows(3));
        let starts = line(
            window,
            cx,
            editing
                .as_ref()
                .and_then(|r| r.starts_at)
                .map(|at| crate::dates::local_format(at as f64, "%Y-%m-%d %H:%M")),
            "YYYY-MM-DD HH:MM",
        );
        let delay = line(window, cx, None, "Seconds");
        let subscriptions = vec![
            cx.observe(&name, |_, _, cx| cx.notify()),
            cx.observe(&source, |_, _, cx| cx.notify()),
            cx.observe(&starts, |_, _, cx| cx.notify()),
            cx.observe(&delay, |_, _, cx| cx.notify()),
        ];
        RoundDialog {
            page,
            account,
            tour,
            editing,
            name,
            source,
            value,
            starts,
            delay,
            saving: Loading::default(),
            reconnect: false,
            _subscriptions: subscriptions,
        }
    }

    /// The source chosen; `None` for an edit's "as it is".
    fn source_kind(&self, cx: &App) -> Option<BroadcastSourceKind> {
        let chosen = self.source.read(cx).selected_value()?;
        BroadcastSourceKind::ALL
            .iter()
            .copied()
            .find(|kind| kind.as_str() == chosen.as_ref())
    }

    fn start_problem(&self, cx: &App) -> Option<&'static str> {
        let typed = text(&self.starts, cx)?;
        crate::dates::parse_start(&typed)
            .is_none()
            .then_some("Write the start as 2026-10-25 14:00")
    }

    fn delay_problem(&self, cx: &App) -> Option<&'static str> {
        let typed = text(&self.delay, cx)?;
        typed
            .parse::<u32>()
            .ok()
            .filter(|delay| *delay <= 3600)
            .is_none()
            .then_some("Up to 3600 seconds")
    }

    fn form(&self, cx: &App) -> Option<BroadcastRoundForm> {
        if self.start_problem(cx).is_some() || self.delay_problem(cx).is_some() {
            return None;
        }
        let source = self.source_kind(cx).map(|kind| BroadcastSource {
            kind,
            value: self.value.read(cx).value().trim().to_string(),
        });
        Some(BroadcastRoundForm {
            name: text(&self.name, cx)?,
            source,
            starts_at: text(&self.starts, cx)
                .and_then(|typed| crate::dates::parse_start(&typed))
                .map(|at| at as i64),
            delay: text(&self.delay, cx).and_then(|typed| typed.parse().ok()),
        })
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(round) = self.form(cx) else {
            return;
        };
        if self.saving.busy() {
            return;
        }
        let turn = self.saving.start();
        self.reconnect = false;
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let account = Username(self.account.clone());
        let save = match &self.editing {
            Some(editing) => core
                .request(calls::UpdateBroadcastRound {
                    account,
                    round_id: LichessId(editing.id.clone()),
                    round,
                })
                .boxed_local(),
            None => core
                .request(calls::CreateBroadcastRound {
                    account,
                    tour_id: LichessId(self.tour.clone()),
                    round,
                })
                .boxed_local(),
        };
        let tour = self.tour.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = save.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle(turn, "watch", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(round)) => {
                        window.close_dialog(cx);
                        this.page
                            .update(cx, |page, cx| {
                                page.adopt_tour(tour.clone(), Some(round.id), window, cx)
                            })
                            .ok();
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for RoundDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let ready = self.form(cx).is_some();
        let kind = self.source_kind(cx);
        let placeholder = match kind {
            Some(BroadcastSourceKind::Url) => Some("https://example.com/games.pgn"),
            Some(BroadcastSourceKind::Urls) => Some("One address a line"),
            Some(BroadcastSourceKind::Ids) => Some("Up to 100 game ids"),
            Some(BroadcastSourceKind::Users) => Some("Up to 100 usernames"),
            _ => None,
        };
        let editing = self.editing.is_some();
        let pair = |a: Div, b: Div| h_flex().gap(px(16.)).child(a.flex_1()).child(b.flex_1());
        v_flex()
            .gap(px(14.))
            .child(widgets::field(
                "Name",
                Input::new(&self.name).aria_label("Name"),
                None,
                &palette,
            ))
            .child(widgets::field(
                "Games from",
                Select::new(&self.source).accessibility_label("Games from"),
                None,
                &palette,
            ))
            .children(placeholder.map(|placeholder| {
                widgets::field(
                    "Source",
                    Textarea::new(&self.value).aria_label(placeholder),
                    None,
                    &palette,
                )
            }))
            .child(pair(
                widgets::field(
                    "Starts",
                    Input::new(&self.starts).aria_label("Starts"),
                    self.start_problem(cx).map(SharedString::new_static),
                    &palette,
                ),
                widgets::field(
                    "Delay",
                    Input::new(&self.delay).aria_label("Delay"),
                    self.delay_problem(cx).map(SharedString::new_static),
                    &palette,
                ),
            ))
            .when(self.reconnect, |form| {
                form.child(widgets::reconnect_banner(
                    "broadcast-round-reconnect",
                    format!(
                        "Connect @{} again to allow running broadcasts",
                        self.account
                    ),
                    true,
                ))
            })
            .child(widgets::dialog_footer(
                self.saving
                    .error()
                    .cloned()
                    .map(|error| ("broadcast-round-error", error)),
                None,
                [
                    Button::new("broadcast-round-cancel")
                        .ghost()
                        .label("Cancel")
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("broadcast-round-save")
                        .primary()
                        .icon(icon(if editing { "check" } else { "plus" }))
                        .label(if editing { "Save" } else { "Add round" })
                        .loading(self.saving.busy())
                        .disabled(!ready || self.saving.busy())
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gpui_kit::AppContext as _;
    use kchess_contracts::calls;
    use kchess_contracts::types::{Account, AppData, BroadcastPage, MyBroadcastRound, Reply};

    use crate::WatchPage;

    fn round(tour: String) -> MyBroadcastRound {
        MyBroadcastRound {
            tour_id: tour.clone(),
            tour_name: tour,
            round_id: "round".into(),
            round_name: "Round 1".into(),
            writeable: true,
            ongoing: false,
            finished: false,
            starts_at: None,
        }
    }

    /// The rounds the account may edit are those read with the list shown: the rounds of a list
    /// asked for earlier, answered after a later list's, neither replace them nor become editable.
    #[gpui_kit::test]
    fn an_earlier_read_of_my_rounds_does_not_replace_a_later_one(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::UserBroadcasts>(BroadcastPage::default());
        let reads = AtomicUsize::new(0);
        script.on::<calls::MyBroadcastRounds>(move |_| {
            let read = reads.fetch_add(1, Ordering::SeqCst);
            Ok(Reply::Done(vec![round(format!("tour{read}"))]))
        });
        let page = app.with_window(|window, cx| {
            let settings = kchess_contracts::defaults::default_settings()
                .expect("the default settings")
                .core;
            crate::accounts::handle(cx).update(cx, |accounts, cx| {
                accounts.data = Some(AppData {
                    settings,
                    accounts: vec![Account {
                        username: "alice".into(),
                        connected: true,
                        last_synced_at: None,
                        synced_play_time: None,
                        game_alerts: true,
                    }],
                    game_count: 0,
                });
                cx.notify();
            });
            cx.new(|cx| WatchPage::new(window, cx))
        });
        app.cx().run_until_parked();
        let before = script.count::<calls::MyBroadcastRounds>();
        let held = script.hold::<calls::MyBroadcastRounds>();
        // Each list is answered at once, its rounds only when released.
        for list in [1, 2] {
            app.with_window(|_, cx| page.update(cx, |page, cx| page.load_mine(list, cx)));
            app.cx().run_until_parked();
        }
        assert_eq!(held.held(), 2);
        held.release_one(1);
        app.cx().run_until_parked();
        held.release_one(0);
        app.cx().run_until_parked();
        let (shown, owned) = app.with_window(|_, cx| {
            let directory = &page.read(cx).broadcasts.directory;
            let shown: Vec<String> = directory
                .my_rounds
                .iter()
                .map(|round| round.tour_id.clone())
                .collect();
            (shown, directory.owned.clone())
        });
        let later = format!("tour{}", before + 1);
        assert_eq!(shown, std::slice::from_ref(&later));
        assert_eq!(owned, [later].into_iter().collect());
    }
}
