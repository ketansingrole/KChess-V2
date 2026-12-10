//! The Over the board page's chess clock: its two faces, presses, pauses and their history.

use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

impl LocalPage {
    pub(super) fn clock_snapshot(&self) -> Snapshot {
        Snapshot {
            source: HistoryKind::Clock,
            setup: Setup::standard(),
            moves: Vec::new(),
            white: text::local::BOTTOM_PLAYER.into(),
            black: text::local::TOP_PLAYER.into(),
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
                (text::local::player(index), 14., true, 0.75),
                (time.clone(), 120., true, 1.),
                (
                    text::local::moves_count(text::Count::of(moves as f64)),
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
                    .text_size(font::LARGE)
                    .font_weight(FontWeight::MEDIUM)
                    .opacity(kchess_ui::theme::fade::SUBDUED)
                    .child(text::local::player(index)),
            )
            .child(crate::widgets::timer(time.clone(), digits))
            .child(
                div()
                    .text_size(font::LARGE)
                    .opacity(kchess_ui::theme::fade::SUBDUED)
                    .child(text::local::moves_count(text::Count::of(moves as f64))),
            )
            .child(
                div()
                    .text_size(font::SMALL)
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
            .aria_label(text::local::player_clock_press_after_your_move(
                index, &time,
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
        use kchess_ui::text::local::{
            CLOCK_LAYOUT, INCREMENT, INCREMENT_IN_SECONDS, LAYOUT, MINUTES_UNIT, PAUSE, PLAYER_1,
            PLAYER_1_MINUTES, PLAYER_2, PLAYER_2_MINUTES, RESET, ROTATE, SECONDS_UNIT,
            SPACE_SWITCHES_TURNS_P_PAUSES, START,
        };
        let number = |input, name, unit| number_field(input, name, unit, palette);
        let row = |title: text::Message, control: AnyElement| {
            widgets::setting_row(widgets::setting_info(title, None, palette), control)
        };
        let [top_minutes, bottom_minutes, increment] = &self.clock_inputs;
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
                        .accessibility_label(text::local::rotate_player_clock_currently_degrees(
                            index, degrees,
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
                        PLAYER_1,
                        number(top_minutes, PLAYER_1_MINUTES, MINUTES_UNIT).into_any_element(),
                    ),
                    row(
                        PLAYER_2,
                        number(bottom_minutes, PLAYER_2_MINUTES, MINUTES_UNIT).into_any_element(),
                    ),
                    row(
                        INCREMENT,
                        number(increment, INCREMENT_IN_SECONDS, SECONDS_UNIT).into_any_element(),
                    ),
                    row(
                        LAYOUT,
                        div()
                            .w(px(160.))
                            .child(
                                Select::new(&self.clock_layout)
                                    .small()
                                    .accessibility_label(CLOCK_LAYOUT),
                            )
                            .into_any_element(),
                    ),
                    row(ROTATE, rotate.into_any_element()),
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
                            .label(RESET)
                            .on_click(cx.listener(|this, _, _, cx| this.reset_clock(cx))),
                    )
                    .child(
                        Button::new("clock-start")
                            .primary()
                            .flex_1()
                            .icon(if running { icon("pause") } else { icon("play") })
                            .label(if running { PAUSE } else { START })
                            .tooltip(SPACE_SWITCHES_TURNS_P_PAUSES)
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
        text::local::TIME_UP.as_str()
    } else if clock.running == Some(side) {
        text::local::YOUR_TURN.as_str()
    } else if clock.running.is_some() {
        text::local::WAITING.as_str()
    } else {
        text::local::READY.as_str()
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

fn number_field(
    input: &Entity<InputState>,
    name: text::Message,
    unit: text::Message,
    palette: &Palette,
) -> Div {
    h_flex()
        .gap(space::S_NUDGE)
        .text_size(font::BODY)
        .text_color(palette.text_muted)
        .child(
            div()
                .w(px(64.))
                .child(Input::new(input).small().aria_label(name)),
        )
        .child(unit)
}

#[cfg(test)]
mod tests {
    use super::{Config, clock_config};

    const SET: Config = Config {
        minutes: 5.,
        bottom_minutes: 5.,
        increment: 3.,
    };

    /// "inf" and "NaN" read as numbers in Rust: an endless time showed "Infinityd NaNh" on the
    /// face and never let its flag fall.
    #[test]
    fn an_endless_or_undefined_time_keeps_the_time_set_before() {
        assert_eq!(clock_config(SET, ["inf", "infinity", "inf"]), SET);
        assert_eq!(clock_config(SET, ["NaN", "-inf", "nan"]), SET);
        // Finite, but endless once counted in milliseconds.
        assert_eq!(clock_config(SET, ["1e306", "1e306", "1e306"]), SET);
    }
}
