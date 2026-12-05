//! The new-game form (`New game over the board`): the variant, its start, the clock and odds.

use super::*;

/// Starts the game the form chose, from its setup and clock.
type StartGame = Box<dyn Fn(Setup, Option<LocalClock>, &mut Window, &mut App)>;

/// The new-game form (`New game over the board`): the variant, its start, the clock and odds.
pub(super) struct NewGame {
    variant: Entity<SelectState<Vec<SharedString>>>,
    number: Entity<InputState>,
    fen: Entity<InputState>,
    clock: Entity<SelectState<Vec<SharedString>>>,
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
        let variant = cx.new(|cx| {
            SelectState::new(
                Variant::ALL
                    .iter()
                    .map(|variant| SharedString::from(variant.label()))
                    .collect(),
                Some(IndexPath::new(row)),
                window,
                cx,
            )
        });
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
            let label = format!("{} start", current_variant.label());
            let mut input = InputState::new(window, cx).placeholder(label);
            if let Some(fen) = typed_fen {
                input.set_value(fen, window, cx);
            }
            input
        });
        let clock = cx.new(|cx| {
            SelectState::new(
                crate::game::CLOCKS
                    .iter()
                    .map(|(label, _)| SharedString::from(*label))
                    .collect(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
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
                    let label = format!("{} start", this.chosen_variant(cx).label());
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
        let row = self
            .variant
            .read(cx)
            .selected_index(cx)
            .map_or(0, |index| index.row);
        Variant::ALL.get(row).copied().unwrap_or_default()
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
        let row = self
            .clock
            .read(cx)
            .selected_index(cx)
            .map_or(0, |index| index.row);
        chosen_clock(row, self.odds.read(cx).value().as_ref())
    }
}

/// The Chess960 start a game from `current` was numbered, when it is one.
fn chess960_number(current: &Setup) -> Option<i64> {
    (current.variant == Variant::Chess960)
        .then(|| (0..960).find(|&n| chess960(n) == current.fen))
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

/// The Chess960 position number typed, from 0 to 959.
fn number960(text: &str) -> Option<i64> {
    text.trim()
        .parse::<i64>()
        .ok()
        .filter(|n| (0..=959).contains(n))
}

/// Why the FEN typed cannot start a game of `variant`; nothing for Chess960 (a number chooses
/// its start) or an empty field (the usual start).
fn fen_problem(variant: Variant, fen: &str) -> Option<&'static str> {
    let text = fen.trim();
    if variant == Variant::Chess960 || text.is_empty() {
        return None;
    }
    crate::game::setup_problem(variant, text)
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
    let (minutes, increment) = crate::game::CLOCKS.get(row).and_then(|(_, clock)| *clock)?;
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

impl Render for NewGame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let variant = self.chosen_variant(cx);
        let hint = Some(variant.hint().to_string());
        let setup = self.setup(cx);
        let no_clock = self
            .clock
            .read(cx)
            .selected_index(cx)
            .is_none_or(|index| index.row == 0);
        v_flex()
            .gap(px(16.))
            .child(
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
            .when(variant == Variant::Chess960, |form| {
                form.child(
                    h_flex()
                        .items_end()
                        .gap(px(8.))
                        .child(
                            widgets::field(
                                "Position number (0–959)",
                                Input::new(&self.number).aria_label("Position number (0–959)"),
                                self.number960(cx)
                                    .is_none()
                                    .then(|| "Enter a number from 0 to 959".into()),
                                &palette,
                            )
                            .flex_1(),
                        )
                        .child(
                            Button::new("random-960")
                                .outline()
                                .icon(icon("shuffle"))
                                .label("Random")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    let Some(n) =
                                        crate::game::drawn(kchess_games::random_chess960())
                                    else {
                                        return;
                                    };
                                    this.number.update(cx, |input, cx| {
                                        input.set_value(n.to_string(), window, cx)
                                    });
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(variant != Variant::Chess960, |form| {
                form.child(widgets::field(
                    "Start from a FEN (optional)",
                    Input::new(&self.fen).aria_label("Start from a FEN (optional)"),
                    self.fen_problem(cx),
                    &palette,
                ))
            })
            .child(
                h_flex()
                    .gap(px(12.))
                    .items_start()
                    .child(
                        widgets::field(
                            "Clock",
                            Select::new(&self.clock).accessibility_label("Clock"),
                            None,
                            &palette,
                        )
                        .flex_1(),
                    )
                    .child(
                        widgets::field(
                            "Black's minutes (odds)",
                            Input::new(&self.odds)
                                .aria_label("Black's minutes (odds)")
                                .disabled(no_clock),
                            None,
                            &palette,
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(palette.text_muted)
                                .child("Leave empty for equal time"),
                        )
                        .flex_1(),
                    ),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("cancel-local")
                            .ghost()
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("start-local")
                            .primary()
                            .label("Start")
                            .disabled(setup.is_none())
                            .on_click(cx.listener(|this, _, window, cx| {
                                let Some(setup) = this.setup(cx) else {
                                    return;
                                };
                                let clock = this.clock(cx);
                                window.close_dialog(cx);
                                (this.on_start)(setup, clock, window, cx);
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Setup, Variant, chess960, chess960_number, chosen_clock, chosen_setup, fen_problem,
        number960, own_start,
    };
    use kchess_domain::games::Clock;
    use kchess_domain::games::local::{LocalClock, LocalGame};

    const ENDGAME: &str = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";

    #[test]
    fn a_chess960_number_is_from_0_to_959() {
        assert_eq!(number960("0"), Some(0));
        assert_eq!(number960(" 959 "), Some(959));
        for refused in ["960", "-1", "", "five", "1.5"] {
            assert_eq!(number960(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn a_chess960_game_is_chosen_by_its_number_whatever_the_fen() {
        let setup = chosen_setup(Variant::Chess960, "518", "not-a-fen");
        assert_eq!(
            setup,
            Some(Setup {
                variant: Variant::Chess960,
                fen: chess960(518),
            })
        );
        assert_eq!(fen_problem(Variant::Chess960, "not-a-fen"), None);
    }

    #[test]
    fn a_chess960_game_without_a_number_cannot_start() {
        assert_eq!(chosen_setup(Variant::Chess960, "1000", ""), None);
    }

    #[test]
    fn an_empty_fen_starts_the_variants_usual_position() {
        for variant in Variant::ALL
            .iter()
            .copied()
            .filter(|variant| *variant != Variant::Chess960)
        {
            assert_eq!(chosen_setup(variant, "", "  "), Some(Setup::of(variant)));
            assert_eq!(fen_problem(variant, "  "), None);
        }
    }

    #[test]
    fn a_typed_fen_is_trimmed_and_kept_in_its_variant() {
        let typed = format!(" {ENDGAME} ");
        assert_eq!(
            chosen_setup(Variant::KingOfTheHill, "", &typed),
            Some(Setup {
                variant: Variant::KingOfTheHill,
                fen: ENDGAME.to_string(),
            })
        );
        assert_eq!(
            chosen_setup(Variant::Standard, "", &typed),
            Some(Setup {
                variant: Variant::Standard,
                fen: ENDGAME.to_string(),
            })
        );
    }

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

    #[test]
    fn the_form_opens_on_a_chess960_games_number() {
        let current = Setup {
            variant: Variant::Chess960,
            fen: chess960(42),
        };
        assert_eq!(chess960_number(&current), Some(42));
        assert_eq!(own_start(&current), None);
        assert_eq!(chess960_number(&Setup::standard()), None);
    }

    #[test]
    fn the_form_opens_on_the_position_a_game_started_from_unless_it_is_the_usual_one() {
        assert_eq!(own_start(&Setup::standard()), None);
        assert_eq!(own_start(&Setup::of(Variant::Horde)), None);
        let endgame = Setup {
            variant: Variant::Standard,
            fen: ENDGAME.to_string(),
        };
        assert_eq!(own_start(&endgame).as_deref(), Some(ENDGAME));
    }

    #[test]
    fn no_clock_is_an_untimed_game() {
        assert_eq!(chosen_clock(0, "3"), None);
        assert_eq!(chosen_clock(crate::game::CLOCKS.len(), ""), None);
    }

    #[test]
    fn a_clock_gives_both_sides_the_same_time_without_odds() {
        let clock = chosen_clock(1, "");
        let three_two = Clock {
            minutes: 3.,
            increment: 2.,
        };
        assert_eq!(
            clock,
            Some(LocalClock {
                white: three_two,
                black: three_two,
            })
        );
    }

    #[test]
    fn blacks_minutes_give_odds_from_one_minute() {
        let black = |odds: &str| chosen_clock(4, odds).map(|clock| clock.black);
        assert_eq!(
            black(" 1 "),
            Some(Clock {
                minutes: 1.,
                increment: 0.,
            })
        );
        for even in ["0.5", "0", "-3", "five"] {
            assert_eq!(
                black(even).map(|clock| clock.minutes),
                Some(10.),
                "{even:?}"
            );
        }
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
