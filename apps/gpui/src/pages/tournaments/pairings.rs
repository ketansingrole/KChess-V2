//! Bulk pairings: games Lichess creates at once between the accounts connected here, scheduled
//! by the active account. Lichess takes each player's own login, so only connected accounts can
//! be paired. The dialog lists the account's pairings, with their clocks, games and actions, and
//! schedules new ones.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Variant;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseName, GameId, LichessId, Username};
use kchess_contracts::types::{BulkClock, BulkPair, BulkPairing, BulkRule, NewBulkPairing, Reply};

use super::create::{CLOCKS, INCREMENTS};
use crate::assets::icon;
use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::{Palette, radii};
use crate::widgets::{self, Choice};

type Choices = Entity<SelectState<Vec<Choice>>>;

/// The clock choice that makes correspondence games.
const CORRESPONDENCE: &str = "correspondence";
const DAYS: [u32; 7] = [1, 2, 3, 5, 7, 10, 14];
/// Minutes from now the games are created.
const PAIR_IN: [(u32, &str); 8] = [
    (0, "Now"),
    (5, "In 5 min"),
    (15, "In 15 min"),
    (30, "In 30 min"),
    (60, "In 1 h"),
    (180, "In 3 h"),
    (720, "In 12 h"),
    (1440, "In 24 h"),
];
/// When the clocks start: when the players move, or minutes after the games are created.
const WHEN_THEY_MOVE: &str = "move";
const CLOCKS_START: [(&str, &str); 4] = [
    (WHEN_THEY_MOVE, "When the players move"),
    ("0", "With the games"),
    ("1", "1 min after"),
    ("5", "5 min after"),
];

fn rule_label(rule: BulkRule) -> &'static str {
    match rule {
        BulkRule::NoAbort => "No aborting",
        BulkRule::NoRematch => "No rematches",
        BulkRule::NoGiveTime => "No giving time",
        BulkRule::NoClaimWin => "No claiming a win",
        BulkRule::NoEarlyDraw => "No early draws",
    }
}

/// "5+2", "½+0", or "3 days" for correspondence.
fn clock_label(bulk: &BulkPairing) -> String {
    match bulk.clock {
        Some(clock) => format!(
            "{}+{}",
            widgets::clock_minutes(f64::from(clock.limit) / 60.),
            clock.increment
        ),
        None => "Correspondence".into(),
    }
}

fn time_label(millis: i64) -> String {
    crate::dates::local_format(millis as f64, "%Y-%m-%d %H:%M")
}

/// Two players of a game to schedule.
struct PairRow {
    white: Choices,
    black: Choices,
}

/// A bulk pairing being written.
struct Form {
    pairs: Vec<PairRow>,
    clock: Choices,
    increment: Choices,
    days: Choices,
    variant: Choices,
    pair_in: Choices,
    clocks_start: Choices,
    fen: Entity<InputState>,
    rated: bool,
    /// Lichess messages each player their game's link; off sends no message.
    message: bool,
    rules: Vec<BulkRule>,
}

pub struct BulkPairings {
    account: String,
    list: Option<Vec<BulkPairing>>,
    loading: Loading,
    /// An action on a pairing or a game, or the scheduling of one, while Lichess answers.
    acting: Loading,
    reconnect: bool,
    form: Option<Form>,
    _subscriptions: Vec<Subscription>,
}

impl BulkPairings {
    pub fn open(account: String, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let mut view = BulkPairings {
                account,
                list: None,
                loading: Loading::default(),
                acting: Loading::default(),
                reconnect: false,
                form: None,
                _subscriptions: Vec::new(),
            };
            view.refresh(cx);
            view
        });
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title("Bulk pairings")
                .w(px(600.))
                .child(view.clone())
        });
    }

    /// The accounts that can play: every connected one.
    fn players(cx: &App) -> Vec<String> {
        crate::accounts::handle(cx).read(cx).connected()
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().request(calls::BulkPairings {
            account: Username(self.account.clone()),
        });
        self.loading.load(
            cx,
            "bulk-pairings",
            |view: &mut BulkPairings| &mut view.loading,
            request,
            |view, answer, _| match answer {
                Ok(Reply::Done(list)) => {
                    view.reconnect = false;
                    view.list = Some(list);
                }
                Ok(Reply::NeedsReconnect) => view.reconnect = true,
                Err(_) => {}
            },
        );
    }

    /// Runs an action that answers `Reply<T>`; `done` takes its answer, and the list is read
    /// again, after a failure too: Lichess may have acted on a request whose answer was lost.
    fn act<T: 'static>(
        &mut self,
        request: impl std::future::Future<Output = Result<Reply<T>, kchess_contracts::CoreError>>
        + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.acting.busy() {
            return;
        }
        let turn = self.acting.start();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            this.update_in(cx, |this, window, cx| {
                if !this.acting.settle(turn, "bulk-pairings", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::Done(value)) => {
                        done(this, value, window, cx);
                        this.refresh(cx);
                    }
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Err(_) => this.refresh(cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_clocks(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let request = cx
            .global::<AppCore>()
            .request(calls::StartBulkPairingClocks {
                account: Username(self.account.clone()),
                id: LichessId(id),
            });
        self.act(
            request,
            |_, _, window, cx| window.push_notification("Clocks started", cx),
            window,
            cx,
        );
    }

    fn start_game_clocks(
        &mut self,
        game: String,
        white: String,
        black: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = cx.global::<AppCore>().request(calls::StartGameClocks {
            game: GameId(game),
            white: Username(white),
            black: Username(black),
        });
        self.act(
            request,
            |_, _, window, cx| window.push_notification("Clocks started", cx),
            window,
            cx,
        );
    }

    fn cancel(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let request = cx.global::<AppCore>().request(calls::CancelBulkPairing {
            account: Username(self.account.clone()),
            id: LichessId(id),
        });
        self.act(request, |_, _, _, _| {}, window, cx);
    }

    fn save_games(&mut self, bulk: &BulkPairing, window: &mut Window, cx: &mut Context<Self>) {
        let name = format!(
            "Bulk pairing {}",
            crate::dates::local_format(bulk.pair_at as f64, "%Y-%m-%d %H:%M")
        );
        let request = cx.global::<AppCore>().request(calls::BulkPairingGames {
            account: Username(self.account.clone()),
            id: LichessId(bulk.id.clone()),
            name: DatabaseName(name),
        });
        self.act(
            request,
            |_, saved, window, cx| {
                window.push_notification(format!("Saved the games to {}", saved.database.name), cx)
            },
            window,
            cx,
        );
    }

    fn new_pairing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut select = |items: Vec<Choice>, chosen: String, cx: &mut Context<Self>| {
            let state = cx.new(|cx| SelectState::new(items, None, window, cx));
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from(chosen), window, cx)
            });
            self._subscriptions
                .push(cx.observe(&state, |_, _, cx| cx.notify()));
            state
        };
        let clock = select(
            CLOCKS
                .iter()
                .map(|m| Choice::new(m.to_string(), format!("{} min", widgets::clock_minutes(*m))))
                .chain(std::iter::once(Choice::new(
                    CORRESPONDENCE,
                    "Correspondence",
                )))
                .collect(),
            "10".into(),
            cx,
        );
        let increment = select(
            INCREMENTS
                .iter()
                .map(|s| Choice::new(s.to_string(), format!("+{s} s")))
                .collect(),
            "0".into(),
            cx,
        );
        let days = select(
            DAYS.iter()
                .map(|d| Choice::new(d.to_string(), format!("{d} days")))
                .collect(),
            "3".into(),
            cx,
        );
        let variant = select(
            kchess_domain::variant::Variant::ALL
                .iter()
                .map(|variant| Choice::new(variant.as_str(), variant.label()))
                .collect(),
            "standard".into(),
            cx,
        );
        let pair_in = select(
            PAIR_IN
                .iter()
                .map(|(minutes, label)| Choice::new(minutes.to_string(), *label))
                .collect(),
            "0".into(),
            cx,
        );
        let clocks_start = select(
            CLOCKS_START
                .iter()
                .map(|(value, label)| Choice::new(*value, *label))
                .collect(),
            WHEN_THEY_MOVE.into(),
            cx,
        );
        let fen = cx.new(|cx| InputState::new(window, cx).placeholder("The usual start"));
        self.form = Some(Form {
            pairs: Vec::new(),
            clock,
            increment,
            days,
            variant,
            pair_in,
            clocks_start,
            fen,
            rated: false,
            message: true,
            rules: Vec::new(),
        });
        self.add_pair(window, cx);
        self.acting.clear_error();
        cx.notify();
    }

    /// Another game, between the next two players not yet paired.
    fn add_pair(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let players = Self::players(cx);
        let Some(form) = &self.form else {
            return;
        };
        let taken = form.pairs.len() * 2;
        let pick = |index: usize| {
            players
                .get(index % players.len().max(1))
                .cloned()
                .unwrap_or_default()
        };
        let (white, black) = (pick(taken), pick(taken + 1));
        let choices: Vec<Choice> = players
            .iter()
            .map(|name| Choice::new(name.clone(), format!("@{name}")))
            .collect();
        let mut select = |chosen: String| {
            let state = cx.new(|cx| SelectState::new(choices.clone(), None, window, cx));
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from(chosen), window, cx)
            });
            state
        };
        let row = PairRow {
            white: select(white),
            black: select(black),
        };
        if let Some(form) = &mut self.form {
            form.pairs.push(row);
        }
        cx.notify();
    }

    fn chosen(select: &Choices, cx: &App) -> String {
        select
            .read(cx)
            .selected_value()
            .map(|value| value.to_string())
            .unwrap_or_default()
    }

    fn correspondence(form: &Form, cx: &App) -> bool {
        Self::chosen(&form.clock, cx) == CORRESPONDENCE
    }

    fn pairing(form: &Form, cx: &App) -> NewBulkPairing {
        let number = |select: &Choices| Self::chosen(select, cx).parse::<f64>().unwrap_or(0.);
        let correspondence = Self::correspondence(form, cx);
        let now = crate::dates::now_millis();
        let pair_in = number(&form.pair_in) as i64;
        let pair_at = (pair_in > 0).then(|| now + pair_in * 60_000);
        let clocks_start = Self::chosen(&form.clocks_start, cx);
        let start_clocks_at = (clocks_start != WHEN_THEY_MOVE && !correspondence)
            .then(|| pair_at.unwrap_or(now) + clocks_start.parse::<i64>().unwrap_or(0) * 60_000);
        let variant =
            Variant::from_key(&Self::chosen(&form.variant, cx)).unwrap_or(Variant::Standard);
        let fen = form.fen.read(cx).value().trim().to_string();
        NewBulkPairing {
            pairs: form
                .pairs
                .iter()
                .map(|row| BulkPair {
                    white: Self::chosen(&row.white, cx),
                    black: Self::chosen(&row.black, cx),
                })
                .collect(),
            clock: (!correspondence).then(|| BulkClock {
                limit: (number(&form.clock) * 60.) as u32,
                increment: number(&form.increment) as u32,
            }),
            days: correspondence.then(|| number(&form.days) as u32),
            rated: form.rated,
            variant,
            fen: (variant == Variant::Standard && !fen.is_empty()).then_some(fen),
            pair_at,
            start_clocks_at,
            message: (!form.message).then(|| "{noMessage}".to_string()),
            rules: form.rules.clone(),
        }
    }

    fn schedule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.form else {
            return;
        };
        let request = cx.global::<AppCore>().request(calls::CreateBulkPairing {
            account: Username(self.account.clone()),
            pairing: Self::pairing(form, cx),
        });
        self.act(
            request,
            |this, created, window, cx| {
                this.form = None;
                window.push_notification(
                    format!("Scheduled {} games", created.games.len().max(1)),
                    cx,
                );
            },
            window,
            cx,
        );
    }

    fn reconnect_notice(&self) -> Option<AnyElement> {
        self.reconnect.then(|| {
            widgets::StatusBanner::new(
                widgets::Tone::Alert,
                icon("key-round"),
                "Lichess needs a new permission".into(),
            )
            .detail(format!("Connect @{} again to allow bulk pairings", self.account).into())
            .extra(
                h_flex()
                    .child(
                        Button::new("bulk-reconnect")
                            .small()
                            .outline()
                            .icon(icon("log-in"))
                            .label("Reconnect")
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                                crate::accounts::handle(cx)
                                    .update(cx, |accounts, cx| accounts.connect(window, cx))
                            }),
                    )
                    .into_any_element(),
            )
            .into_any_element()
        })
    }

    /// A bulk pairing's actions: start its clocks and save its games once paired, else cancel it.
    fn bulk_actions(&self, index: usize, bulk: &BulkPairing, cx: &Context<Self>) -> Div {
        let busy = self.acting.busy();
        let paired = bulk.paired_at.is_some();
        let id = bulk.id.clone();
        let (start_id, cancel_id, saved) = (id.clone(), id.clone(), bulk.clone());
        h_flex()
            .gap(px(8.))
            .when(paired, |row| {
                row.child(
                    Button::new(("bulk-start-clocks", index))
                        .small()
                        .outline()
                        .icon(icon("timer"))
                        .label("Start clocks")
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.start_clocks(start_id.clone(), window, cx)
                        })),
                )
                .child(
                    Button::new(("bulk-save-games", index))
                        .small()
                        .outline()
                        .icon(icon("database"))
                        .label("Save games")
                        .disabled(busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.save_games(&saved, window, cx)
                        })),
                )
            })
            .when(!paired, |row| {
                let page = cx.entity().downgrade();
                row.child(
                    Button::new(("bulk-cancel", index))
                        .small()
                        .outline()
                        .icon(icon("x"))
                        .label("Cancel pairing")
                        .accessibility_label(SharedString::from(format!(
                            "Cancel the pairing at {}",
                            time_label(bulk.pair_at)
                        )))
                        .disabled(busy)
                        .on_click(move |_, window, cx| {
                            let (page, id) = (page.clone(), cancel_id.clone());
                            widgets::confirm_danger(
                                window,
                                cx,
                                "Cancel this bulk pairing?",
                                "Its games will not be created.",
                                "Cancel pairing",
                                move |window, cx| {
                                    let id = id.clone();
                                    page.update(cx, |this, cx| this.cancel(id, window, cx)).ok();
                                },
                            )
                        }),
                )
            })
    }

    /// A game of a bulk pairing, to open or start the clocks of once paired.
    fn bulk_game(
        &self,
        (index, game_index): (usize, usize),
        game: &kchess_contracts::types::BulkGame,
        (paired, players): (bool, &[String]),
        cx: &Context<Self>,
    ) -> Div {
        let busy = self.acting.busy();
        let (id, white, black) = (game.id.clone(), game.white.clone(), game.black.clone());
        let connected = |name: &str| players.iter().any(|known| known.eq_ignore_ascii_case(name));
        let both = connected(&white) && connected(&black);
        let open_id = id.clone();
        h_flex()
            .gap(px(8.))
            .items_center()
            .text_size(px(13.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(format!("@{white} – @{black}")),
            )
            .when(paired, |row| {
                row.child(
                    Button::new(SharedString::from(format!(
                        "bulk-game-open-{index}-{game_index}"
                    )))
                    .small()
                    .ghost()
                    .icon(icon("eye"))
                    .label("Open")
                    .on_click(move |_, window, cx| {
                        crate::pages::online::open_game(&open_id, window, cx)
                    }),
                )
                .when(both, |row| {
                    row.child(
                        Button::new(SharedString::from(format!(
                            "bulk-game-clocks-{index}-{game_index}"
                        )))
                        .small()
                        .ghost()
                        .icon(icon("timer"))
                        .label("Start clocks")
                        .accessibility_label(SharedString::from(format!(
                            "Start the clocks of @{white} – @{black}"
                        )))
                        .disabled(busy)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.start_game_clocks(
                                    id.clone(),
                                    white.clone(),
                                    black.clone(),
                                    window,
                                    cx,
                                )
                            },
                        )),
                    )
                })
            })
    }

    fn bulk_card(
        &self,
        index: usize,
        bulk: &BulkPairing,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let players = Self::players(cx);
        let paired = bulk.paired_at.is_some();
        let variant = Variant::from_key(&bulk.variant)
            .map_or(bulk.variant.clone(), |variant| variant.label().to_string());
        let summary = format!(
            "{} {} · {} · {} · {}",
            bulk.games.len(),
            if bulk.games.len() == 1 {
                "game"
            } else {
                "games"
            },
            clock_label(bulk),
            variant,
            if bulk.rated { "Rated" } else { "Casual" },
        );
        let mut when = match bulk.paired_at {
            Some(at) => format!("Paired {}", time_label(at)),
            None => format!("Pairs at {}", time_label(bulk.pair_at)),
        };
        if let Some(at) = bulk.start_clocks_at {
            when.push_str(&format!(" · Clocks start {}", time_label(at)));
        }
        let actions = self.bulk_actions(index, bulk, cx);
        let games = bulk.games.iter().enumerate().map(|(game_index, game)| {
            self.bulk_game((index, game_index), game, (paired, &players), cx)
        });
        v_flex()
            .gap(px(8.))
            .p(px(12.))
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border)
            .child(
                h_flex()
                    .justify_between()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .child(div().text_size(px(14.)).child(summary))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(palette.text_muted)
                                    .child(when),
                            ),
                    )
                    .child(actions),
            )
            .children(games)
    }

    fn list_view(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let players = Self::players(cx);
        let bulks = self.list.clone().unwrap_or_default();
        let status = if self.list.is_none() {
            (!self.reconnect).then_some("Loading…")
        } else if bulks.is_empty() {
            Some("None scheduled")
        } else {
            None
        };
        v_flex()
            .gap(px(12.))
            .children(status.map(|status| {
                div()
                    .text_size(px(13.))
                    .text_color(palette.text_muted)
                    .child(status)
            }))
            .children(
                bulks
                    .iter()
                    .enumerate()
                    .map(|(index, bulk)| self.bulk_card(index, bulk, cx, palette)),
            )
            .child(widgets::dialog_footer(
                self.acting
                    .error()
                    .or(self.loading.error())
                    .cloned()
                    .map(|error| ("bulk-error", error)),
                None,
                [
                    Button::new("bulk-close")
                        .ghost()
                        .label("Close")
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("bulk-new")
                        .primary()
                        .icon(icon("plus"))
                        .label("New bulk pairing")
                        // Two players at least, each a connected account.
                        .disabled(players.len() < 2 || self.reconnect)
                        .on_click(cx.listener(|this, _, window, cx| this.new_pairing(window, cx)))
                        .into_any_element(),
                ],
                palette,
            ))
    }

    /// A game to schedule: White and Black, and removing it when there are others.
    fn pair_row(&self, index: usize, row: &PairRow, several: bool, cx: &Context<Self>) -> Div {
        h_flex()
            .gap(px(8.))
            .items_center()
            .child(div().flex_1().child(
                Select::new(&row.white).accessibility_label(SharedString::from(format!(
                    "White in game {}",
                    index + 1
                ))),
            ))
            .child(div().text_size(px(13.)).child("vs"))
            .child(div().flex_1().child(
                Select::new(&row.black).accessibility_label(SharedString::from(format!(
                    "Black in game {}",
                    index + 1
                ))),
            ))
            .when(several, |line| {
                line.child(
                    Button::new(("bulk-remove-pair", index))
                        .small()
                        .ghost()
                        .icon(icon("x"))
                        .accessibility_label(SharedString::from(format!(
                            "Remove game {}",
                            index + 1
                        )))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(form) = &mut this.form {
                                form.pairs.remove(index);
                            }
                            cx.notify();
                        })),
                )
            })
    }

    /// What went wrong, Back, and Schedule games.
    fn form_footer(&self, form: &Form, palette: &Palette, cx: &Context<Self>) -> impl IntoElement {
        let busy = self.acting.busy();
        widgets::dialog_footer(
            self.acting
                .error()
                .cloned()
                .map(|error| ("bulk-error", error)),
            None,
            [
                Button::new("bulk-back")
                    .ghost()
                    .label("Back")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.form = None;
                        this.acting.clear_error();
                        cx.notify();
                    }))
                    .into_any_element(),
                Button::new("bulk-schedule")
                    .primary()
                    .icon(icon("swords"))
                    .label("Schedule games")
                    .loading(busy)
                    .disabled(busy || form.pairs.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.schedule(window, cx)))
                    .into_any_element(),
            ],
            palette,
        )
    }

    fn form_view(&self, form: &Form, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let correspondence = Self::correspondence(form, cx);
        let standard = Self::chosen(&form.variant, cx) == "standard";
        let several = form.pairs.len() > 1;
        let pair = |a: Div, b: Div| h_flex().gap(px(16.)).child(a.flex_1()).child(b.flex_1());
        let rows = form
            .pairs
            .iter()
            .enumerate()
            .map(|(index, row)| self.pair_row(index, row, several, cx));
        let rules = BulkRule::ALL
            .iter()
            .map(|rule| rule_switch(*rule, form.rules.contains(rule), cx));
        v_flex()
            .gap(px(14.))
            .child(widgets::field(
                "Games",
                v_flex().gap(px(8.)).children(rows).child(
                    h_flex().child(
                        Button::new("bulk-add-pair")
                            .small()
                            .outline()
                            .icon(icon("plus"))
                            .label("Add game")
                            .disabled(form.pairs.len() >= 500)
                            .on_click(cx.listener(|this, _, window, cx| this.add_pair(window, cx))),
                    ),
                ),
                None,
                palette,
            ))
            .child(pair(
                widgets::field(
                    "Clock",
                    Select::new(&form.clock).accessibility_label("Clock"),
                    None,
                    palette,
                ),
                if correspondence {
                    widgets::field(
                        "Days per move",
                        Select::new(&form.days).accessibility_label("Days per move"),
                        None,
                        palette,
                    )
                } else {
                    widgets::field(
                        "Increment",
                        Select::new(&form.increment).accessibility_label("Increment"),
                        None,
                        palette,
                    )
                },
            ))
            .child(pair(
                widgets::field(
                    "Variant",
                    Select::new(&form.variant).accessibility_label("Variant"),
                    None,
                    palette,
                ),
                widgets::field(
                    "Games start",
                    Select::new(&form.pair_in).accessibility_label("Games start"),
                    None,
                    palette,
                ),
            ))
            .when(!correspondence, |column| {
                column.child(widgets::field(
                    "Clocks start",
                    Select::new(&form.clocks_start).accessibility_label("Clocks start"),
                    None,
                    palette,
                ))
            })
            .when(standard, |column| {
                column.child(widgets::field(
                    "Starting position (FEN)",
                    Input::new(&form.fen).aria_label("Starting position (FEN)"),
                    None,
                    palette,
                ))
            })
            .child(form_switch(
                ("bulk-rated", "Rated"),
                form.rated,
                |form, on| form.rated = on,
                cx,
            ))
            .child(form_switch(
                ("bulk-message", "Message the players their game"),
                form.message,
                |form, on| form.message = on,
                cx,
            ))
            .children(rules)
            .children(self.reconnect_notice())
            .child(self.form_footer(form, palette, cx))
    }
}

impl Render for BulkPairings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let body = match &self.form {
            Some(form) => self.form_view(form, cx, &palette),
            None => v_flex()
                .gap(px(12.))
                .children(self.reconnect_notice())
                .child(self.list_view(cx, &palette)),
        };
        div().id("bulk-pairings").child(body)
    }
}

/// A switch of the form, writing its choice into the form.
fn form_switch(
    (id, label): (&'static str, &'static str),
    on: bool,
    set: fn(&mut Form, bool),
    cx: &Context<BulkPairings>,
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
                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                    if let Some(form) = &mut this.form {
                        set(form, *checked);
                    }
                    cx.notify();
                })),
        )
}

/// A rule of the games, on or off.
fn rule_switch(rule: BulkRule, on: bool, cx: &Context<BulkPairings>) -> Div {
    h_flex()
        .justify_between()
        .text_size(px(14.))
        .child(rule_label(rule))
        .child(
            Switch::new(SharedString::from(format!("bulk-rule-{}", rule.key())))
                .large()
                .checked(on)
                .accessibility_label(rule_label(rule))
                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                    if let Some(form) = &mut this.form {
                        form.rules.retain(|known| *known != rule);
                        if *checked {
                            form.rules.push(rule);
                        }
                    }
                    cx.notify();
                })),
        )
}
