//! The Over the board page: two people at one
//! board, any variant, with or without a clock; or a chess clock for a real board. Both keep their
//! place in Game history, and the board game resumes in either app.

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

// The app's services, the design system and the board, under the names this page's modules use.
// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

use kchess_ui::{dates, theme};
use kchess_ui_app::{log, played, prefs, quit, settings, timer};
use kchess_ui_board::{board, export, game, notation, sound, voice, widgets};

use kchess_domain::training::clock::format_clock;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView;
use kchess_ui_nav::page::{PageKey, page_key};
use std::time::Instant;

mod clock;
mod draw;
mod new_game;
use draw::*;
use new_game::*;

/// What the chess clock's keys do.
#[derive(Clone, Copy)]
pub enum ClockKey {
    Press,
    Pause,
}

/// The chess clock's keys, which the shortcuts list shows.
pub const CLOCK_KEYS: &[PageKey<ClockKey>] = &[
    PageKey {
        action: ClockKey::Press,
        keys: &["space"],
        shown: "Space",
        does: "Press the clock",
    },
    PageKey {
        action: ClockKey::Pause,
        keys: &["p"],
        shown: "P",
        does: "Pause",
    },
];

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::input::{Input, InputEvent, InputState, Undo};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{
    Disableable as _, IndexPath, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{HistoryKind, SessionDocument, SessionKind, Sessions};
use kchess_domain::games::Outcome;
use kchess_domain::games::archive::Snapshot;
use kchess_domain::games::otb_clock::{Config, OtbClock, Side};
use shakmaty::Color;

use crate::board::{BoardEvent, ChessBoard};
use crate::export::Exporter;
use crate::game::history::HistoryPlace;
use crate::game::played::PlayedGame;
use crate::game::session::{Resumes, SessionSaver};
use crate::game::surface::{self, Faces, MoveBox, Steps};
use crate::game::{chess960, view};
use crate::played::PlayedHandle;
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::theme::{Palette, radii};
use crate::widgets::{KeyboardFocus as _, Side as PieceSide, Tone};
use kchess_domain::games::Clock;
use kchess_domain::games::local::{self, LocalClock, LocalGame};
use kchess_ui::icon;
use kchess_ui_nav::part::Part;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PANEL_ZEN, PlayLayout, panel_style};

use crate::prefs::ViewPreference;
use kchess_contracts::types::{ClockLayout, LocalMode as Mode};

use kchess_domain::variant::{Setup, Variant};

/// What the panel's buttons do, for Quick Pick to offer the same.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    TakeBack,
    Pause,
    Resume,
    Draw,
    Resign,
    NewGame,
    Flip,
    CopyPgn,
    Analyse,
}

/// The clock's layout, as the page was left.
fn clock_layout(cx: &App) -> ClockLayout {
    crate::prefs::get(cx)
        .clock_layout
        .unwrap_or(ClockLayout::Horizontal)
}

pub struct LocalPage {
    /// Either player's spoken moves.
    voice: crate::voice::moves::VoiceMoves,
    /// Turned clock faces as pictures, by side, with what they show. A face replaced or no
    /// longer turned releases its texture (`App::drop_image`).
    turned: std::collections::HashMap<usize, (String, std::sync::Arc<RenderImage>)>,
    game: LocalGame,
    /// The game's end, sounded as it happens.
    end_sound: sound::EndSound,
    board: Entity<ChessBoard>,
    exporter: Entity<Exporter>,
    moves: MoveBox,
    started: Instant,
    /// The move shown while looking back; `None` at the latest.
    shown: Option<usize>,
    fixed_orientation: Color,
    /// The board game's session: read to resume it, saved as it changes.
    saver: SessionSaver<LocalPage>,
    history: Option<HistoryPlace>,
    clock: OtbClock,
    clock_history: Option<HistoryPlace>,
    clock_inputs: [Entity<InputState>; 3],
    clock_layout: Entity<SelectState<Vec<SharedString>>>,
    ticker: Option<Task<()>>,
    /// Each player's low-time warning.
    low_time: crate::game::low_time::LowTime,
    clock_ticker: Option<Task<()>>,
    /// What the chess clock's faces showed at the last tick.
    clock_faces: Faces<[String; 2]>,
    layout: PlayLayout,
    /// The side panel beside the board, a cached view of its own (`render_panel`).
    panel: Entity<Part<LocalPage>>,
    /// White's and Black's clock faces (`render_clock_face`): a tick redraws only these.
    faces: [Entity<Part<LocalPage>>; 2],
    /// Whether each clock is running, as the page last drew it.
    faces_active: [bool; 2],
    /// What the game's clock faces showed at the last tick.
    game_faces: Faces<[String; 2]>,
    focus: FocusHandle,
    /// The mouse wheel over the board, which steps through the moves.
    wheel: view::Wheel,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for LocalPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Steps for LocalPage {
    /// The chess clock has no moves to step through.
    fn steps(&self, cx: &App) -> Option<(usize, usize)> {
        (self.mode(cx) == Mode::Board).then(|| (self.shown_ply(), self.moves().len()))
    }

    fn step_to(&mut self, ply: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.show_ply(ply, cx);
    }

    fn wheel(&mut self) -> &mut view::Wheel {
        &mut self.wheel
    }
}

impl Resumes for LocalPage {
    fn saver(&mut self) -> &mut SessionSaver<Self> {
        &mut self.saver
    }

    fn snapshot(&mut self, _: &mut Context<Self>) -> SessionDocument {
        SessionDocument::Local(self.game.session(self.now()))
    }

    /// The board game and its history places resume from their sessions alone: reading the
    /// whole library replays every played game.
    fn resume(&mut self, saved: Option<Sessions>, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut saved) = saved {
            if let Some(game) = saved.local.take() {
                match LocalGame::resume(Some(game.into()), self.now()) {
                    Ok(game) => {
                        self.end_sound = sound::EndSound::opened(game.over());
                        self.game = game;
                    }
                    Err(cause) => crate::log::write(
                        Level::Warn,
                        "local",
                        &format!("The saved game could not be read: {cause}"),
                    ),
                }
            }
            let (source, has_play) = (self.game.archive_snapshot(), self.has_play());
            self.history = Some(HistoryPlace::new(
                HistoryKind::Board,
                saved.take_identity(HistoryKind::Board),
                true,
                source,
                has_play,
                cx,
            ));
            let clock_source = self.clock_snapshot();
            self.clock_history = Some(HistoryPlace::new(
                HistoryKind::Clock,
                saved.take_identity(HistoryKind::Clock),
                false,
                clock_source,
                false,
                cx,
            ));
        }
        self.after_change(cx);
    }
}

impl LocalPage {
    /// The pages are made afresh after a sign-out: the faces shown last release their textures
    /// with this one, deferred as the window being drawn is out of the app's list.
    fn release_faces_with_page(cx: &mut Context<Self>) {
        cx.on_release(|this: &mut LocalPage, cx| {
            let faces: Vec<_> = this.turned.drain().map(|(_, (_, image))| image).collect();
            cx.defer(move |cx| {
                for image in faces {
                    cx.drop_image(image, None);
                }
            });
        })
        .detach();
    }

    /// The clock's settings, as `clock` has them: each player's minutes and the increment, and
    /// the faces' layout as last chosen.
    fn clock_settings(
        clock: &OtbClock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (
        [Entity<InputState>; 3],
        Entity<SelectState<Vec<SharedString>>>,
    ) {
        let number_input = |value: f64, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = InputState::new(window, cx);
                input.set_value(value.to_string(), window, cx);
                input
            })
        };
        let clock_inputs = [
            number_input(clock.config.minutes, window, cx),
            number_input(clock.config.bottom_minutes, window, cx),
            number_input(clock.config.increment, window, cx),
        ];
        let layout_choice: ClockLayout = clock_layout(cx);
        let clock_layout = cx.new(|cx| {
            SelectState::new(
                vec!["Side by side".into(), "Stacked".into()],
                Some(IndexPath::new(usize::from(
                    layout_choice == ClockLayout::Vertical,
                ))),
                window,
                cx,
            )
        });
        (clock_inputs, clock_layout)
    }

    /// The clocks' layout, kept for the next time, and their settings, which set up the clock.
    fn subscribe_clock(
        clock_layout: &Entity<SelectState<Vec<SharedString>>>,
        clock_inputs: &[Entity<InputState>; 3],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let mut subscriptions = vec![cx.subscribe_in(
            clock_layout,
            window,
            |_, state, _: &SelectEvent<Vec<SharedString>>, _, cx| {
                let row = state
                    .read(cx)
                    .selected_index(cx)
                    .map_or(0, |index| index.row);
                let layout = if row == 1 {
                    ClockLayout::Vertical
                } else {
                    ClockLayout::Horizontal
                };
                crate::prefs::set(cx, ViewPreference::ClockLayout(Some(layout)));
                cx.notify();
            },
        )];
        for input in clock_inputs {
            subscriptions.push(cx.subscribe(input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.configure_clock(cx);
                }
            }));
        }
        subscriptions
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> LocalPage {
        let started = Instant::now();
        Self::release_faces_with_page(cx);
        let game = match LocalGame::resume(None, 0.) {
            Ok(game) => game,
            Err(cause) => panic!("a new local game always starts: {cause}"),
        };
        let board = cx
            .new(|_| ChessBoard::new(view::board_state(game.setup(), &[], 0, Color::White, None)));
        let (moves, typed) = MoveBox::new(Self::typed_move, window, cx);
        let clock = OtbClock::default();
        let (clock_inputs, clock_layout) = Self::clock_settings(&clock, window, cx);
        let settings = cx.global::<SettingsHandle>().0.clone();
        let voice = crate::voice::handle(cx);
        let mut subscriptions = vec![
            cx.subscribe_in(&board, window, |this, _, event: &BoardEvent, _, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.play(uci, cx)
                }
            }),
            cx.subscribe_in(
                &voice,
                window,
                |this, _, event: &crate::voice::VoiceEvent, window, cx| {
                    this.voice_heard(event, window, cx)
                },
            ),
            cx.observe(&voice, |_, _, cx| cx.notify()),
            // A save that failed is said on the page until one succeeds.
            cx.observe(&cx.global::<PlayedHandle>().0.clone(), |_, _, cx| {
                cx.notify()
            }),
            typed,
            cx.subscribe_in(&settings, window, |this, _, _: &SettingsChanged, _, cx| {
                this.after_change(cx)
            }),
        ];
        subscriptions.extend(Self::subscribe_clock(
            &clock_layout,
            &clock_inputs,
            window,
            cx,
        ));
        let saver = SessionSaver::start(
            SessionKind::Local,
            &[HistoryKind::Board.session(), HistoryKind::Clock.session()],
            window,
            cx,
        );
        // The chess clock's session ends with the app: it is saved to history as it stands.
        let page = cx.entity().downgrade();
        crate::quit::on_quit(cx, move |cx| {
            let page = page.upgrade()?;
            Some(page.update(cx, |page, cx| page.end_clock(cx)))
        });
        LocalPage {
            game,
            end_sound: sound::EndSound::default(),
            board,
            moves,
            started,
            shown: None,
            fixed_orientation: Color::White,
            saver,
            history: None,
            clock,
            clock_history: None,
            clock_inputs,
            turned: std::collections::HashMap::new(),
            voice: crate::voice::moves::VoiceMoves::new(crate::voice::VoiceSource::Local, cx),
            clock_layout,
            ticker: None,
            low_time: Default::default(),
            clock_ticker: None,
            clock_faces: Faces::default(),
            layout: PlayLayout::default(),
            panel: Part::panel(|this, window, cx| this.render_panel(window, cx), cx),
            faces: [
                Part::new(|this, _, cx| this.render_clock_face(Color::White, cx), cx),
                Part::new(|this, _, cx| this.render_clock_face(Color::Black, cx), cx),
            ],
            faces_active: [false; 2],
            game_faces: Faces::default(),
            exporter: cx.new(|_| Exporter::default()),
            focus: cx.focus_handle(),
            wheel: Default::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The turned faces' pictures as drawn now, by player.
    #[cfg(any(test, feature = "test-support"))]
    pub fn turned_faces(&self) -> Vec<std::sync::Arc<RenderImage>> {
        let mut faces: Vec<_> = self.turned.iter().collect();
        faces.sort_by_key(|(index, _)| **index);
        faces
            .into_iter()
            .map(|(_, (_, image))| image.clone())
            .collect()
    }

    /// The saved game has been read.
    #[cfg(any(test, feature = "test-support"))]
    pub fn resumed(&self) -> bool {
        self.saver.loaded()
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.
    }

    fn moves(&self) -> Vec<String> {
        self.game.moves().to_vec()
    }

    fn setup(&self) -> &Setup {
        self.game.setup()
    }

    fn shown_ply(&self) -> usize {
        shown_ply(self.shown, self.moves().len())
    }

    fn at_live(&self) -> bool {
        self.shown_ply() == self.moves().len()
    }

    fn has_play(&self) -> bool {
        !self.moves().is_empty() || self.game.result().is_some()
    }

    fn mode(&self, cx: &App) -> Mode {
        crate::prefs::get(cx).local_mode.unwrap_or(Mode::Board)
    }

    fn auto_flip(&self, cx: &App) -> bool {
        crate::prefs::get(cx).local_autoflip.unwrap_or(false)
    }

    /// Who is to move at the latest position.
    fn turn(&self) -> Color {
        view::turn(view::position_at(self.setup(), &self.moves(), self.moves().len()).as_ref())
    }

    /// The board faces whoever is to move while automatic turning is on.
    pub(crate) fn orientation(&self, cx: &App) -> Color {
        if self.auto_flip(cx) && !self.game.over() {
            self.turn()
        } else {
            self.fixed_orientation
        }
    }

    fn flagged(&mut self, flagged: bool, cx: &mut Context<Self>) {
        if flagged {
            crate::sound::play(crate::sound::Sound::LowTime, cx);
        }
    }

    /// Moves are taken at the latest position of a game on, and not before the saved game is
    /// restored, which would replace the move (and nothing is saved before then).
    fn interactive(&self) -> bool {
        self.saver.loaded() && !self.game.over() && self.at_live()
    }

    pub fn play(&mut self, uci: &str, cx: &mut Context<Self>) {
        if !self.interactive() {
            return self.after_change(cx);
        }
        let now = self.now();
        let (san, flagged) = self.game.play(uci, now);
        if let Some(san) = san {
            self.shown = None;
            crate::sound::move_sound_in(&san, self.setup().variant, cx);
        }
        self.flagged(flagged, cx);
        self.changed(cx);
    }

    /// Spoken moves are taken while the game is on, at its last move.
    fn voice_taking(&self) -> bool {
        self.interactive()
    }

    /// The live position as the rules read a spoken move in it.
    fn voice_setup(&self) -> Setup {
        let moves = self.moves();
        view::position_at(self.setup(), &moves, moves.len()).map_or_else(
            || Setup::standard_at(""),
            |position| Setup {
                variant: self.setup().variant,
                fen: kchess_domain::rules::make_fen(&position),
            },
        )
    }

    fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let context = format!("{}:{}", self.moves().len(), self.shown_ply());
        let taking = self.voice_taking();
        let line = view::sans(self.setup(), &self.moves());
        self.voice.sync(
            &context,
            Some(line),
            kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Move).to_vec(),
            taking,
            cx,
        );
    }

    fn voice_heard(
        &mut self,
        event: &crate::voice::VoiceEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let setup = self.voice_setup();
        let Some(heard) = self.voice.heard(event, &setup.fen, self.voice_taking(), cx) else {
            return;
        };
        let turn = crate::voice::moves::Turn {
            taking: self.voice_taking(),
            idle: None,
            immediate: false,
        };
        if let crate::voice::moves::Action::Play(uci) =
            self.voice.hear(&heard, &setup, turn, |_| None, cx)
        {
            self.play(&uci, cx);
        }
        cx.notify();
    }

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.interactive() {
            return;
        }
        let position = view::position_at(self.setup(), &self.moves(), self.moves().len());
        if let Some(uci) = self.moves.take(position.as_ref(), window, cx) {
            self.play(&uci, cx);
        }
    }

    /// The game changed: show it, keep the clock running, save it shortly, keep its history place.
    fn changed(&mut self, cx: &mut Context<Self>) {
        // Both players are at this board: a decisive end sounds as a win.
        self.end_sound.changed(self.game.outcome(), None, cx);
        self.after_change(cx);
        SessionSaver::changed(self, cx);
        let (source, has_play) = (self.game.archive_snapshot(), self.has_play());
        if let Some(history) = &mut self.history {
            history.save(false, source, has_play, cx);
        }
    }

    /// The app quits: the chess clock stops and its session is saved to history as it ended.
    fn end_clock(&mut self, cx: &mut Context<Self>) -> crate::quit::BoxedSave {
        let now = self.now();
        self.clock.pause(now);
        let (source, has_play) = (self.clock_snapshot(), self.clock.has_play());
        if let Some(history) = &mut self.clock_history {
            history.save(true, source, has_play, cx);
        }
        cx.global::<PlayedHandle>().0.read(cx).flushed()
    }

    /// The game's clocks tick: a flag falls, a clock runs low, and a face redraws only when it
    /// shows something else.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let now = self.now();
        let flagged = self.game.expire(now);
        let fell = flagged;
        self.flagged(flagged, cx);
        if fell {
            self.ticker = None;
            self.changed(cx);
            return false;
        }
        if !self.game.over() {
            for color in [Color::White, Color::Black] {
                let initial = self
                    .game
                    .clock()
                    .map_or(0., |clock| clock.side(color).minutes)
                    * 60.;
                let remaining = self.game.remaining(color, now);
                self.low_time.warn(color, remaining, initial, cx);
            }
        }
        let shown =
            [Color::White, Color::Black].map(|color| clock_face(self.game.remaining(color, now)));
        let changed = self.game_faces.each_changed(shown);
        for (face, changed) in self.faces.iter().zip(changed) {
            if changed {
                face.update(cx, |_, cx| cx.notify());
            }
        }
        true
    }

    fn after_change(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        let over = self.game.over();
        let moves = self.moves();
        let shown = self.shown_ply();
        let turn = self.turn();
        let mut state = view::board_state(
            self.setup(),
            &moves,
            shown,
            self.orientation(cx),
            self.interactive().then_some(turn),
        );
        surface::board_options(&mut state, !over, None, cx);
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        let running = self.game.timed() && !over;
        if running && self.ticker.is_none() {
            self.ticker = Some(crate::timer::every(crate::timer::TICK, cx, Self::tick));
        } else if !running {
            self.ticker = None;
        }
        cx.notify();
    }

    fn show_ply(&mut self, ply: usize, cx: &mut Context<Self>) {
        self.shown = looking_back(ply, self.moves().len());
        self.after_change(cx);
    }

    /// Flipping by hand turns the board, and stops the automatic turning.
    fn flip(&mut self, cx: &mut Context<Self>) {
        let shown = self.orientation(cx);
        crate::prefs::set(cx, ViewPreference::LocalAutoflip(Some(false)));
        self.fixed_orientation = !shown;
        self.after_change(cx);
    }

    fn set_auto_flip(&mut self, on: bool, cx: &mut Context<Self>) {
        // Turning it off leaves the board facing the way it is now.
        if !on && self.auto_flip(cx) && !self.game.over() {
            self.fixed_orientation = self.turn();
        }
        crate::prefs::set(cx, ViewPreference::LocalAutoflip(Some(on)));
        self.after_change(cx);
    }

    /// A new game starts: the one before keeps its place in history and this one gets its own.
    /// After a saved game that could not be read, this one is the players' to keep.
    fn start(&mut self, setup: Setup, clock: Option<LocalClock>, cx: &mut Context<Self>) {
        self.saver.open();
        let (source, has_play) = (self.game.archive_snapshot(), self.has_play());
        match &mut self.history {
            Some(history) => history.reset(source, has_play, cx),
            None => {
                self.history = Some(HistoryPlace::new(
                    HistoryKind::Board,
                    None,
                    true,
                    source,
                    has_play,
                    cx,
                ))
            }
        }
        let started = self.game.start(setup, clock, self.now());
        if let Err(cause) = started {
            crate::log::write(Level::Warn, "local", &cause);
        }
        self.shown = None;
        self.fixed_orientation = Color::White;
        self.changed(cx);
    }

    fn takeback(&mut self, cx: &mut Context<Self>) {
        self.game.takeback(self.now());
        self.shown = None;
        self.changed(cx);
    }

    fn resign(&mut self, color: Color, cx: &mut Context<Self>) {
        self.game.resign(color);
        self.changed(cx);
    }

    fn agree_draw(&mut self, cx: &mut Context<Self>) {
        self.game.agree_draw();
        self.changed(cx);
    }

    fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        let flagged = self.game.toggle_pause(self.now());
        self.flagged(flagged, cx);
        self.changed(cx);
    }

    fn ask_resign(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let color = self.turn();
        let name = if color == Color::White {
            "White"
        } else {
            "Black"
        };
        let page = cx.entity().downgrade();
        crate::widgets::open_alert_dialog(window, cx, move |dialog: AlertDialog, _, _| {
            let page = page.clone();
            dialog
                .title(format!("Resign for {name}?"))
                .description("The other side wins. The game stays on the board.")
                .ok_text("Resign")
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .cancel_text("Cancel")
                .show_cancel(true)
                .on_ok(move |_, _, cx| {
                    page.update(cx, |page, cx| page.resign(color, cx)).ok();
                    true
                })
        });
    }

    fn open_new_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        let current = self.setup().clone();
        let form = cx.new(|cx| {
            NewGame::new(
                &current,
                move |setup, clock, window, cx| {
                    page.update(cx, |page, cx| page.replace_game(setup, clock, window, cx))
                        .ok();
                },
                window,
                cx,
            )
        });
        crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title("New game over the board")
                .w(px(512.))
                .child(form.clone())
        });
    }

    /// A game over the board from a position (the board editor's, the analysis board's), untimed.
    pub(crate) fn start_from(&mut self, setup: Setup, window: &mut Window, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::LocalMode(Some(Mode::Board)));
        self.replace_game(setup, None, window, cx);
    }

    /// Start a game, asking first when one on the board is still being played: once the saved
    /// game is read, so that it is the one asked about.
    pub fn replace_game(
        &mut self,
        setup: Setup,
        clock: Option<LocalClock>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        SessionSaver::when_read(
            self,
            move |this, window, cx| this.confirm_new_game(setup, clock, window, cx),
            window,
            cx,
        );
    }

    fn confirm_new_game(
        &mut self,
        setup: Setup,
        clock: Option<LocalClock>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.moves().is_empty() || self.game.over() {
            return self.start(setup, clock, cx);
        }
        let page = cx.entity().downgrade();
        let chosen = std::rc::Rc::new((setup, clock));
        crate::widgets::open_alert_dialog(window, cx, move |dialog: AlertDialog, _, _| {
            let (page, chosen) = (page.clone(), chosen.clone());
            dialog
                .title("Start a new game?")
                .description("The game on the board is still in progress and will be lost")
                .ok_text("New game")
                .cancel_text("Cancel")
                .show_cancel(true)
                .on_ok(move |_, _, cx| {
                    let (setup, clock) = (chosen.0.clone(), chosen.1);
                    page.update(cx, |page, cx| page.start(setup, clock, cx))
                        .ok();
                    true
                })
        });
    }

    /// The game as its Export saves it and the analysis board opens it, between "White" and
    /// "Black".
    fn played_game(&self, cx: &App) -> PlayedGame {
        PlayedGame {
            result: self.game.outcome(),
            ..PlayedGame::new(
                self.setup().clone(),
                self.moves(),
                self.orientation(cx),
                "White",
                "Black",
            )
        }
    }

    /// Analyse the game on the analysis board at the position shown (standard and Chess960).
    fn analyse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let game = PlayedGame {
            ply: Some(self.shown_ply()),
            ..self.played_game(cx)
        };
        kchess_ui_board::analysis::open(
            kchess_ui_board::analysis::Open::Played {
                game,
                review: false,
            },
            window,
            cx,
        );
    }

    fn copy_pgn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let date = crate::dates::today("%Y.%m.%d");
        let headers = [
            ("Event", local::EVENT),
            ("Date", date.as_str()),
            ("White", "White"),
            ("Black", "Black"),
            ("Result", Outcome::tag(self.game.outcome())),
        ];
        match crate::game::setup_pgn(self.setup(), &self.moves(), &headers) {
            Some(pgn) => {
                cx.write_to_clipboard(ClipboardItem::new_string(pgn));
                window.push_notification("PGN copied", cx);
            }
            _ => window.push_notification("Could not copy the PGN", cx),
        }
    }
}

impl LocalPage {
    /// Run an action as its button does, if it is still allowed.
    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::TakeBack => self.takeback(cx),
            Action::Pause | Action::Resume => self.toggle_pause(cx),
            Action::Draw => self.agree_draw(cx),
            Action::Resign => self.ask_resign(window, cx),
            Action::NewGame => self.open_new_game(window, cx),
            Action::Flip => self.flip(cx),
            Action::CopyPgn => self.copy_pgn(window, cx),
            Action::Analyse => self.analyse(window, cx),
        }
    }

    /// A clock ran out: taking back cannot refill it, so the game stays lost on time.
    fn timed_out(&self) -> bool {
        timed_out(&self.game)
    }
}

/// A clock of `game` ran out.
fn timed_out(game: &LocalGame) -> bool {
    game.state()
        .times
        .is_some_and(|times| times.white == 0. || times.black == 0.)
}

/// The move shown of `count`: the one looked back at (`shown`), else the latest.
fn shown_ply(shown: Option<usize>, count: usize) -> usize {
    shown.unwrap_or(count).min(count)
}

/// What to keep as the move looked back at after stepping to `ply` of `count`: `None` at the
/// latest, and past it.
fn looking_back(ply: usize, count: usize) -> Option<usize> {
    let clamped = ply.min(count);
    (clamped != count).then_some(clamped)
}

/// The board game's actions as its panel's buttons allow them.
fn board_actions(game: &LocalGame) -> Vec<Action> {
    let over = game.over();
    let played = !game.moves().is_empty();
    let mut actions = Vec::new();
    if played && !timed_out(game) {
        actions.push(Action::TakeBack);
    }
    if played && !over && game.timed() {
        actions.push(if game.paused() {
            Action::Resume
        } else {
            Action::Pause
        });
    }
    if played && !over {
        actions.extend([Action::Draw, Action::Resign]);
    }
    actions.extend([Action::NewGame, Action::Flip]);
    if played {
        actions.push(Action::CopyPgn);
        actions.push(Action::Analyse);
    }
    actions
}

/// White's or Black's place in `LocalPage::faces`.
fn face(color: Color) -> usize {
    usize::from(color == Color::Black)
}

/// A clock face's text, as the page shows it.
fn clock_face(millis: f64) -> String {
    format_clock(millis)
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::{ActionInfo, ActionRole};
        match self {
            Action::TakeBack => ActionInfo::new("local:takeback", "Take back", "undo-2", "undo"),
            Action::Pause => ActionInfo::new("local:pause", "Pause", "pause", "clock stop"),
            Action::Resume => ActionInfo::new("local:resume", "Resume", "play", "clock continue"),
            Action::Draw => ActionInfo::new("local:draw", "Draw", "handshake", "agree"),
            Action::Resign => ActionInfo::new("local:resign", "Resign", "flag", "give up"),
            Action::NewGame => ActionInfo::new("local:new-game", "New game", "plus", "restart")
                .role(ActionRole::New),
            Action::Flip => ActionInfo::flip("local:flip"),
            Action::CopyPgn => {
                ActionInfo::new("local:copy-pgn", "Copy PGN", "copy", "game moves clipboard")
                    .role(ActionRole::Copy)
            }
            Action::Analyse => {
                ActionInfo::new("local:analyse", "Analyse", "microscope", "analysis review")
            }
        }
    }
}

impl PageView for LocalPage {
    const INFO: kchess_ui_nav::page::PageInfo = kchess_ui_nav::page::PageInfo {
        page: kchess_ui_nav::page::Page::Local,
        label: "Over the board",
        short: "Over the board",
        icon: "swords",
        group: Some(kchess_ui_nav::page::NavGroup::Play),
        keywords: "otb friend two players pass and play clock",
    };

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        LocalPage::new(window, cx)
    }

    fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        // A position that cannot be played only opens the page.
        if let Link::PlayFriendFrom(setup) = link
            && crate::game::playable(&setup)
        {
            self.start_from(setup, window, cx);
        }
    }

    fn zen(&self, _: &App) -> bool {
        true
    }

    /// The chess clock alone keeps its keys for the clock.
    fn zen_key(&self, cx: &App) -> bool {
        self.mode(cx) != Mode::Clock
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        if self.mode(cx) == Mode::Clock {
            return Vec::new();
        }
        board_actions(&self.game)
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }
}

/// A game over the board from a setup's position. A position that cannot be played only opens
/// the page.
pub fn play_from(setup: Setup, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::link::follow(Link::PlayFriendFrom(setup), window, cx);
}

#[cfg(test)]
mod tests {
    use super::{Action, board_actions, looking_back, shown_ply, timed_out};
    use kchess_domain::games::Clock;
    use kchess_domain::games::local::{LocalClock, LocalGame};
    use kchess_domain::variant::Setup;
    use kchess_ui_nav::page::PageView as _;
    use shakmaty::Color;

    fn new_game() -> LocalGame {
        match LocalGame::resume(None, 0.) {
            Ok(game) => game,
            Err(cause) => panic!("a new game: {cause}"),
        }
    }

    /// A game on a one-minute clock, `moves` played at the start.
    fn timed(moves: &[&str]) -> LocalGame {
        let mut game = new_game();
        let clock = LocalClock::even(Clock {
            minutes: 1.,
            increment: 0.,
        });
        assert_eq!(game.start(Setup::standard(), Some(clock), 0.), Ok(()));
        for uci in moves {
            assert!(game.play(uci, 0.).0.is_some(), "{uci} is legal");
        }
        game
    }

    /// The page over the scripted core, with no saved game, once it has read that there is none.
    pub(crate) fn page(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (
        kchess_ui_board::testing::Started,
        kchess_ui_app::scripted::Script,
        gpui_kit::Entity<super::LocalPage>,
    ) {
        use gpui_kit::AppContext as _;
        use kchess_contracts::calls;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::Session>(None);
        let page = app.with_window(|window, cx| {
            kchess_ui_app::played::init(&kchess_contracts::types::Library::default(), cx);
            cx.new(|cx| super::LocalPage::new(window, cx))
        });
        app.wait_for("the saved game to be read", |_, cx| page.read(cx).resumed());
        (app, script, page)
    }

    /// A game over the board: moves are taken at the latest position alone, looking back stops
    /// them, a takeback undoes the last, and a draw ends the game, after which no move is taken.
    #[gpui_kit::test]
    fn moves_are_played_looked_back_at_and_taken_back(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, page) = page(cx);
        app.with_window(|window, cx| {
            page.update(cx, |page, cx| {
                assert!(page.interactive());
                assert_eq!(page.actions(cx), [Action::NewGame, Action::Flip]);
                page.play("e2e4", cx);
                page.play("e7e5", cx);
                page.play("e1e3", cx);
                assert_eq!(page.moves(), ["e2e4", "e7e5"], "an illegal move is refused");
                assert_eq!(page.turn(), Color::White);
                page.show_ply(1, cx);
                assert_eq!(page.shown_ply(), 1);
                assert!(!page.interactive(), "looking back");
                page.play("g1f3", cx);
                assert_eq!(page.moves().len(), 2, "no move while looking back");
                page.show_ply(9, cx);
                assert!(page.at_live());
                page.act(Action::TakeBack, window, cx);
                assert_eq!(page.moves(), ["e2e4"]);
                assert_eq!(page.turn(), Color::Black);
                page.act(Action::Draw, window, cx);
                assert!(page.game.over());
                assert!(!page.interactive());
                page.play("e7e5", cx);
                assert_eq!(page.moves(), ["e2e4"], "the game is over");
                assert!(!page.actions(cx).contains(&Action::Draw));
                assert_eq!(
                    page.played_game(cx).moves,
                    ["e2e4"],
                    "the game as Analyse opens it"
                );
            })
        });
    }

    /// Flipping turns the board by hand and stops automatic turning; turned on, the board faces
    /// whoever is to move, and turned off it stays the way it faces.
    #[gpui_kit::test]
    fn the_board_turns_by_hand_or_with_the_side_to_move(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, page) = page(cx);
        app.with_window(|window, cx| {
            page.update(cx, |page, cx| {
                assert_eq!(page.orientation(cx), Color::White);
                page.act(Action::Flip, window, cx);
                assert_eq!(page.orientation(cx), Color::Black);
                page.set_auto_flip(true, cx);
                assert_eq!(page.orientation(cx), Color::White, "White to move");
                page.play("e2e4", cx);
                assert_eq!(page.orientation(cx), Color::Black, "Black to move");
                page.set_auto_flip(false, cx);
                assert_eq!(page.orientation(cx), Color::Black, "as it faced");
                page.play("e7e5", cx);
                assert_eq!(page.orientation(cx), Color::Black, "no longer turning");
                page.act(Action::Flip, window, cx);
                assert_eq!(page.orientation(cx), Color::White);
                assert!(!page.auto_flip(cx));
            })
        });
    }

    /// A timed game starts with its clock, can be paused and resumed once a move is played, and
    /// a new game from a position starts untimed at once when no game is on.
    #[gpui_kit::test]
    fn a_timed_game_pauses_and_a_new_one_replaces_it(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, _script, page) = page(cx);
        let clock = LocalClock::even(Clock {
            minutes: 1.,
            increment: 0.,
        });
        app.with_window(|window, cx| {
            page.update(cx, |page, cx| {
                page.start(Setup::standard(), Some(clock), cx);
                assert!(page.game.timed());
                page.play("e2e4", cx);
                assert!(page.ticker.is_some(), "the clocks tick");
                page.act(Action::Pause, window, cx);
                assert!(page.game.paused());
                assert!(page.actions(cx).contains(&Action::Resume));
                page.act(Action::Resume, window, cx);
                assert!(!page.game.paused());
                page.resign(Color::White, cx);
                assert!(page.game.over());
                assert!(page.ticker.is_none(), "a game over stops the clocks");
                let after_e4 = Setup::standard_at(
                    "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                );
                page.start_from(after_e4, window, cx);
            })
        });
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            let page = page.read(cx);
            assert!(!page.game.timed(), "untimed");
            assert!(page.moves().is_empty());
            assert_eq!(page.turn(), Color::Black);
        });
    }

    #[test]
    fn a_fresh_board_offers_only_a_new_game_and_flipping() {
        assert_eq!(board_actions(&new_game()), [Action::NewGame, Action::Flip]);
        assert_eq!(board_actions(&timed(&[])), [Action::NewGame, Action::Flip]);
    }

    #[test]
    fn an_untimed_game_on_offers_everything_but_the_clock() {
        let mut game = new_game();
        game.play("e2e4", 0.);
        assert_eq!(
            board_actions(&game),
            [
                Action::TakeBack,
                Action::Draw,
                Action::Resign,
                Action::NewGame,
                Action::Flip,
                Action::CopyPgn,
                Action::Analyse,
            ]
        );
    }

    #[test]
    fn a_timed_game_on_can_be_paused_and_then_resumed() {
        let mut game = timed(&["e2e4"]);
        assert!(board_actions(&game).contains(&Action::Pause));
        assert!(!board_actions(&game).contains(&Action::Resume));
        game.toggle_pause(1000.);
        assert!(board_actions(&game).contains(&Action::Resume));
        assert!(!board_actions(&game).contains(&Action::Pause));
    }

    #[test]
    fn a_finished_game_can_be_taken_back_but_not_drawn_resigned_or_paused() {
        let mut game = timed(&["e2e4"]);
        game.resign(Color::Black);
        assert_eq!(
            board_actions(&game),
            [
                Action::TakeBack,
                Action::NewGame,
                Action::Flip,
                Action::CopyPgn,
                Action::Analyse,
            ]
        );
    }

    #[test]
    fn a_game_lost_on_time_cannot_be_taken_back() {
        let mut game = timed(&["e2e4"]);
        assert!(!timed_out(&game));
        assert!(game.expire(60_001.));
        assert!(timed_out(&game));
        assert_eq!(
            board_actions(&game),
            [
                Action::NewGame,
                Action::Flip,
                Action::CopyPgn,
                Action::Analyse,
            ]
        );
    }

    #[test]
    fn the_latest_move_is_shown_unless_an_earlier_one_is_looked_back_at() {
        assert_eq!(shown_ply(None, 4), 4);
        assert_eq!(shown_ply(Some(1), 4), 1);
        // A move taken back past the one looked at shows the latest.
        assert_eq!(shown_ply(Some(6), 4), 4);
        assert_eq!(shown_ply(None, 0), 0);
    }

    #[test]
    fn stepping_to_the_latest_move_or_past_it_stops_looking_back() {
        assert_eq!(looking_back(2, 4), Some(2));
        assert_eq!(looking_back(0, 4), Some(0));
        assert_eq!(looking_back(4, 4), None);
        assert_eq!(looking_back(9, 4), None);
        assert_eq!(looking_back(0, 0), None);
    }
}
