//! New game against Stockfish: where the game starts (the standard
//! position, a Chess960 start, another variant, which Fairy-Stockfish plays, or a FEN), the clock,
//! the side the player takes, the engine's strength, and from the standard position who the
//! computer plays as: Stockfish, people of a rating band (their moves in the opening, then their
//! kind of mistakes, at no Stockfish strength), or a player whose downloaded games it imitates in
//! the opening (Player's games on the Database page). It opens on the current game's options.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, IndexPath, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shakmaty::Color;

use crate::board::{BoardState, ChessBoard};
use crate::game::chess960;
use crate::game_db::GameDbHandle;
use crate::theme::Palette;
use crate::widgets;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, PlayerName};
use kchess_contracts::types::DatabaseSource;
use kchess_domain::games::Clock;
use kchess_domain::games::computer::{Opponent, Sparring};
use kchess_domain::games::human;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui::icon;
use kchess_ui_app::core::AppCore;
use kchess_ui_app::log::ResultExt as _;

const INITIAL_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Start {
    Standard,
    Chess960,
    Variant,
    Fen,
}

/// The variants Fairy-Stockfish plays, in the variant list's order.
fn fairy_variants() -> impl Iterator<Item = Variant> {
    Variant::ALL
        .iter()
        .copied()
        .filter(|variant| !variant.standard_rules())
}

/// What the dialog starts: the setup, the clock, the player's side, Stockfish's level and who the
/// computer plays as.
pub(crate) struct Chosen {
    pub setup: Setup,
    pub clock: Option<Clock>,
    pub color: Color,
    pub level: String,
    pub opponent: Opponent,
}

pub(crate) struct GameOptions {
    start: Start,
    variant: Entity<SelectState<Vec<SharedString>>>,
    /// The variant game's position, when not its usual start.
    variant_fen: Entity<InputState>,
    number: Entity<InputState>,
    fen: Entity<InputState>,
    clock: Entity<SelectState<Vec<SharedString>>>,
    color: Entity<SelectState<Vec<SharedString>>>,
    level: Entity<SelectState<Vec<SharedString>>>,
    levels: Vec<String>,
    /// Stockfish, the rating bands (`human::BANDS`), then each player whose games were downloaded,
    /// as `opponents` lists them.
    opponent: Entity<SelectState<Vec<SharedString>>>,
    opponents: Vec<Sparring>,
    /// Their rating, read to set the strength to it.
    rating: Option<Task<()>>,
    preview: Entity<ChessBoard>,
    on_start: OnStart,
    _subscriptions: Vec<Subscription>,
}

/// What starts the chosen game.
type OnStart = Box<dyn Fn(Chosen, &mut Window, &mut App)>;

/// The current game's options, to open on.
pub(crate) struct Current {
    pub setup: Setup,
    pub clock: Option<Clock>,
    pub color: Color,
    pub level: String,
    pub opponent: Opponent,
}

impl GameOptions {
    pub(crate) fn new(
        current: Current,
        levels: (Vec<String>, Vec<SharedString>),
        on_start: impl Fn(Chosen, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> GameOptions {
        let variant = current.setup.variant;
        let fen = current.setup.fen.clone();
        let start = start_of(variant, &fen);
        let variant_row = fairy_variants()
            .position(|fairy| fairy == variant)
            .unwrap_or(0);
        let variant_select = cx.new(|cx| {
            SelectState::new(
                fairy_variants()
                    .map(|variant| SharedString::from(variant.label()))
                    .collect(),
                Some(IndexPath::new(variant_row)),
                window,
                cx,
            )
        });
        let number = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_value("518", window, cx);
            input
        });
        let fen_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .placeholder("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
            if start == Start::Fen {
                input.set_value(fen.clone(), window, cx);
            }
            input
        });
        // A variant game from another position (the analysis board's "Play from here") opens
        // with that position.
        let default_fen = variant.default_fen();
        let variant_fen = cx.new(|cx| {
            let label = fairy_variants()
                .nth(variant_row)
                .map_or("Variant", Variant::label);
            let mut input = InputState::new(window, cx).placeholder(format!("{label} start"));
            if start == Start::Variant && default_fen != fen {
                input.set_value(fen.clone(), window, cx);
            }
            input
        });
        let clock = clock_select(current.clock, window, cx);
        let color = cx.new(|cx| {
            SelectState::new(
                vec!["White".into(), "Black".into()],
                Some(IndexPath::new(usize::from(current.color == Color::Black))),
                window,
                cx,
            )
        });
        let (ids, labels) = levels;
        let level_row = ids.iter().position(|id| *id == current.level);
        let level =
            cx.new(|cx| SelectState::new(labels, level_row.map(IndexPath::new), window, cx));
        let (opponents, opponent) = opponent_select(&current.opponent, window, cx);
        let preview = cx.new(|_| ChessBoard::new(preview_state(&chess960(518))));
        let subscriptions = subscribe(
            &opponent,
            &number,
            &variant_select,
            &variant_fen,
            window,
            cx,
        );
        let mut options = GameOptions {
            start,
            variant: variant_select,
            variant_fen,
            number,
            fen: fen_input,
            clock,
            color,
            level,
            levels: ids,
            opponent,
            opponents,
            rating: None,
            preview,
            on_start: Box::new(on_start),
            _subscriptions: subscriptions,
        };
        if start == Start::Chess960 {
            // Open on the position number of the current Chess960 game when it is one.
            if let Some(n) = (0..960).find(|&n| chess960(n) == fen) {
                options
                    .number
                    .update(cx, |input, cx| input.set_value(n.to_string(), window, cx));
            }
        }
        options.refresh_preview(cx);
        options
    }

    /// Who is picked under _Opponent_: Stockfish, a band, or a player.
    fn opponent(&self, cx: &App) -> Opponent {
        let Some(row) = self.opponent.read(cx).selected_index(cx).map(|at| at.row) else {
            return Opponent::Engine;
        };
        let Some(row) = row.checked_sub(1) else {
            return Opponent::Engine;
        };
        if let Some(band) = human::BANDS.get(row) {
            return Opponent::People(*band);
        }
        self.opponents
            .get(row - human::BANDS.len())
            .cloned()
            .map_or(Opponent::Engine, Opponent::Player)
    }

    /// Set the strength to the picked player's latest rating in their games.
    fn match_rating(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Opponent::Player(sparring) = self.opponent(cx) else {
            self.rating = None;
            return;
        };
        let report = cx.global::<AppCore>().request(calls::GameDbPlayer {
            database: DatabaseId(sparring.database),
            name: PlayerName(sparring.player),
        });
        self.rating = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(report) = report.await.warn_on_err() else {
                return;
            };
            let Some(rating) = report.ratings.last().map(|rating| rating.rating) else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let Some(level) =
                    kchess_domain::training::engine_levels::nearest(&this.levels, rating)
                else {
                    return;
                };
                let row = this.levels.iter().position(|id| *id == level);
                this.level.update(cx, |select, cx| {
                    select.set_selected_index(row.map(IndexPath::new), window, cx)
                });
                cx.notify();
            })
            .ok();
        }));
    }

    /// The Chess960 number typed, when it is a whole number from 0 to 959 (`valid960`).
    fn number960(&self, cx: &App) -> Option<i64> {
        let text = self.number.read(cx).value();
        text.trim()
            .parse::<i64>()
            .ok()
            .filter(|n| (0..=959).contains(n))
    }

    /// The variant chosen under _Variant_.
    fn variant_text(&self, cx: &App) -> Option<Variant> {
        let row = self
            .variant
            .read(cx)
            .selected_index(cx)
            .map_or(0, |index| index.row);
        fairy_variants().nth(row)
    }

    fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        let fen = chess960(self.number960(cx).unwrap_or(518));
        let state = preview_state(&fen);
        self.preview
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    /// The variant's FEN when one is typed: None while it is empty.
    fn variant_fen(&self, cx: &App) -> Option<String> {
        let text = self.variant_fen.read(cx).value().trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    fn fen_problem(&self, cx: &App) -> Option<SharedString> {
        if self.start == Start::Variant {
            let variant = self.variant_text(cx)?;
            let fen = self.variant_fen(cx)?;
            return crate::game::setup_problem(variant, &fen).map(SharedString::from);
        }
        if self.start != Start::Fen {
            return None;
        }
        let text = self.fen.read(cx).value().trim().to_string();
        if text.is_empty() {
            return Some("Paste a FEN, or set up the position in the board editor".into());
        }
        crate::game::setup_problem(Variant::Standard, &text).map(SharedString::from)
    }

    fn number_problem(&self, cx: &App) -> Option<SharedString> {
        (self.start == Start::Chess960 && self.number960(cx).is_none())
            .then(|| "Enter a number from 0 to 959".into())
    }

    fn chosen(&self, cx: &App) -> Chosen {
        let setup = match self.start {
            Start::Standard => Setup::standard(),
            Start::Chess960 => Setup {
                variant: Variant::Chess960,
                fen: chess960(self.number960(cx).unwrap_or(518)),
            },
            Start::Variant => {
                let variant = self.variant_text(cx).unwrap_or(Variant::Crazyhouse);
                let fen = self
                    .variant_fen(cx)
                    .unwrap_or_else(|| variant.default_fen());
                Setup { variant, fen }
            }
            // A Chess960 position pasted here castles as Chess960 (`setup_from_fen`).
            Start::Fen => crate::game::setup_from_fen(self.fen.read(cx).value().trim()),
        };
        let row = |select: &Entity<SelectState<Vec<SharedString>>>| {
            select
                .read(cx)
                .selected_index(cx)
                .map_or(0, |index| index.row)
        };
        let clock = crate::game::CLOCKS
            .get(row(&self.clock))
            .and_then(|(_, clock)| *clock)
            .map(|(minutes, increment)| Clock { minutes, increment });
        Chosen {
            setup,
            clock,
            color: if row(&self.color) == 1 {
                Color::Black
            } else {
                Color::White
            },
            level: self
                .levels
                .get(row(&self.level))
                .cloned()
                .unwrap_or_else(|| "club".into()),
            // Their games start from the usual position; another start leaves them out.
            opponent: if self.start == Start::Standard {
                self.opponent(cx)
            } else {
                Opponent::Engine
            },
        }
    }

    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fen_problem(cx).is_some() || self.number_problem(cx).is_some() {
            return;
        }
        let chosen = self.chosen(cx);
        window.close_dialog(cx);
        (self.on_start)(chosen, window, cx);
    }

    fn randomize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(n) = crate::game::drawn(kchess_games::random_chess960()) else {
            return;
        };
        self.number
            .update(cx, |input, cx| input.set_value(n.to_string(), window, cx));
        self.refresh_preview(cx);
    }

    /// Where the game starts: the standard position, Chess960, a variant or a position.
    fn render_start(&self, selected: usize, palette: &Palette, cx: &Context<Self>) -> AnyElement {
        widgets::field(
            "Start from",
            {
                let options = cx.entity().downgrade();
                widgets::pill_tabs(
                    "start",
                    vec![
                        (None, "Standard".into()),
                        (None, "Chess960".into()),
                        (None, "Variant".into()),
                        (None, "A position".into()),
                    ],
                    selected,
                    move |index, _, cx| {
                        options
                            .update(cx, |this, cx| {
                                this.start = match index {
                                    1 => Start::Chess960,
                                    2 => Start::Variant,
                                    3 => Start::Fen,
                                    _ => Start::Standard,
                                };
                                cx.notify();
                            })
                            .ok();
                    },
                    palette,
                )
            },
            None,
            palette,
        )
        .into_any_element()
    }

    /// The clock and the side you play.
    fn render_clock_side(&self, palette: &Palette) -> AnyElement {
        h_flex()
            .gap(px(12.))
            .child(
                widgets::field(
                    "Clock",
                    Select::new(&self.clock).accessibility_label("Clock"),
                    None,
                    palette,
                )
                .flex_1(),
            )
            .child(
                widgets::field(
                    "You play",
                    Select::new(&self.color).accessibility_label("You play"),
                    None,
                    palette,
                )
                .flex_1(),
            )
            .into_any_element()
    }

    /// Cancelling, or starting the game when nothing blocks it.
    fn render_actions(&self, blocked: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .justify_end()
            .gap(px(8.))
            .child(
                Button::new("cancel-options")
                    .ghost()
                    .label("Cancel")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("start-game")
                    .primary()
                    .label("Start game")
                    .disabled(blocked)
                    .on_click(cx.listener(|this, _, window, cx| this.begin(window, cx))),
            )
    }
}

/// Where the dialog opens: the variant's start, Chess960, the standard start or a position.
fn start_of(variant: Variant, fen: &str) -> Start {
    if variant == Variant::Chess960 {
        Start::Chess960
    } else if variant != Variant::Standard {
        Start::Variant
    } else if fen == INITIAL_FEN {
        Start::Standard
    } else {
        Start::Fen
    }
}

/// The clock list, on the current game's clock.
fn clock_select(
    clock: Option<Clock>,
    window: &mut Window,
    cx: &mut Context<GameOptions>,
) -> Entity<SelectState<Vec<SharedString>>> {
    let clock_text = clock.map(|clock| format!("{}+{}", clock.minutes, clock.increment));
    let clock_row = crate::game::CLOCKS
        .iter()
        .position(|(label, _)| Some(*label) == clock_text.as_deref())
        .unwrap_or(0);
    cx.new(|cx| {
        SelectState::new(
            crate::game::CLOCKS
                .iter()
                .map(|(label, _)| SharedString::from(*label))
                .collect(),
            Some(IndexPath::new(clock_row)),
            window,
            cx,
        )
    })
}

/// The opponents to choose from, and their list on the current opponent.
fn opponent_select(
    current: &Opponent,
    window: &mut Window,
    cx: &mut Context<GameOptions>,
) -> (Vec<Sparring>, Entity<SelectState<Vec<SharedString>>>) {
    let (opponents, opponent_labels) = opponents(cx);
    let opponent_row = match current {
        Opponent::Engine => None,
        Opponent::People(band) => human::BANDS
            .iter()
            .position(|one| one == band)
            .map(|row| row + 1),
        Opponent::Player(sparring) => opponents
            .iter()
            .position(|one| one == sparring)
            .map(|row| row + 1 + human::BANDS.len()),
    }
    .unwrap_or(0);
    let opponent = cx.new(|cx| {
        SelectState::new(
            opponent_labels,
            Some(IndexPath::new(opponent_row)),
            window,
            cx,
        )
    });
    (opponents, opponent)
}

/// What the dialog follows: the opponent picked, the Chess960 number, the variant and its position.
fn subscribe(
    opponent: &Entity<SelectState<Vec<SharedString>>>,
    number: &Entity<InputState>,
    variant_select: &Entity<SelectState<Vec<SharedString>>>,
    variant_fen: &Entity<InputState>,
    window: &mut Window,
    cx: &mut Context<GameOptions>,
) -> Vec<Subscription> {
    vec![
        // A player picked: Stockfish takes their strength once their games run out. A band
        // picked: no Stockfish strength to choose.
        cx.subscribe_in(
            opponent,
            window,
            |this, _, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if matches!(event, SelectEvent::Confirm(Some(_))) {
                    this.match_rating(window, cx);
                    cx.notify();
                }
            },
        ),
        cx.subscribe(number, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refresh_preview(cx);
            }
        }),
        // The FEN's placeholder names the start it replaces: "Crazyhouse start".
        cx.subscribe_in(
            variant_select,
            window,
            |this, _, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                let label = this
                    .variant_text(cx)
                    .map_or("Variant start".to_string(), |variant| {
                        format!("{} start", variant.label())
                    });
                // A position the new variant refuses is the old variant's: it goes.
                let refused = match (this.variant_text(cx), this.variant_fen(cx)) {
                    (Some(variant), Some(fen)) => {
                        kchess_domain::rules::setup_start(variant, &fen).is_none()
                    }
                    _ => false,
                };
                this.variant_fen.update(cx, |input, cx| {
                    input.set_placeholder(label, window, cx);
                    if refused {
                        input.set_value("", window, cx);
                    }
                });
                cx.notify()
            },
        ),
        cx.subscribe(variant_fen, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        }),
    ]
}

/// The players whose games were downloaded (Player's games), each with the label it is offered
/// under, after Stockfish and the rating bands.
fn opponents(cx: &App) -> (Vec<Sparring>, Vec<SharedString>) {
    let mut labels = vec![SharedString::new_static("Stockfish")];
    labels.extend(
        human::BANDS
            .iter()
            .map(|band| SharedString::from(human::name(*band))),
    );
    let opponents = cx
        .global::<GameDbHandle>()
        .0
        .read(cx)
        .databases(cx)
        .iter()
        .filter(|info| info.source == DatabaseSource::Player)
        .filter_map(|info| {
            let player = info.player.as_ref()?;
            labels.push(info.name.clone().into());
            Some(Sparring {
                database: info.id.clone(),
                player: player.username.clone(),
            })
        })
        .collect();
    (opponents, labels)
}

/// The Chess960 start shown beside its number.
fn preview_state(fen: &str) -> BoardState {
    BoardState::preview(
        fen,
        kchess_domain::variant::Variant::Chess960,
        shakmaty::Color::White,
        None,
    )
}

impl Render for GameOptions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let fen_problem = self.fen_problem(cx);
        let number_problem = self.number_problem(cx);
        let blocked = fen_problem.is_some() || number_problem.is_some();
        let people =
            self.start == Start::Standard && matches!(self.opponent(cx), Opponent::People(_));
        let selected = match self.start {
            Start::Standard => 0,
            Start::Chess960 => 1,
            Start::Variant => 2,
            Start::Fen => 3,
        };
        let hint = self
            .variant_text(cx)
            .map(|variant| variant.hint().to_string());
        v_flex()
            .gap(px(16.))
            .child(self.render_start(selected, &palette, cx))
            .when(self.start == Start::Chess960, |form| {
                form.child(
                    h_flex()
                        .items_end()
                        .gap(px(8.))
                        .child(
                            widgets::field(
                                "Position number (0–959)",
                                Input::new(&self.number).aria_label("Position number (0–959)"),
                                number_problem.clone(),
                                &palette,
                            )
                            .flex_1(),
                        )
                        .child(
                            Button::new("random-960")
                                .outline()
                                .icon(icon("shuffle"))
                                .label("Random")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.randomize(window, cx)),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .justify_center()
                        .child(div().w(px(180.)).child(crate::board::cached(&self.preview))),
                )
            })
            .when(self.start == Start::Variant, |form| {
                form.child(
                    widgets::field(
                        "Variant",
                        Select::new(&self.variant).accessibility_label("Choose a variant"),
                        None,
                        &palette,
                    )
                    .children(hint.map(|hint| {
                        div()
                            .text_size(px(13.))
                            .text_color(palette.text_muted)
                            .child(hint)
                    })),
                )
                .child(widgets::field(
                    "Start from a FEN (optional)",
                    Input::new(&self.variant_fen).aria_label("Start from a FEN (optional)"),
                    fen_problem.clone(),
                    &palette,
                ))
            })
            .when(self.start == Start::Fen, |form| {
                form.child(widgets::field(
                    "FEN",
                    Input::new(&self.fen).aria_label("FEN"),
                    fen_problem.clone(),
                    &palette,
                ))
            })
            .child(self.render_clock_side(&palette))
            .when(self.start == Start::Standard, |form| {
                form.child(widgets::field(
                    "Opponent",
                    Select::new(&self.opponent).accessibility_label("Opponent"),
                    None,
                    &palette,
                ))
            })
            // People of a band play at their own strength.
            .when(!people, |form| {
                form.child(widgets::field(
                    "Stockfish strength",
                    Select::new(&self.level).accessibility_label("Stockfish strength"),
                    None,
                    &palette,
                ))
            })
            .child(self.render_actions(blocked, cx))
    }
}

/// Open the dialog over the window.
pub(crate) fn open(options: Entity<GameOptions>, window: &mut Window, cx: &mut App) {
    crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
        dialog
            .title("New game against Stockfish")
            .w(px(512.))
            .child(options.clone())
    });
}
