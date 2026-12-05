//! The engine on the analysis board: Stockfish's search and Lichess's cloud evaluation for
//! the position shown, their lines and the engine panel.

use super::*;
use crate::prefs::ViewPreference;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, Position};
use kchess_contracts::types::{AnalysisReason, AnalysisRequest, EngineLine, LichessEngineChoice};
use kchess_ui_app::log::ResultExt as _;

impl AnalysisPage {
    pub fn engine_on(cx: &App) -> bool {
        crate::prefs::get(cx).analysis_engine.unwrap_or(true)
    }

    /// Practising a position: the engine (and anything else that knows) would tell.
    pub(super) fn hides_engine(&self) -> bool {
        self.computer.is_some()
            || self
                .practice
                .as_ref()
                .is_some_and(practice::Practice::hides_engine)
    }

    pub(super) fn assistance_allowed(cx: &App) -> bool {
        kchess_ui_board::live_game::handle(cx)
            .read(cx)
            .assistance_allowed()
    }

    /// Why engine help is held back, if it is.
    pub(super) fn pause(cx: &App) -> Option<Pause> {
        kchess_ui_board::live_game::handle(cx).read(cx).pause()
    }

    /// The engine can analyse, as the core last said.
    pub(crate) fn engine_ready(&self) -> bool {
        self.engine_ready == Some(true)
    }

    /// The engine can analyse: this computer's, or the one chosen on Lichess.
    pub(super) fn analysis_ready(&self) -> bool {
        self.engine_ready() || self.lichess_engine.is_some()
    }

    /// The engine whose evaluations the board shows now, as its updates name it.
    fn current_engine(&self) -> Option<String> {
        match &self.lichess_engine {
            Some(choice) => Some(format!("lichess:{}", choice.id)),
            None => self.engine_identity.clone(),
        }
    }

    /// The Lichess engine chosen for the board, while it is registered and plays this variant.
    fn chosen_lichess_engine(&self, cx: &App) -> Option<LichessEngineChoice> {
        let choice = crate::prefs::get(cx).analysis_lichess_engine.clone()?;
        let variant = self
            .fairy_variant()
            .map_or("chess", |variant| variant.as_str());
        crate::lichess_engines::handle(cx)
            .read(cx)
            .find(&choice)
            .filter(|registered| registered.engine.variants.iter().any(|v| v == variant))
            .map(crate::lichess_engines::Registered::choice)
    }

    /// Follows the choice of engine, which also turns on the variant shown: another engine's
    /// evaluations are no longer this one's. Whether it changed.
    fn follow_lichess_engine(&mut self, cx: &App) -> bool {
        let chosen = self.chosen_lichess_engine(cx);
        if chosen == self.lichess_engine {
            return false;
        }
        self.lichess_engine = chosen;
        self.clear_evaluations();
        true
    }

    /// The choice of engine or the engines registered changed.
    pub(super) fn pick_lichess_engine(&mut self, cx: &mut Context<Self>) {
        if self.follow_lichess_engine(cx) {
            self.engine_changed(cx);
        }
    }

    /// Start following the board with the engine (the page is shown).
    pub(crate) fn attach(&mut self, cx: &mut Context<Self>) {
        if self.attached {
            return;
        }
        self.attached = true;
        let status = cx
            .global::<AppCore>()
            .request(calls::EngineStatus { variant: None });
        cx.spawn(async move |this, cx| {
            let status = status.await.warn_on_err();
            this.update(cx, |this, cx| {
                this.engine_ready = Some(status.as_ref().is_some_and(|status| status.ready));
                let identity = status.and_then(|status| status.identity);
                if identity != this.engine_identity {
                    // Another engine: what the old one said is no longer this one's.
                    this.engine_identity = identity;
                    this.clear_evaluations();
                }
                this.engine_changed(cx);
            })
            .ok();
        })
        .detach();
        let engines = crate::lichess_engines::handle(cx);
        if engines.read(cx).engines.is_none()
            && crate::prefs::get(cx).analysis_lichess_engine.is_some()
        {
            engines.update(cx, |engines, cx| engines.refresh(cx));
        }
        self.ask_cloud(cx);
        self.analyse(cx);
    }

    /// Stop the engine when the page is left.
    pub(crate) fn detach(&mut self, cx: &mut Context<Self>) {
        if !self.attached {
            return;
        }
        self.attached = false;
        self.cloud_task = None;
        self.stop_computer_practice(cx);
        self.search.stop(true, cx);
    }

    pub(super) fn engine_changed(&mut self, cx: &mut Context<Self>) {
        self.analyse(cx);
        self.ask_cloud(cx);
        self.redraw(cx);
    }

    /// `analyse`: search the position shown, unless the engine is off, nothing is left to search,
    /// or a finished search with enough lines is already known.
    pub(super) fn analyse(&mut self, cx: &mut Context<Self>) {
        if !self.attached {
            return;
        }
        self.follow_lichess_engine(cx);
        let fen = self.engine_fen();
        let threat = self.threat_position().is_some();
        let engine_on = Self::engine_on(cx);
        let lines = prefs_lines(cx);
        let infinite = crate::prefs::get(cx).analysis_infinite.unwrap_or(false);
        let position = self.position();
        if !engine_on
            || !self.analysis_ready()
            || position.is_none()
            || game_over(position.as_ref()).is_some()
            || !Self::assistance_allowed(cx)
            || self.reviewing(cx).is_some()
            || self.computer.is_some()
        {
            // Turning analysis off releases the engine; other pauses keep it warm.
            self.search.stop(!engine_on, cx);
            cx.notify();
            return;
        }
        let context = self.engine_context();
        if !infinite
            && self
                .evaluations
                .settled(&context, self.current_engine().as_deref(), lines)
        {
            self.search.stop(false, cx);
            cx.notify();
            return;
        }
        let asked = AnalysisRequest {
            fen: fen.clone(),
            lines: lines.clamp(1, 5) as u32,
            infinite: Some(infinite),
            root_fen: Some(if threat {
                fen.clone()
            } else {
                self.root.fen.clone()
            }),
            moves: Some(if threat {
                Vec::new()
            } else {
                moves_of(&self.path)
            }),
            client_id: None,
            // Fairy-Stockfish analyses the other variants.
            variant: self
                .fairy_variant()
                .map(|variant| variant.as_str().to_string()),
            lichess_engine: self.lichess_engine.clone(),
        };
        // Every look searches again: the board asks only when what it shows changed, or to retry.
        self.search
            .restart(Some(asked), |page: &mut AnalysisPage| &mut page.search, cx);
        cx.notify();
    }

    /// The client id of the search the board last sent, and whether the engine is searching.
    #[cfg(any(test, feature = "test-support"))]
    pub fn engine_search(&self) -> (Option<u64>, bool) {
        (self.search.started(), self.search.busy)
    }

    /// The position the board's search is for, and its context.
    #[cfg(any(test, feature = "test-support"))]
    pub fn engine_target(&self) -> (String, String) {
        (self.engine_fen(), self.engine_context())
    }

    /// An engine update: kept when it is for the search running now.
    pub(super) fn receive(&mut self, update: AnalysisUpdate, cx: &mut Context<Self>) {
        if !self.search.receive(&update) {
            return;
        }
        self.remember(&update);
        self.redraw(cx);
    }

    /// `remember`: keep the deepest evaluation of each position, a completed one over an
    /// interrupted one, and never a failed search.
    pub(super) fn remember(&mut self, update: &AnalysisUpdate) {
        self.evaluations.remember(update);
    }

    /// The deepest evaluation known for the position shown.
    pub(super) fn evaluation(&self, cx: &App) -> Option<&AnalysisUpdate> {
        if !Self::assistance_allowed(cx) {
            return None;
        }
        let context = self.engine_context();
        if let Some(live) = &self.search.update
            && live.fen == self.engine_fen()
            && live.context == context
        {
            return Some(live);
        }
        self.evaluations.get(&context)
    }

    /* ── Lichess cloud evaluation ─────────────────────────────────────── */

    pub(super) fn ask_cloud(&mut self, cx: &mut Context<Self>) {
        self.cloud_task = None;
        let fen = self.node().fen.clone();
        if self.cloud.as_ref().map(|cloud| cloud.fen.as_str()) != Some(fen.as_str()) {
            self.cloud = None;
        }
        self.cloud_error = None;
        let cloud_on = cx
            .global::<SettingsHandle>()
            .0
            .read(cx)
            .settings
            .core
            .cloud_eval;
        if !self.attached
            || !cloud_on
            || !self.standard_rules()
            || !Self::assistance_allowed(cx)
            || game_over(self.position().as_ref()).is_some()
        {
            self.cloud = None;
            self.cloud_busy = false;
            return;
        }
        let lines = prefs_lines(cx).clamp(1, 5);
        let core = cx.global::<AppCore>().clone();
        self.cloud_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOUD_DELAY).await;
            this.update(cx, |this, cx| {
                this.cloud_busy = true;
                cx.notify();
            })
            .ok();
            let answer = core
                .lookup(calls::CloudEval {
                    fen: Position(fen),
                    lines: Bounded(lines as u64),
                })
                .await;
            this.update(cx, |this, cx| {
                this.cloud_busy = false;
                match answer {
                    Ok(cloud) => this.cloud = cloud,
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "analysis",
                            &format!("cloud evaluation failed: {}", cause.message),
                        );
                        this.cloud_error = Some(cause.message);
                    }
                }
                this.redraw(cx);
            })
            .ok();
        }));
    }

    /// Lichess's lines for the position shown, when it has some.
    pub(super) fn cloud_lines(&self, cx: &App) -> Vec<EngineLine> {
        match &self.cloud {
            Some(cloud) if Self::assistance_allowed(cx) && cloud.fen == self.node().fen => cloud
                .lines
                .iter()
                .map(|line| EngineLine {
                    rank: line.rank,
                    depth: line.depth as f64,
                    cp: line.cp.map(|cp| cp as f64),
                    mate: line.mate.map(|mate| mate as f64),
                    pv: line.pv.clone(),
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Without the local engine, the cloud's lines drive the bar, arrows and line list.
    pub(super) fn using_cloud(&self, cx: &App) -> bool {
        (!Self::engine_on(cx) || !self.analysis_ready())
            && self.threat_position().is_none()
            && !self.cloud_lines(cx).is_empty()
    }

    /// The evaluation bar's line: the position's own, also while its threat is shown.
    pub(super) fn bar_line(&self, cx: &App) -> Option<EngineLine> {
        if self.threat_position().is_some() {
            return self
                .evaluations
                .get(&self.context())?
                .lines
                .first()
                .cloned();
        }
        self.lines(cx).first().cloned()
    }

    pub(super) fn lines(&self, cx: &App) -> Vec<EngineLine> {
        if self.using_cloud(cx) {
            self.cloud_lines(cx)
        } else {
            self.evaluation(cx)
                .map(|update| update.lines.clone())
                .unwrap_or_default()
        }
    }

    /// Play an engine line up to (and including) the move clicked.
    /// Only its last move sounds: the line is played at once, not a burst of clips.
    pub(super) fn play_line(&mut self, pv: &[String], up_to: usize, cx: &mut Context<Self>) {
        let line = &pv[..pv.len().min(up_to + 1)];
        for (index, uci) in line.iter().enumerate() {
            self.quiet_moves = index + 1 < line.len();
            let kept = self.play(uci, cx);
            self.quiet_moves = false;
            if !kept {
                break;
            }
        }
    }

    pub(super) fn play_best(&mut self, cx: &mut Context<Self>) {
        // The threat's best move is the opponent's, not one to play here.
        if self.hides_engine() || self.threat_position().is_some() {
            return;
        }
        let best = self
            .lines(cx)
            .first()
            .and_then(|line| line.pv.first().cloned());
        if let Some(uci) = best {
            self.play(&uci, cx);
        }
    }

    pub(super) fn engine_status(&self, cx: &App) -> String {
        if self.using_cloud(cx)
            && let Some(cloud) = &self.cloud
        {
            return cloud_status(cloud.depth, cloud.knodes);
        }
        match self.engine_ready {
            _ if self.lichess_engine.is_some() => {}
            None => return String::new(),
            Some(false) => return "Stockfish not found".into(),
            Some(true) => {}
        }
        if let Some(error) = &self.search.error {
            return error.clone();
        }
        if !Self::engine_on(cx) {
            return "Engine off".into();
        }
        if let Some(over) = game_over(self.position().as_ref()) {
            return over.into();
        }
        if let Some(pause) = Self::pause(cx) {
            return pause.text().into();
        }
        let infinite = crate::prefs::get(cx).analysis_infinite.unwrap_or(false);
        search_status(
            self.threat_position().is_some(),
            self.evaluation(cx),
            infinite,
        )
    }

    /// The engine's head row, the cloud's line and the engine lines.
    pub(super) fn render_engine(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement {
        let engine_on = Self::engine_on(cx);
        let allowed = Self::assistance_allowed(cx);
        let using_cloud = self.using_cloud(cx);
        let lines = self.lines(cx);
        let position = self.position();
        let over = game_over(position.as_ref());
        let result = over.and(position.as_ref()).map(result_of);
        let score = if !engine_on && !using_cloud {
            "—".to_string()
        } else {
            result
                .map(str::to_string)
                .unwrap_or_else(|| format_eval(lines.first()))
        };
        let settings = cx.global::<SettingsHandle>().0.read(cx).settings.clone();
        let cloud_on = settings.core.cloud_eval;
        let lines_choice = self.lines_choice.clone();
        let page = cx.entity().downgrade();
        let settings_button = Popover::new("engine-settings")
            .anchor(Anchor::TopRight)
            .trigger(
                Button::new("engine-settings-button")
                    .ghost()
                    .small()
                    .icon(icon("settings-2"))
                    .tooltip("Engine settings")
                    .accessibility_label("Engine settings"),
            )
            .content(move |_, _, cx| {
                let engine_on = AnalysisPage::engine_on(cx);
                let infinite = crate::prefs::get(cx).analysis_infinite.unwrap_or(false);
                let arrows = crate::prefs::get(cx).analysis_arrows.unwrap_or(true);
                let cloud_on = cx
                    .global::<SettingsHandle>()
                    .0
                    .read(cx)
                    .settings
                    .core
                    .cloud_eval;
                let allowed = AnalysisPage::assistance_allowed(cx);
                let palette = *cx.global::<Palette>();
                let (on_infinite, on_arrows, on_threat) =
                    (page.clone(), page.clone(), page.clone());
                let threat = page.upgrade().is_some_and(|page| page.read(cx).threat);
                // As in Settings: the title and hint take what the control leaves, so a long hint
                // wraps inside the popover instead of running past its edge, and each control ends
                // its row.
                let described = |title: &'static str, hint: Option<&'static str>| {
                    crate::widgets::setting_info(
                        title,
                        hint.map(SharedString::new_static),
                        &palette,
                    )
                    .flex_1()
                };
                v_flex()
                    .w(px(260.))
                    .gap(px(12.))
                    .p(px(4.))
                    .children(engine_choice(&page, cx).map(|choice| {
                        crate::widgets::setting_row(described("Engine", None), choice)
                    }))
                    .child(crate::widgets::setting_row(
                        described("Infinite analysis", Some("Keep searching past depth 26")),
                        Switch::new("infinite")
                            .large()
                            .checked(infinite)
                            .disabled(!engine_on)
                            .accessibility_label("Infinite analysis")
                            .on_click(move |on, window, cx| {
                                let on = *on;
                                let set = {
                                    let page = on_infinite.clone();
                                    move |on: bool, cx: &mut App| {
                                        crate::prefs::set(
                                            cx,
                                            ViewPreference::AnalysisInfinite(Some(on)),
                                        );
                                        let _ = page.update(cx, |page, cx| page.engine_changed(cx));
                                    }
                                };
                                set(on, cx);
                                crate::setting_notice::offer(
                                    crate::setting_notice::switched("Infinite analysis", on),
                                    move |_, cx| set(!on, cx),
                                    window,
                                    cx,
                                );
                            }),
                    ))
                    .child(crate::widgets::setting_row(
                        described("Show engine arrows", None),
                        Switch::new("arrows")
                            .large()
                            .checked(arrows)
                            .disabled(!engine_on)
                            .accessibility_label("Show engine arrows")
                            .on_click(move |on, window, cx| {
                                let on = *on;
                                let set = {
                                    let page = on_arrows.clone();
                                    move |on: bool, cx: &mut App| {
                                        crate::prefs::set(
                                            cx,
                                            ViewPreference::AnalysisArrows(Some(on)),
                                        );
                                        page.update(cx, |page, cx| page.redraw(cx)).ok();
                                    }
                                };
                                set(on, cx);
                                crate::setting_notice::offer(
                                    crate::setting_notice::switched("Engine arrows", on),
                                    move |_, cx| set(!on, cx),
                                    window,
                                    cx,
                                );
                            }),
                    ))
                    .child(crate::widgets::setting_row(
                        described(
                            "Show threat",
                            Some("The opponent's best move if it were their turn (X)"),
                        ),
                        Switch::new("threat")
                            .large()
                            .checked(threat)
                            .disabled(!engine_on)
                            .accessibility_label("Show threat")
                            .on_click(move |_, _, cx| {
                                let _ = on_threat.update(cx, |page, cx| page.toggle_threat(cx));
                            }),
                    ))
                    .child(crate::widgets::setting_row(
                        described(
                            "Lichess cloud evaluation",
                            Some("Sends positions to Lichess"),
                        ),
                        Switch::new("cloud")
                            .large()
                            .checked(cloud_on)
                            .disabled(!allowed)
                            .accessibility_label("Lichess cloud evaluation")
                            .on_click(|on, _, cx| {
                                let on = *on;
                                crate::settings::change(cx, move |s| s.core.cloud_eval = on);
                            }),
                    ))
                    .child(crate::widgets::setting_row(
                        described("Engine lines", None),
                        div().w(px(112.)).child(
                            Select::new(&lines_choice)
                                .small()
                                .disabled(!engine_on && !cloud_on)
                                .accessibility_label("Engine lines"),
                        ),
                    ))
            });
        let status = self.engine_status(cx);
        let head = crate::engine_view::engine_head(
            crate::engine_view::EngineHead {
                switch: Switch::new("engine-on")
                    .large()
                    .checked(engine_on)
                    .disabled(!self.analysis_ready() || !allowed)
                    .accessibility_label("Engine analysis")
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_engine(cx)))
                    .into_any_element(),
                score: score.into(),
                live: engine_on || using_cloud,
                busy: engine_on && self.search.busy,
                status: status.into(),
                failed: self.search.error.is_some(),
                after_status: (Self::pause(cx) == Some(Pause::Unverified))
                    .then(|| check_again_button("engine-check-again").into_any_element()),
                actions: Some(settings_button.into_any_element()),
            },
            palette,
        );
        let threat = self.threat_position().is_some();
        let cloud_line = (cloud_on && allowed && !using_cloud && !threat).then(|| {
            let cloud_lines = self.cloud_lines(cx);
            let text: AnyElement = match cloud_lines.first() {
                Some(best) => {
                    let pv = best.pv.clone();
                    let first = pv_san(&self.node().fen, &pv, 1, self.root.variant())
                        .first()
                        .map(|played| played.san.clone())
                        .unwrap_or_default();
                    h_flex()
                        .gap(px(4.))
                        .child(format!(
                            "Lichess cloud: {} at depth {} ·",
                            format_eval(Some(best)),
                            self.cloud
                                .as_ref()
                                .map(|cloud| cloud.depth)
                                .unwrap_or_default()
                        ))
                        .child(
                            div()
                                .id("cloud-play")
                                .role(Role::Button)
                                .keyboard_focus(palette.primary)
                                .aria_label(format!("Play {first}"))
                                .underline()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.play_line(&pv, pv.len().saturating_sub(1), cx)
                                }))
                                .child(format!("play {first}")),
                        )
                        .into_any_element()
                }
                None => div()
                    .child(if self.cloud_busy {
                        "Asking Lichess cloud…".to_string()
                    } else {
                        self.cloud_error.clone().unwrap_or_else(|| {
                            "Lichess cloud has no evaluation of this position".into()
                        })
                    })
                    .into_any_element(),
            };
            h_flex()
                .gap(px(4.))
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .child(icon("cloud").size(px(12.)))
                .child(text)
        });
        let body: Option<AnyElement> = if self.engine_ready == Some(false)
            && self.lichess_engine.is_none()
            && !using_cloud
        {
            Some(
                h_flex()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(palette.text_muted)
                    .child(
                        div()
                            .id("setup-stockfish")
                            .role(Role::Link)
                            .keyboard_focus(palette.primary)
                            .aria_label("Set up Stockfish")
                            .underline()
                            .cursor_pointer()
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open_settings(
                                    kchess_ui_nav::sections::Section::Engine,
                                    window,
                                    cx,
                                )
                            })
                            .child("Set up Stockfish"),
                    )
                    .child("to see evaluations.")
                    .into_any_element(),
            )
        } else if allowed && (engine_on || using_cloud) {
            Some(
                {
                    let page = cx.entity().downgrade();
                    crate::engine_view::engine_lines(
                        crate::engine_view::EngineLines {
                            fen: &self.engine_fen(),
                            variant: self.root.variant(),
                            orientation: self.orientation,
                            lines: &lines,
                            pending: if using_cloud { 0 } else { prefs_lines(cx) },
                            ended: over.map(|_| "Nothing to analyse"),
                        }, // A threat's line starts from a position that is not on the board.
                        std::rc::Rc::new(move |pv: &[String], at, _: &mut Window, cx: &mut App| {
                            if !threat {
                                page.update(cx, |page, cx| page.play_line(pv, at, cx)).ok();
                            }
                        }),
                        palette,
                        crate::notation::figurine(cx),
                    )
                }
                .into_any_element(),
            )
        } else {
            None
        };
        v_flex()
            .flex_none()
            .gap(px(8.))
            .child(head)
            .children(cloud_line)
            .children(body)
    }
}

impl AnalysisPage {
    /// Show `count` engine lines (the Undo of a change in the engine settings).
    pub(super) fn set_lines(&mut self, count: usize, window: &mut Window, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::AnalysisLines(Some(count)));
        self.lines_choice.update(cx, |choice, cx| {
            choice.set_selected_index(Some(IndexPath::new(count - 1)), window, cx);
        });
        self.engine_changed(cx);
    }
}

/// The engine's status while Lichess's cloud evaluation is shown: its depth, and its nodes in
/// millions (`knodes` thousands).
fn cloud_status(depth: u64, knodes: u64) -> String {
    format!(
        "Lichess cloud · depth {depth} · {}M nodes",
        (knodes as f64 / 1000.).round()
    )
}

/// The engine's status while it searches, for the threat when `threat`: "Starting…" before its
/// first update, then the depth reached (of 26 unless `infinite`), its speed, and whether it is
/// still searching or was interrupted.
fn search_status(threat: bool, update: Option<&AnalysisUpdate>, infinite: bool) -> String {
    let threat = if threat { "Threat · " } else { "" };
    let Some(update) = update else {
        return format!("{threat}Starting…");
    };
    let depth = format!(
        "Depth {}{}",
        update.depth,
        if infinite { "" } else { "/26" }
    );
    let nps = update.nps.unwrap_or_default();
    let speed = if nps >= 1e6 {
        format!(" · {:.1}M nodes/s", nps / 1e6)
    } else if nps > 0. {
        format!(" · {}k nodes/s", (nps / 1000.).round())
    } else {
        String::new()
    };
    let tail = if update.reason == Some(AnalysisReason::Interrupted) {
        " · Interrupted — retry or change position"
    } else if update.done {
        ""
    } else {
        "…"
    };
    format!("{threat}{depth}{speed}{tail}")
}

/// The engine lines chosen (1–5, three by default).
pub(super) fn prefs_lines(cx: &App) -> usize {
    crate::prefs::get(cx)
        .analysis_lines
        .unwrap_or(3)
        .clamp(1, 5)
}

/// The popover's choice between this computer's engine and the engines registered on Lichess,
/// once there are some.
fn engine_choice(page: &WeakEntity<AnalysisPage>, cx: &App) -> Option<AnyElement> {
    let engines = crate::lichess_engines::handle(cx)
        .read(cx)
        .engines
        .clone()
        .filter(|engines| !engines.is_empty())?;
    let several = engines
        .iter()
        .any(|registered| registered.account != engines[0].account);
    let chosen = crate::prefs::get(cx).analysis_lichess_engine.clone();
    let current = chosen
        .as_ref()
        .and_then(|choice| {
            engines
                .iter()
                .find(|registered| registered.choice() == *choice)
        })
        .cloned();
    let label: SharedString = current
        .as_ref()
        .map_or(SharedString::new_static("This computer"), |registered| {
            registered.engine.name.clone().into()
        });
    let page = page.clone();
    Some(
        Button::new("analysis-engine-choice")
            .outline()
            .small()
            .label(label.clone())
            .accessibility_label(SharedString::from(format!("Engine: {label}")))
            .dropdown_menu(move |menu, _, _| {
                let pick = |choice: Option<LichessEngineChoice>| {
                    let page = page.clone();
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        crate::prefs::set(
                            cx,
                            ViewPreference::AnalysisLichessEngine(choice.clone()),
                        );
                        page.update(cx, |page, cx| page.pick_lichess_engine(cx))
                            .ok();
                    }
                };
                let menu = menu.item(
                    PopupMenuItem::new("This computer")
                        .checked(current.is_none())
                        .on_click(pick(None)),
                );
                engines.iter().fold(menu, |menu, registered| {
                    let name = if several {
                        format!("{} · @{}", registered.engine.name, registered.account)
                    } else {
                        registered.engine.name.clone()
                    };
                    menu.item(
                        PopupMenuItem::new(name)
                            .checked(current.as_ref() == Some(registered))
                            .on_click(pick(Some(registered.choice()))),
                    )
                })
            })
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::{AnalysisReason, AnalysisUpdate, cloud_status, search_status};

    fn update(depth: f64, nps: Option<f64>, done: bool) -> AnalysisUpdate {
        AnalysisUpdate {
            id: 1,
            fen: "fen".into(),
            depth,
            nps,
            lines: Vec::new(),
            done,
            context: "c".into(),
            client_id: None,
            reason: done.then_some(AnalysisReason::Completed),
            engine: "sf".into(),
            error: None,
        }
    }

    #[test]
    fn the_cloud_says_its_depth_and_nodes_in_millions() {
        assert_eq!(
            cloud_status(40, 85_400),
            "Lichess cloud · depth 40 · 85M nodes"
        );
        assert_eq!(cloud_status(22, 500), "Lichess cloud · depth 22 · 1M nodes");
    }

    #[test]
    fn a_search_starts_before_its_first_update() {
        assert_eq!(search_status(false, None, false), "Starting…");
        assert_eq!(search_status(true, None, false), "Threat · Starting…");
    }

    #[test]
    fn a_search_says_its_depth_of_26_while_it_runs() {
        let running = update(12., None, false);
        assert_eq!(search_status(false, Some(&running), false), "Depth 12/26…");
        let done = update(26., None, true);
        assert_eq!(search_status(false, Some(&done), false), "Depth 26/26");
        // An endless search has no last depth.
        assert_eq!(
            search_status(true, Some(&running), true),
            "Threat · Depth 12…"
        );
    }

    #[test]
    fn a_search_says_its_speed_in_thousands_or_millions_of_nodes() {
        let at = |nps: f64| search_status(false, Some(&update(20., Some(nps), true)), false);
        assert_eq!(at(0.), "Depth 20/26");
        assert_eq!(at(850_400.), "Depth 20/26 · 850k nodes/s");
        assert_eq!(at(1_000_000.), "Depth 20/26 · 1.0M nodes/s");
        assert_eq!(at(2_460_000.), "Depth 20/26 · 2.5M nodes/s");
    }

    #[test]
    fn an_interrupted_search_says_how_to_go_on() {
        let mut cut = update(14., None, true);
        cut.reason = Some(AnalysisReason::Interrupted);
        assert_eq!(
            search_status(false, Some(&cut), false),
            "Depth 14/26 · Interrupted — retry or change position"
        );
    }
}
