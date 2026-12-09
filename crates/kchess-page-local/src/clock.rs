//! The Over the board page's chess clock: its two faces, presses, pauses and their history.

use super::*;
use kchess_ui::space;
use kchess_ui::type_scale;

impl LocalPage {
    pub(super) fn clock_snapshot(&self) -> Snapshot {
        Snapshot {
            source: HistoryKind::Clock,
            setup: Setup::standard(),
            moves: Vec::new(),
            white: "Bottom player".into(),
            black: "Top player".into(),
            result: kchess_domain::result::GameResult::Unknown,
            reason: self.clock.reason(),
            time_control: self.clock.time_control(),
            clock_summary: Some(self.clock.summary()),
        }
    }

    fn clock_changed(&mut self, cx: &mut Context<Self>) {
        if self.clock.running.is_some() && self.clock_ticker.is_none() {
            self.clock_ticker = Some(crate::timer::every(crate::timer::TICK, cx, |this, cx| {
                let now = this.now();
                if this.clock.expire(now) {
                    crate::sound::play(crate::sound::Sound::LowTime, cx);
                    this.clock_flagged(cx);
                }
                let shown =
                    [Side::Top, Side::Bottom].map(|side| clock_face(this.clock.left(side, now)));
                if this.clock_faces.changed(shown) {
                    cx.notify();
                }
                true
            }));
        } else if self.clock.running.is_none() {
            self.clock_ticker = None;
        }
        cx.notify();
    }

    /// A flag fell: the session is saved to history as it ended.
    fn clock_flagged(&mut self, cx: &mut Context<Self>) {
        let (source, has_play) = (self.clock_snapshot(), self.clock.has_play());
        if let Some(history) = &mut self.clock_history {
            history.save(true, source, has_play, cx);
        }
        self.clock_changed(cx);
    }

    fn press(&mut self, side: Side, cx: &mut Context<Self>) {
        if self.clock.press(side, self.now()) {
            crate::sound::play(crate::sound::Sound::LowTime, cx);
            self.clock_flagged(cx);
        }
        self.clock_changed(cx);
    }

    fn start_or_pause(&mut self, cx: &mut Context<Self>) {
        let now = self.now();
        let fell = if self.clock.running.is_some() {
            self.clock.pause(now)
        } else {
            if self.clock.flagged.is_some() {
                self.reset_clock_history(cx);
            }
            self.clock.start(now)
        };
        if fell {
            crate::sound::play(crate::sound::Sound::LowTime, cx);
            self.clock_flagged(cx);
        }
        self.clock_changed(cx);
    }

    fn reset_clock(&mut self, cx: &mut Context<Self>) {
        self.reset_clock_history(cx);
        self.clock.reset();
        self.clock_changed(cx);
    }

    fn reset_clock_history(&mut self, cx: &mut Context<Self>) {
        let (source, has_play) = (self.clock_snapshot(), self.clock.has_play());
        if let Some(history) = &mut self.clock_history {
            history.reset(source, has_play, cx);
        }
    }

    pub(super) fn configure_clock(&mut self, cx: &mut Context<Self>) {
        let typed = self
            .clock_inputs
            .each_ref()
            .map(|input| input.read(cx).value().to_string());
        let config = clock_config(self.clock.config, typed.each_ref().map(String::as_str));
        self.clock.configure(config);
        cx.notify();
    }

    /// The chess clock's keys (`CLOCK_KEYS`) when the page itself has focus (not a text field).
    pub(super) fn clock_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !crate::board::page_has_keys(&self.focus, window, cx)
            || event.keystroke.modifiers.modified()
        {
            return;
        }
        let Some(action) = page_key(CLOCK_KEYS, &event.keystroke.key) else {
            return;
        };
        match action {
            ClockKey::Press => match self.clock.running {
                Some(side) => self.press(side, cx),
                // A clock standing starts as Start starts it: a pause resumes the side it
                // stopped. Pressing for Player 1 gave Player 2 the turn whoever's was paused.
                None if self.clock.flagged.is_none() => self.start_or_pause(cx),
                None => {}
            },
            ClockKey::Pause => {
                if self.clock.running.is_some() {
                    self.start_or_pause(cx);
                }
            }
        }
        cx.stop_propagation();
    }

    /// How far a clock face is turned (`clock_rotation`), so a player across the table
    /// reads it the right way up.
    fn rotation(side: Side, cx: &App) -> u16 {
        let turned = crate::prefs::get(cx).clock_rotation.unwrap_or_default();
        quarter_turn(if side == Side::Top {
            turned.top
        } else {
            turned.bottom
        })
    }

    /// A quarter turn clockwise.
    fn rotate(side: Side, cx: &mut App) {
        let mut turned = crate::prefs::get(cx).clock_rotation.unwrap_or_default();
        let degrees = f64::from(next_quarter_turn(Self::rotation(side, cx)));
        if side == Side::Top {
            turned.top = degrees;
        } else {
            turned.bottom = degrees;
        }
        crate::prefs::set(cx, ViewPreference::ClockRotation(Some(turned)));
    }

    /// A player's clock face: their time, moves and state, turned as set; a press ends their
    /// turn.
    fn clock_face(
        &mut self,
        (side, index): (Side, usize),
        now: f64,
        digits: Pixels,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let time = format_clock(self.clock.left(side, now));
        let state = face_state(&self.clock, side);
        let (background, foreground) = match face_tone(&self.clock, side, &time) {
            FaceTone::Alarm => (palette.error, palette.bg),
            FaceTone::Running => (palette.primary, palette.bg),
            FaceTone::Idle => (palette.elevated, palette.text),
        };
        let moves = self.clock.moves.get(side);
        let rotation = Self::rotation(side, cx);
        if rotation == 0
            // gpui-lints: allow(assign_in_render) a cache of textures drawn at the window's scale, let go once unturned
            && let Some((_, old)) = self.turned.remove(&index)
        {
            cx.drop_image(old, Some(window));
        }
        let turned = (rotation != 0).then(|| {
            let lines = [
                (format!("Player {index}"), 14., true, 0.75),
                (time.clone(), 120., true, 1.),
                (
                    crate::widgets::format_counted(moves as f64, "move", "moves"),
                    14.,
                    false,
                    0.75,
                ),
                (state.to_string(), 12., true, 1.),
            ];
            self.turned_face(index, lines, foreground, rotation, window, cx)
        });
        let content = v_flex()
            .items_center()
            .gap(space::M)
            .child(
                div()
                    .text_size(type_scale::HEADLINE)
                    .font_weight(FontWeight::MEDIUM)
                    .opacity(0.75)
                    .child(format!("Player {index}")),
            )
            .child(crate::widgets::timer(time.clone(), digits))
            .child(div().text_size(type_scale::HEADLINE).opacity(0.75).child(
                crate::widgets::format_counted(moves as f64, "move", "moves"),
            ))
            .child(
                div()
                    .text_size(type_scale::CALLOUT)
                    .font_weight(FontWeight::MEDIUM)
                    .child(state),
            );
        div()
            .id(("clock-face", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border)
            .bg(background)
            .text_color(foreground)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.press(side, cx)))
            .aria_label(format!(
                "Player {index} clock, {time}. Press after your move."
            ))
            .map(|face| match turned.flatten() {
                Some(image) => face.child(image),
                None => face.child(content),
            })
    }

    /// A turned face's text, drawn as a picture turned `rotation` degrees and kept until its
    /// text, colour or turn changes.
    fn turned_face(
        &mut self,
        index: usize,
        lines: [(String, f32, bool, f32); 4],
        foreground: Hsla,
        rotation: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Img> {
        let rgb = Rgba::from(foreground);
        let color = format!(
            "#{:02x}{:02x}{:02x}",
            (rgb.r * 255.).round() as u8,
            (rgb.g * 255.).round() as u8,
            (rgb.b * 255.).round() as u8
        );
        let key = format!("{lines:?}{color}{rotation}");
        let image = match self.turned.get(&index) {
            Some((shown, image)) if *shown == key => Some(image.clone()),
            _ => kchess_ui_board::game_image::rotated_text_image(
                &lines.map(
                    |(text, size, bold, opacity)| kchess_ui_board::game_image::TextLine {
                        text,
                        size,
                        bold,
                        opacity,
                    },
                ),
                &color,
                rotation,
                window.scale_factor(),
            )
            .ok()
            .inspect(|image| {
                // gpui-lints: allow(assign_in_render) a cache of textures drawn at the window's scale, made as drawn
                if let Some((_, old)) = self.turned.insert(index, (key, image.clone())) {
                    cx.drop_image(old, Some(window));
                }
            }),
        };
        image.map(|image| {
            img(image)
                .size_full()
                .p(space::L)
                .object_fit(ObjectFit::Contain)
        })
    }

    /// The clock's settings, Reset and Start, in the shared board's panel's place and size.
    fn render_clock_panel(
        &self,
        board_size: Pixels,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let [top_minutes, bottom_minutes, increment] = &self.clock_inputs;
        let number = |input: &Entity<InputState>, name: &'static str, unit: &'static str| {
            h_flex()
                .gap(space::S_NUDGE)
                .text_size(type_scale::BODY)
                .text_color(palette.text_muted)
                .child(
                    div()
                        .w(px(64.))
                        .child(Input::new(input).small().aria_label(name)),
                )
                .child(unit)
        };
        let row = |title: &'static str, control: AnyElement| {
            widgets::setting_row(widgets::setting_info(title, None, palette), control)
        };
        let rotate = h_flex()
            .gap(space::S)
            .children(
                [(Side::Top, 1usize), (Side::Bottom, 2)].map(|(side, index)| {
                    let degrees = Self::rotation(side, cx);
                    Button::new(("clock-rotate", index))
                        .small()
                        .outline()
                        .icon(icon("rotate-cw"))
                        .label(format!("{index} · {degrees}°"))
                        .accessibility_label(format!(
                            "Rotate Player {index} clock, currently {degrees} degrees"
                        ))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            Self::rotate(side, cx);
                            cx.notify();
                        }))
                }),
            );
        let running = self.clock.running.is_some();
        let zen = crate::settings::frontend(cx).zen_mode;
        // The shared board's panel's place and size, its actions at the foot as there.
        widgets::side_panel(palette)
            .id("local-clock-panel")
            .h(self.layout.panel_height(board_size))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(if zen { PANEL_ZEN } else { PANEL_MAX })
            .child(widgets::setting_list(
                [
                    row(
                        "Player 1",
                        number(top_minutes, "Player 1 minutes", "min").into_any_element(),
                    ),
                    row(
                        "Player 2",
                        number(bottom_minutes, "Player 2 minutes", "min").into_any_element(),
                    ),
                    row(
                        "Increment",
                        number(increment, "Increment in seconds", "s").into_any_element(),
                    ),
                    row(
                        "Layout",
                        div()
                            .w(px(160.))
                            .child(
                                Select::new(&self.clock_layout)
                                    .small()
                                    .accessibility_label("Clock layout"),
                            )
                            .into_any_element(),
                    ),
                    row("Rotate", rotate.into_any_element()),
                ],
                palette,
            ))
            .child(div().flex_1())
            .child(
                h_flex()
                    .gap(space::S)
                    .pt(space::M)
                    .border_t_1()
                    .border_color(palette.border)
                    .child(
                        Button::new("clock-reset")
                            .outline()
                            .flex_1()
                            .icon(icon("rotate-ccw"))
                            .label("Reset")
                            .on_click(cx.listener(|this, _, _, cx| this.reset_clock(cx))),
                    )
                    .child(
                        Button::new("clock-start")
                            .primary()
                            .flex_1()
                            .icon(if running { icon("pause") } else { icon("play") })
                            .label(if running { "Pause" } else { "Start" })
                            .tooltip("Space switches turns · P pauses")
                            .on_click(cx.listener(|this, _, _, cx| this.start_or_pause(cx))),
                    ),
            )
    }

    pub(super) fn render_clock(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = self.now();
        let vertical = clock_layout(cx) == ClockLayout::Vertical;
        // The clocks take the board's place, so switching modes moves nothing else: its side
        // across, and its column's height beside the panel (its side again when stacked).
        let board_size = self.board_size(window);
        let page_stacked = self.layout.is_stacked();
        let area = size(
            board_size,
            if page_stacked {
                board_size
            } else {
                self.layout.panel_height_px(board_size)
            },
        );
        let face_size = if vertical {
            size(area.width, (area.height - FACE_GAP) / 2.)
        } else {
            size((area.width - FACE_GAP) / 2., area.height)
        };
        let digits = digit_size(face_size);
        let faces = if vertical { v_flex() } else { h_flex() }
            .id("local-clock-faces")
            .w(area.width)
            .h(area.height)
            .flex_none()
            .items_stretch()
            .gap(FACE_GAP)
            .child(self.clock_face((Side::Top, 1), now, digits, palette, window, cx))
            .child(self.clock_face((Side::Bottom, 2), now, digits, palette, window, cx));
        let panel = self.render_clock_panel(board_size, palette, cx);
        let tabs = mode_tabs(Mode::Clock, palette, cx).into_any_element();
        self.layout
            .render_under("local-clock", tabs, faces, panel, window, cx)
            .into_any_element()
    }
}

/// The chess clock's times as typed into its fields (Player 1's minutes, Player 2's, the
/// increment in seconds): a field that does not read as a time keeps the one set before. Minutes
/// are at least one, the increment is not negative, and neither is endless.
fn clock_config(current: Config, [top, bottom, increment]: [&str; 3]) -> Config {
    let read = |text: &str| {
        text.trim()
            .parse::<f64>()
            .ok()
            .filter(|value| (value * 60_000.).is_finite())
    };
    Config {
        minutes: read(top).filter(|m| *m >= 1.).unwrap_or(current.minutes),
        bottom_minutes: read(bottom)
            .filter(|m| *m >= 1.)
            .unwrap_or(current.bottom_minutes),
        increment: read(increment)
            .filter(|s| *s >= 0.)
            .unwrap_or(current.increment),
    }
}

/// A face's stored turn as whole quarter turns, in degrees below 360.
fn quarter_turn(degrees: f64) -> u16 {
    (degrees as u16 / 90 * 90) % 360
}

/// The turn after `degrees`, a quarter clockwise.
fn next_quarter_turn(degrees: u16) -> u16 {
    (degrees + 90) % 360
}

/// The clock's digits, as large as a face of `face` holds "10:00" with its lines above and below.
fn digit_size(face: Size<Pixels>) -> Pixels {
    ((face.width - px(32.)) / 3.2)
        .min((face.height - px(120.)) / 1.2)
        .clamp(px(36.), px(180.))
}

/// What a face says under its time.
fn face_state(clock: &OtbClock, side: Side) -> &'static str {
    if clock.flagged == Some(side) {
        "Time up"
    } else if clock.running == Some(side) {
        "Your turn"
    } else if clock.running.is_some() {
        "Waiting"
    } else {
        "Ready"
    }
}

/// How a face is coloured.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FaceTone {
    /// Red: time is up, or the last ten seconds run.
    Alarm,
    Running,
    Idle,
}

/// How `side`'s face is coloured while it shows `time`.
fn face_tone(clock: &OtbClock, side: Side, time: &str) -> FaceTone {
    let running = clock.running == Some(side);
    if clock.flagged == Some(side) || (running && widgets::low_time(time)) {
        FaceTone::Alarm
    } else if running {
        FaceTone::Running
    } else {
        FaceTone::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Config, FaceTone, OtbClock, Side, clock_config, digit_size, face_state, face_tone,
        next_quarter_turn, quarter_turn,
    };
    use gpui_kit::{px, size};
    use kchess_domain::training::clock::format_clock;

    const SET: Config = Config {
        minutes: 5.,
        bottom_minutes: 5.,
        increment: 3.,
    };

    /// The chess clock: started, each press hands the turn to the other face, a pause stops
    /// it, a reset sets it back; typed times set it while it stands, and a face turns a quarter
    /// at a time.
    #[gpui_kit::test]
    fn the_chess_clock_runs_by_its_presses(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, page) = crate::tests::page(cx);
        app.with_window(|window, cx| {
            page.update(cx, |page, cx| {
                for (input, value) in page.clock_inputs.clone().iter().zip(["3", "2", "1"]) {
                    input.update(cx, |input, cx| input.set_value(value, window, cx));
                }
                page.configure_clock(cx);
                assert_eq!(
                    page.clock.config,
                    Config {
                        minutes: 3.,
                        bottom_minutes: 2.,
                        increment: 1.,
                    }
                );
                page.start_or_pause(cx);
                assert!(page.clock.running.is_some());
                assert!(page.clock_ticker.is_some(), "the faces tick");
                let first = page.clock.running.expect("a face runs");
                page.press(first, cx);
                assert_ne!(page.clock.running, Some(first), "the other face runs");
                assert!(page.clock.has_play());
                page.start_or_pause(cx);
                assert_eq!(page.clock.running, None, "paused");
                assert!(page.clock_ticker.is_none());
                page.reset_clock(cx);
                assert!(!page.clock.has_play());
                assert_eq!(super::LocalPage::rotation(Side::Top, cx), 0);
                super::LocalPage::rotate(Side::Top, cx);
                assert_eq!(super::LocalPage::rotation(Side::Top, cx), 90);
                assert_eq!(super::LocalPage::rotation(Side::Bottom, cx), 0);
                let snapshot = page.clock_snapshot();
                assert_eq!(snapshot.white, "Bottom player");
            })
        });
    }

    #[test]
    fn typed_times_set_the_clock() {
        let config = clock_config(SET, [" 10 ", "3.5", "0"]);
        assert_eq!(
            config,
            Config {
                minutes: 10.,
                bottom_minutes: 3.5,
                increment: 0.,
            }
        );
    }

    #[test]
    fn a_field_that_is_not_a_time_keeps_the_time_set_before() {
        assert_eq!(clock_config(SET, ["", "five", "-1"]), SET);
    }

    #[test]
    fn minutes_under_one_keep_the_time_set_before() {
        let config = clock_config(SET, ["0.5", "0", "2"]);
        assert_eq!((config.minutes, config.bottom_minutes), (5., 5.));
        assert_eq!(config.increment, 2.);
    }

    #[test]
    fn exactly_one_minute_is_a_time() {
        assert_eq!(clock_config(SET, ["1", "1", "0"]).minutes, 1.);
    }

    /// "inf" and "NaN" read as numbers in Rust: an endless time showed "Infinityd NaNh" on the
    /// face and never let its flag fall.
    #[test]
    fn an_endless_or_undefined_time_keeps_the_time_set_before() {
        assert_eq!(clock_config(SET, ["inf", "infinity", "inf"]), SET);
        assert_eq!(clock_config(SET, ["NaN", "-inf", "nan"]), SET);
        // Finite, but endless once counted in milliseconds.
        assert_eq!(clock_config(SET, ["1e306", "1e306", "1e306"]), SET);
    }

    #[test]
    fn a_turn_is_kept_to_whole_quarters_below_a_full_turn() {
        assert_eq!(quarter_turn(0.), 0);
        assert_eq!(quarter_turn(90.), 90);
        assert_eq!(quarter_turn(135.), 90);
        assert_eq!(quarter_turn(270.), 270);
        assert_eq!(quarter_turn(360.), 0);
        assert_eq!(quarter_turn(450.), 90);
        assert_eq!(quarter_turn(-90.), 0);
    }

    #[test]
    fn turning_a_face_goes_a_quarter_clockwise_and_back_to_upright() {
        assert_eq!(next_quarter_turn(0), 90);
        assert_eq!(next_quarter_turn(180), 270);
        assert_eq!(next_quarter_turn(270), 0);
    }

    #[test]
    fn the_digits_grow_with_the_face_between_their_bounds() {
        let digits = |width: f32, height: f32| f32::from(digit_size(size(px(width), px(height))));
        assert_eq!(digits(10., 10.), 36.);
        assert_eq!(digits(4000., 4000.), 180.);
        // A wide, short face: its height decides.
        assert!((digits(1000., 240.) - 100.).abs() < 0.01);
        // A tall, narrow face: its width decides.
        assert!((digits(352., 1000.) - 100.).abs() < 0.01);
    }

    #[test]
    fn a_face_says_whose_turn_it_is() {
        let mut clock = OtbClock::default();
        assert_eq!(face_state(&clock, Side::Top), "Ready");
        assert_eq!(face_state(&clock, Side::Bottom), "Ready");

        // Player 1 presses: Player 2's time runs.
        clock.press(Side::Top, 0.);
        assert_eq!(face_state(&clock, Side::Bottom), "Your turn");
        assert_eq!(face_state(&clock, Side::Top), "Waiting");

        clock.pause(1000.);
        assert_eq!(face_state(&clock, Side::Bottom), "Ready");
    }

    #[test]
    fn the_face_whose_flag_fell_says_time_up() {
        let mut clock = OtbClock::default();
        clock.press(Side::Top, 0.);
        assert!(clock.expire(5. * 60_000.));
        assert_eq!(face_state(&clock, Side::Bottom), "Time up");
        assert_eq!(face_state(&clock, Side::Top), "Ready");
        assert_eq!(face_tone(&clock, Side::Bottom, "0:00.0"), FaceTone::Alarm);
    }

    #[test]
    fn the_running_face_turns_red_only_in_its_last_ten_seconds() {
        let mut clock = OtbClock::default();
        clock.press(Side::Top, 0.);
        let at = |millis: f64| format_clock(millis);
        assert_eq!(
            face_tone(&clock, Side::Bottom, &at(10_000.)),
            FaceTone::Running
        );
        assert_eq!(
            face_tone(&clock, Side::Bottom, &at(9_900.)),
            FaceTone::Alarm
        );
        // A waiting face low on time is not the one running down.
        assert_eq!(face_tone(&clock, Side::Top, &at(9_900.)), FaceTone::Idle);
    }
}
