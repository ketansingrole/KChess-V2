//! Broadcasts beyond Lichess's featured list: its official ones, a creator's, and your own; a
//! tournament's games downloaded into a database; and running a broadcast of your own (the
//! event, its rounds, games sent to a round, a round reset).

use super::*;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{Textarea, TextareaState};
use kchess_contracts::check::Username;
use kchess_contracts::types::{
    BroadcastForm, BroadcastFormFields, BroadcastInfo, BroadcastPage, BroadcastRoundForm,
    BroadcastRoundFormFields, BroadcastRoundRef, BroadcastScope, BroadcastSource,
    BroadcastSourceKind, BroadcastVisibility, MyBroadcastRound, Reply,
};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_data::game_db::GameDbHandle;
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
    /// The lists' reads; for Mine, whether Lichess asked the account to connect again before it
    /// lists its rounds (`needs_reconnect`).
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

    pub(super) fn error(&self) -> Option<SharedString> {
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
                let call = cx.global::<AppCore>().lookup(calls::OfficialBroadcasts {});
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
        let own = core.lookup(calls::build(|| {
            Ok(calls::UserBroadcasts {
                username: Username::new(account.clone())?,
                page: Some(kchess_contracts::check::Bounded::new(u64::from(page))?),
            })
        }));
        let rounds = core.request(calls::build(|| {
            Ok(calls::MyBroadcastRounds {
                account: Username::new(account.clone())?,
            })
        }));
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
                        directory.owned.extend(
                            rounds
                                .iter()
                                .filter(|round| round.writeable)
                                .map(|round| round.tour_id.clone()),
                        );
                        directory.my_rounds = rounds;
                    }
                    Ok(Reply::NeedsReconnect) => directory.reads.show_reconnect(),
                    Err(cause) => directory
                        .reads
                        .show_error(kchess_ui_app::loading::failed("watch", &cause)),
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
                    Filter::Top => text::watch::TOP.as_str(),
                    Filter::Official => text::watch::OFFICIAL.as_str(),
                    Filter::Mine => text::watch::MINE.as_str(),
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
        if directory.reads.needs_reconnect() {
            let account = account(cx).unwrap_or_default();
            return Some(
                widgets::reconnect_banner(
                    "broadcast-mine-reconnect",
                    text::watch::connect_again_to_allow_running_broadcasts(&account),
                    false,
                )
                .into_any_element(),
            );
        }
        (directory.mine.is_some() && directory.mine().is_empty()).then(|| {
            widgets::empty_state(
                icon("radio"),
                text::watch::NO_BROADCASTS_YET,
                text::watch::A_BROADCAST_RELAYS_THE_GAMES_OF,
                palette,
            )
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
            .label(text::watch::NEW_BROADCAST)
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
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(icon("ellipsis"))
                .accessibility_label(text::watch::BROADCAST)
                .dropdown_menu(move |menu, _, _| {
                    let act = |action: fn(&mut WatchPage, &mut Window, &mut Context<WatchPage>)| {
                        let page = page.clone();
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            page.update(cx, |this, cx| action(this, window, cx)).ok();
                        }
                    };
                    let mut menu = menu;
                    if round.is_some() {
                        menu = menu.item(PopupMenuItem::new(text::watch::DOWNLOAD_ROUND).on_click(
                            act(|this, window, cx| {
                                this.download(BroadcastScope::Round, window, cx)
                            }),
                        ));
                    }
                    menu = menu.item(PopupMenuItem::new(text::watch::DOWNLOAD_EVENT).on_click(
                        act(|this, window, cx| this.download(BroadcastScope::Tour, window, cx)),
                    ));
                    if owner {
                        menu = menu
                            .separator()
                            .item(PopupMenuItem::new(text::watch::EDIT_EVENT).on_click(act(
                                |this, window, cx| this.edit_event(true, window, cx),
                            )))
                            .item(PopupMenuItem::new(text::watch::ADD_ROUND).on_click(act(
                                |this, window, cx| this.edit_round(false, window, cx),
                            )));
                        if round.is_some() {
                            menu = menu
                                .item(PopupMenuItem::new(text::watch::EDIT_ROUND).on_click(act(
                                    |this, window, cx| this.edit_round(true, window, cx),
                                )))
                                .item(
                                    PopupMenuItem::new(text::watch::SEND_GAMES).on_click(act(
                                        |this, window, cx| this.send_games(window, cx),
                                    )),
                                )
                                .item(PopupMenuItem::new(text::watch::RESET_ROUND).on_click(act(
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
        let ask = kchess_ui_data::database_target::Ask {
            title: text::watch::DOWNLOAD_GAMES.as_str(),
            choices: kchess_ui_data::database_target::targets(
                cx.global::<GameDbHandle>().0.read(cx).databases(cx),
                None,
            ),
            kind: text::PAGE_DATABASE_SHORT.as_str(),
            first: None,
            name,
            confirm: text::watch::DOWNLOAD.to_string(),
            glyph: "download",
        };
        kchess_ui_data::database_target::open(ask, window, cx, move |into, name, _, cx| {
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
            text::watch::EDIT_EVENT
        } else {
            text::watch::NEW_BROADCAST
        };
        let dialog = cx.new(|cx| EventDialog::new(page, account, tour, window, cx));
        widgets::open_dialog(window, cx, move |dialog_box, _, _| {
            dialog_box
                .title(title)
                .w(DialogSize::Medium)
                .child(dialog.clone())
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
        let title = if editing {
            text::watch::EDIT_ROUND
        } else {
            text::watch::ADD_ROUND
        };
        let dialog = cx.new(|cx| RoundDialog::new(page, account, tour, round, window, cx));
        widgets::open_dialog(window, cx, move |dialog_box, _, _| {
            dialog_box
                .title(title)
                .w(DialogSize::Small)
                .child(dialog.clone())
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
            text::watch::RESET_ROUND_2,
            text::watch::every_game_of_is_removed_from(&name),
            text::watch::RESET,
            move |window, cx| {
                let reset = cx.global::<AppCore>().request(calls::build(|| {
                    Ok(calls::ResetBroadcastRound {
                        account: Username::new(account.clone())?,
                        round_id: LichessId::new(round.clone())?,
                    })
                }));
                let (page, tour, round) = (page.clone(), tour.clone(), round.clone());
                let account = account.clone();
                window
                    .spawn(cx, async move |cx| {
                        let answer = reset.await;
                        cx.update(|window, cx| match answer {
                            Ok(Reply::Done(_)) => {
                                window.push_notice(text::watch::ROUND_RESET, cx);
                                page.update(cx, |this, cx| {
                                    this.open_tour_at(tour, Some(round), String::new(), window, cx)
                                })
                                .ok();
                            }
                            Ok(Reply::NeedsReconnect) => kchess_ui_app::notifications::error(
                                Some(text::watch::LICHESS_NEEDS_A_NEW_PERMISSION.as_str()),
                                text::watch::connect_again_to_allow_running_broadcasts(&account),
                                window,
                                cx,
                            ),
                            Err(cause) => kchess_ui_app::notifications::error(
                                Some(text::watch::COULD_NOT_RESET_THE_ROUND.as_str()),
                                kchess_ui_app::loading::failure("watch", &cause),
                                window,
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
    placeholder: text::Message,
) -> Entity<InputState> {
    cx.new(|cx| {
        let state = InputState::new(window, cx).placeholder_in_language(placeholder, window, cx);
        match value {
            Some(value) => state.default_value(value),
            None => state,
        }
    })
}

/// A yes/no option of the event form, writing its choice into the form.
fn event_switch(
    (id, label): (&'static str, &'static str),
    on: bool,
    set: fn(&mut EventDialog, bool),
    cx: &Context<EventDialog>,
) -> Div {
    widgets::switch_row(
        id,
        label,
        on,
        false,
        cx.listener(move |this, on: &bool, _, cx| {
            set(this, *on);
            cx.notify();
        }),
    )
    .text_size(font::LARGE)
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
        let name = line(
            window,
            cx,
            editing.as_ref().map(|t| t.name.clone()),
            text::NAME,
        );
        let format = line(window, cx, info.format.clone(), text::watch::FORMAT);
        let location = line(window, cx, info.location.clone(), text::watch::LOCATION);
        let time_control = line(
            window,
            cx,
            info.time_control.clone(),
            text::watch::TIME_CONTROL,
        );
        let website = line(window, cx, info.website.clone(), text::watch::WEBSITE);
        let description = cx.new(|cx| {
            let state = TextareaState::new(window, cx)
                .rows(3)
                .placeholder_in_language(text::watch::DESCRIPTION, window, cx);
            match editing.as_ref().and_then(|t| t.description.clone()) {
                Some(text) => state.default_value(text),
                None => state,
            }
        });
        // Lichess does not say who sees a broadcast: an edit asks again rather than make a
        // private one public.
        let visibility = choices(
            vec![
                Choice::new(BroadcastVisibility::Public.as_str(), text::watch::EVERYONE),
                Choice::new(
                    BroadcastVisibility::Unlisted.as_str(),
                    text::watch::ANYONE_WITH_THE_LINK,
                ),
                Choice::new(BroadcastVisibility::Private.as_str(), text::watch::ONLY_YOU),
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

    fn form(&self, cx: &App) -> Option<BroadcastFormFields> {
        let kept = self
            .editing
            .as_ref()
            .map(|tour| tour.info.clone())
            .unwrap_or_default();
        let description = self.description.read(cx).value().trim().to_string();
        Some(BroadcastFormFields {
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
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let account = Username::new(self.account.clone());
        let editing = self.editing.as_ref().map(|tour| tour.id.clone());
        let save = async move {
            match editing {
                Some(id) => core
                    .request(calls::build(|| {
                        Ok(calls::UpdateBroadcast {
                            account: account?,
                            tour_id: LichessId::new(id.clone())?,
                            form: BroadcastForm::new(form)?,
                        })
                    }))
                    .await
                    .map(|reply| reply.map(|_| id)),
                None => core
                    .request(calls::build(|| {
                        Ok(calls::CreateBroadcast {
                            account: account?,
                            form: BroadcastForm::new(form)?,
                        })
                    }))
                    .await
                    .map(|reply| reply.map(|tour| tour.id)),
            }
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = save.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle_reply(turn, "watch", &answer) {
                    return;
                }
                if let Ok(Reply::Done(tour)) = answer {
                    window.close_dialog(cx);
                    this.page
                        .update(cx, |page, cx| page.adopt_tour(tour, None, window, cx))
                        .ok();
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
        let pair = |a: Div, b: Div| h_flex().gap(space::L).child(a.flex_1()).child(b.flex_1());
        let editing = self.editing.is_some();
        v_flex()
            .gap(space::M)
            .child(field(text::NAME.as_str(), &self.name))
            .child(pair(
                field(text::watch::FORMAT.as_str(), &self.format),
                field(text::watch::LOCATION.as_str(), &self.location),
            ))
            .child(pair(
                field(text::watch::TIME_CONTROL.as_str(), &self.time_control),
                field(text::watch::WEBSITE.as_str(), &self.website),
            ))
            .child(widgets::field(
                text::watch::DESCRIPTION.as_str(),
                Textarea::new(&self.description).aria_label(text::watch::DESCRIPTION),
                None,
                &palette,
            ))
            .child(widgets::field(
                text::watch::WHO_CAN_SEE_IT.as_str(),
                Select::new(&self.visibility)
                    .accessibility_label(text::watch::WHO_CAN_SEE_IT)
                    .placeholder(text::watch::CHOOSE_WHO_CAN_SEE_IT),
                None,
                &palette,
            ))
            .child(event_switch(
                ("broadcast-scores", text::watch::SHOW_SCORES.as_str()),
                self.show_scores,
                |this, on| this.show_scores = on,
                cx,
            ))
            .child(event_switch(
                (
                    "broadcast-rating-diffs",
                    text::watch::SHOW_RATING_CHANGES.as_str(),
                ),
                self.show_rating_diffs,
                |this, on| this.show_rating_diffs = on,
                cx,
            ))
            .child(event_switch(
                ("broadcast-team-table", text::watch::TEAM_STANDINGS.as_str()),
                self.team_table,
                |this, on| this.team_table = on,
                cx,
            ))
            .when(self.saving.needs_reconnect(), |form| {
                form.child(widgets::reconnect_banner(
                    "broadcast-event-reconnect",
                    text::watch::connect_again_to_allow_running_broadcasts(&self.account),
                    true,
                ))
            })
            .child(widgets::dialog_footer(
                self.saving
                    .error()
                    .map(|error| ("broadcast-event-error", error)),
                None,
                [
                    Button::new("broadcast-event-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("broadcast-event-save")
                        .primary()
                        .icon(icon(if editing { "check" } else { "plus" }))
                        .label(if editing {
                            text::watch::SAVE
                        } else {
                            text::watch::CREATE_BROADCAST
                        })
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
            text::watch::ROUND_1,
        );
        let mut sources = Vec::new();
        if editing.is_some() {
            sources.push(Choice::new(KEEP_SOURCE, text::watch::AS_IT_IS));
        }
        sources.extend([
            Choice::new(
                BroadcastSourceKind::Push.as_str(),
                text::watch::SENT_FROM_KCHESS,
            ),
            Choice::new(
                BroadcastSourceKind::Url.as_str(),
                text::watch::A_PGN_ADDRESS,
            ),
            Choice::new(
                BroadcastSourceKind::Urls.as_str(),
                text::watch::SEVERAL_PGN_ADDRESSES,
            ),
            Choice::new(
                BroadcastSourceKind::Ids.as_str(),
                text::watch::LICHESS_GAMES,
            ),
            Choice::new(
                BroadcastSourceKind::Users.as_str(),
                text::watch::LICHESS_PLAYERS_GAMES,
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
                .map(|at| crate::dates::start_field(at as f64)),
            text::watch::YYYY_MM_DD_HH_MM,
        );
        let delay = line(window, cx, None, text::watch::SECONDS);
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
            .then_some(text::watch::WRITE_THE_START_AS_2026_10.as_str())
    }

    fn delay_problem(&self, cx: &App) -> Option<&'static str> {
        let typed = text(&self.delay, cx)?;
        typed
            .parse::<u32>()
            .ok()
            .filter(|delay| *delay <= 3600)
            .is_none()
            .then_some(text::watch::UP_TO_3600_SECONDS.as_str())
    }

    fn form(&self, cx: &App) -> Option<BroadcastRoundFormFields> {
        if self.start_problem(cx).is_some() || self.delay_problem(cx).is_some() {
            return None;
        }
        let source = self.source_kind(cx).map(|kind| BroadcastSource {
            kind,
            value: self.value.read(cx).value().trim().to_string(),
        });
        Some(BroadcastRoundFormFields {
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
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let account = Username::new(self.account.clone());
        let save = match &self.editing {
            Some(editing) => core
                .request(calls::build(|| {
                    Ok(calls::UpdateBroadcastRound {
                        account: account?,
                        round_id: LichessId::new(editing.id.clone())?,
                        round: BroadcastRoundForm::new(round)?,
                    })
                }))
                .boxed_local(),
            None => core
                .request(calls::build(|| {
                    Ok(calls::CreateBroadcastRound {
                        account: account?,
                        tour_id: LichessId::new(self.tour.clone())?,
                        round: BroadcastRoundForm::new(round)?,
                    })
                }))
                .boxed_local(),
        };
        let tour = self.tour.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = save.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle_reply(turn, "watch", &answer) {
                    return;
                }
                if let Ok(Reply::Done(round)) = answer {
                    window.close_dialog(cx);
                    this.page
                        .update(cx, |page, cx| {
                            page.adopt_tour(tour.clone(), Some(round.id), window, cx)
                        })
                        .ok();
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
            Some(BroadcastSourceKind::Urls) => Some(text::watch::ONE_ADDRESS_A_LINE.as_str()),
            Some(BroadcastSourceKind::Ids) => Some(text::watch::UP_TO_100_GAME_IDS.as_str()),
            Some(BroadcastSourceKind::Users) => Some(text::watch::UP_TO_100_USERNAMES.as_str()),
            _ => None,
        };
        let editing = self.editing.is_some();
        let pair = |a: Div, b: Div| h_flex().gap(space::L).child(a.flex_1()).child(b.flex_1());
        v_flex()
            .gap(space::M)
            .child(widgets::field(
                text::NAME.as_str(),
                Input::new(&self.name).aria_label(text::NAME),
                None,
                &palette,
            ))
            .child(widgets::field(
                text::watch::GAMES_FROM.as_str(),
                Select::new(&self.source).accessibility_label(text::watch::GAMES_FROM),
                None,
                &palette,
            ))
            .children(placeholder.map(|placeholder| {
                widgets::field(
                    text::watch::SOURCE.as_str(),
                    Textarea::new(&self.value).aria_label(placeholder),
                    None,
                    &palette,
                )
            }))
            .child(pair(
                widgets::field(
                    text::watch::STARTS.as_str(),
                    Input::new(&self.starts).aria_label(text::watch::STARTS),
                    self.start_problem(cx).map(SharedString::new_static),
                    &palette,
                ),
                widgets::field(
                    text::watch::DELAY.as_str(),
                    Input::new(&self.delay).aria_label(text::watch::DELAY),
                    self.delay_problem(cx).map(SharedString::new_static),
                    &palette,
                ),
            ))
            .when(self.saving.needs_reconnect(), |form| {
                form.child(widgets::reconnect_banner(
                    "broadcast-round-reconnect",
                    text::watch::connect_again_to_allow_running_broadcasts(&self.account),
                    true,
                ))
            })
            .child(widgets::dialog_footer(
                self.saving
                    .error()
                    .map(|error| ("broadcast-round-error", error)),
                None,
                [
                    Button::new("broadcast-round-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("broadcast-round-save")
                        .primary()
                        .icon(icon(if editing { "check" } else { "plus" }))
                        .label(if editing {
                            text::watch::SAVE
                        } else {
                            text::watch::ADD_ROUND
                        })
                        .loading(self.saving.busy())
                        .disabled(!ready || self.saving.busy())
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}
