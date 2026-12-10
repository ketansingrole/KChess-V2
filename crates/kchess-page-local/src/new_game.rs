//! The new-game form (`New game over the board`): the variant, its start, the clock and odds.

use super::*;
use crate::game::new_game::{self, Choices, number960};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

/// Starts the game the form chose, from its setup and clock.
type StartGame = Box<dyn Fn(Setup, Option<LocalClock>, &mut Window, &mut App)>;

/// The new-game form (`New game over the board`): the variant, its start, the clock and odds.
pub(super) struct NewGame {
    variant: Choices,
    number: Entity<InputState>,
    fen: Entity<InputState>,
    clock: Choices,
    odds: Entity<InputState>,
    on_start: StartGame,
    _subscriptions: Vec<Subscription>,
}

impl NewGame {
    pub(super) fn new(
        current: &Setup,
        on_start: impl Fn(Setup, Option<LocalClock>, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> NewGame {
        // The form opens on the game being played: its variant, its Chess960 number, or the
        // position it started from.
        let current_variant = current.variant;
        let row = Variant::ALL
            .iter()
            .position(|variant| *variant == current_variant)
            .unwrap_or(0);
        let variant = new_game::variant_select(|| Variant::ALL.iter().copied(), row, window, cx);
        let current_number = chess960_number(current);
        let number = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            let n = current_number
                .or_else(|| crate::game::drawn(kchess_games::random_chess960()))
                .unwrap_or(518);
            input.set_value(n.to_string(), window, cx);
            input
        });
        let typed_fen = own_start(current);
        let fen = cx.new(|cx| {
            let label = new_game::start_label(current_variant);
            let mut input = InputState::new(window, cx).placeholder(label);
            if let Some(fen) = typed_fen {
                input.set_value(fen, window, cx);
            }
            input
        });
        let clock = new_game::clock_select(0, window, cx);
        let odds = cx.new(|cx| InputState::new(window, cx));
        let refresh = |_: &mut NewGame,
                       _: Entity<InputState>,
                       _: &InputEvent,
                       cx: &mut Context<NewGame>| cx.notify();
        let subscriptions = vec![
            cx.subscribe(&number, refresh),
            cx.subscribe(&fen, refresh),
            cx.subscribe(&odds, refresh),
            // The FEN's placeholder names the start it replaces: "Crazyhouse start".
            cx.subscribe_in(
                &variant,
                window,
                |this, _, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                    let label = new_game::start_label(this.chosen_variant(cx));
                    this.fen
                        .update(cx, |input, cx| input.set_placeholder(label, window, cx));
                    cx.notify()
                },
            ),
            cx.subscribe(&clock, |_, _, _: &SelectEvent<Vec<SharedString>>, cx| {
                cx.notify()
            }),
        ];
        NewGame {
            variant,
            number,
            fen,
            clock,
            odds,
            on_start: Box::new(on_start),
            _subscriptions: subscriptions,
        }
    }

    fn chosen_variant(&self, cx: &App) -> Variant {
        Variant::ALL
            .get(new_game::row(&self.variant, cx))
            .copied()
            .unwrap_or_default()
    }

    fn number960(&self, cx: &App) -> Option<i64> {
        number960(self.number.read(cx).value().as_ref())
    }

    fn fen_problem(&self, cx: &App) -> Option<SharedString> {
        fen_problem(self.chosen_variant(cx), self.fen.read(cx).value().as_ref())
            .map(SharedString::from)
    }

    /// The chosen start, or `None` while the form has a problem.
    fn setup(&self, cx: &App) -> Option<Setup> {
        chosen_setup(
            self.chosen_variant(cx),
            self.number.read(cx).value().as_ref(),
            self.fen.read(cx).value().as_ref(),
        )
    }

    /// The chosen clock: equal times unless Black's minutes give odds.
    fn clock(&self, cx: &App) -> Option<LocalClock> {
        chosen_clock(
            new_game::row(&self.clock, cx),
            self.odds.read(cx).value().as_ref(),
        )
    }
}

/// The Chess960 start a game from `current` was numbered, when it is one.
fn chess960_number(current: &Setup) -> Option<i64> {
    (current.variant == Variant::Chess960)
        .then(|| new_game::chess960_number(&current.fen))
        .flatten()
}

/// The FEN the form opens with: the position the game being played started from, when it is not
/// its variant's usual start (Chess960 has its number instead).
fn own_start(current: &Setup) -> Option<String> {
    let usual = match current.variant {
        Variant::Chess960 => return None,
        variant => variant.default_fen(),
    };
    (usual != current.fen).then(|| current.fen.clone())
}

/// Why the FEN typed cannot start a game of `variant`; nothing for Chess960 (a number chooses
/// its start) or an empty field (the usual start).
fn fen_problem(variant: Variant, fen: &str) -> Option<String> {
    let text = fen.trim();
    if variant == Variant::Chess960 || text.is_empty() {
        return None;
    }
    crate::game::setup_problem(variant, text).map(|problem| kchess_ui::text::said(&problem))
}

/// The start the form has chosen from its variant, Chess960 number and FEN as typed, or `None`
/// while it has a problem. A standard FEN that castles from Chess960 squares is a Chess960 game.
fn chosen_setup(variant: Variant, number: &str, fen: &str) -> Option<Setup> {
    if variant == Variant::Chess960 {
        return number960(number).map(|n| Setup {
            variant,
            fen: chess960(n),
        });
    }
    let text = fen.trim();
    if text.is_empty() {
        return Some(Setup::of(variant));
    }
    if fen_problem(variant, text).is_some() {
        return None;
    }
    Some(if variant == Variant::Standard {
        crate::game::setup_from_fen(text)
    } else {
        Setup {
            variant,
            fen: text.to_string(),
        }
    })
}

/// The clock at `row` of `CLOCKS`, none for "∞": equal times unless Black's minutes as typed
/// (`odds`, at least one, and no more than a game may start with) give odds.
fn chosen_clock(row: usize, odds: &str) -> Option<LocalClock> {
    let (minutes, increment) = new_game::clock_at(row)?;
    let odds = odds.trim().parse::<f64>().ok().filter(|m| {
        *m >= 1.
            && Clock {
                minutes: *m,
                increment,
            }
            .fits()
    });
    Some(LocalClock {
        white: Clock { minutes, increment },
        black: Clock {
            minutes: odds.unwrap_or(minutes),
            increment,
        },
    })
}

impl NewGame {
    /// Chess960's position number, with a random one.
    fn render_chess960(&self, cx: &Context<Self>, palette: &Palette) -> Div {
        new_game::chess960_field(
            &self.number,
            self.number960(cx)
                .is_none()
                .then(|| text::local::ENTER_A_NUMBER_FROM_0_TO.into()),
            cx.listener(|this, _, window, cx| {
                if new_game::draw_number(&this.number, window, cx) {
                    cx.notify();
                }
            }),
            palette,
        )
    }

    /// The clock, and Black's minutes for odds (none without a clock).
    fn render_clock_fields(&self, no_clock: bool, palette: &Palette) -> Div {
        h_flex()
            .gap(space::M)
            .items_start()
            .child(
                widgets::field(
                    text::local::CLOCK.as_str(),
                    Select::new(&self.clock).accessibility_label(text::local::CLOCK),
                    None,
                    palette,
                )
                .flex_1(),
            )
            .child(
                widgets::field(
                    text::local::BLACKS_MINUTES_ODDS.as_str(),
                    Input::new(&self.odds)
                        .aria_label(text::local::BLACKS_MINUTES_ODDS)
                        .disabled(no_clock),
                    None,
                    palette,
                )
                .child(
                    div()
                        .text_size(font::BODY)
                        .text_color(palette.text_muted)
                        .child(text::local::LEAVE_EMPTY_FOR_EQUAL_TIME),
                )
                .flex_1(),
            )
    }
}

impl Render for NewGame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let variant = self.chosen_variant(cx);
        let hint = Some(text::variant_hint(variant).as_str().to_string());
        let setup = self.setup(cx);
        let no_clock = self
            .clock
            .read(cx)
            .selected_index(cx)
            .is_none_or(|index| index.row == 0);
        v_flex()
            .gap(space::L)
            .child(new_game::variant_field(&self.variant, hint, &palette))
            .when(variant == Variant::Chess960, |form| {
                form.child(self.render_chess960(cx, &palette))
            })
            .when(variant != Variant::Chess960, |form| {
                form.child(new_game::start_fen_field(
                    &self.fen,
                    self.fen_problem(cx),
                    &palette,
                ))
            })
            .child(self.render_clock_fields(no_clock, &palette))
            .child(new_game::actions(
                "cancel-local",
                ("start-local", text::local::START.as_str()),
                setup.is_none(),
                cx.listener(|this, _, window, cx| {
                    let Some(setup) = this.setup(cx) else {
                        return;
                    };
                    let clock = this.clock(cx);
                    window.close_dialog(cx);
                    (this.on_start)(setup, clock, window, cx);
                }),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Setup, Variant, chess960, chosen_clock, chosen_setup, fen_problem};

    use kchess_domain::games::local::LocalGame;

    #[test]
    fn a_standard_fen_castling_from_chess960_squares_plays_as_chess960() {
        let fen = chess960(0);
        let setup = chosen_setup(Variant::Standard, "", &fen);
        assert_eq!(setup.map(|setup| setup.variant), Some(Variant::Chess960));
    }

    #[test]
    fn a_position_the_variants_rules_refuse_cannot_start() {
        // Racing Kings has no pawns.
        let standard = Variant::Standard.default_fen();
        assert!(fen_problem(Variant::RacingKings, &standard).is_some());
        assert_eq!(chosen_setup(Variant::RacingKings, "", &standard), None);
        assert!(fen_problem(Variant::Crazyhouse, "not-a-fen").is_some());
    }

    /// Odds a game cannot start with ("200", or "inf", which reads as a number in Rust) closed
    /// the form and started nothing: the game refused the clock and only logged why.
    #[test]
    fn odds_no_game_could_start_with_give_equal_time() {
        for even in ["181", "1e306", "inf", "infinity", "NaN"] {
            let clock = chosen_clock(4, even);
            assert_eq!(
                clock.map(|clock| clock.black.minutes),
                Some(10.),
                "{even:?}"
            );
        }
        assert_eq!(
            chosen_clock(4, "180").map(|clock| clock.black.minutes),
            Some(180.)
        );
    }

    #[test]
    fn every_clock_the_form_chooses_starts_a_game() {
        for row in 0..crate::game::CLOCKS.len() {
            for odds in ["", "1", "180", "181", "inf", "NaN", "-1"] {
                let mut game = match LocalGame::resume(None, 0.) {
                    Ok(game) => game,
                    Err(cause) => panic!("a new game: {cause}"),
                };
                let clock = chosen_clock(row, odds);
                assert_eq!(
                    game.start(Setup::standard(), clock, 0.),
                    Ok(()),
                    "row {row}, odds {odds:?}"
                );
            }
        }
    }
}
