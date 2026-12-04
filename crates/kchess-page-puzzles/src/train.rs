//! The Train tab's session: what it asks the core for, what it does with the answers, and the
//! choices of what to train.

use super::*;

impl PuzzlesPage {
    pub(super) fn mode(cx: &App) -> String {
        crate::prefs::get(cx)
            .puzzle_mode
            .clone()
            .unwrap_or_else(|| "practice".into())
    }

    /// The account picker lists the connected accounts, with the one rated puzzles go to.
    pub(super) fn sync_accounts(&self, window: &mut Window, cx: &mut Context<Self>) {
        let choices: Vec<Choice> = self
            .accounts(cx)
            .into_iter()
            .map(|name| Choice::new(name.clone(), format!("@{name}")))
            .collect();
        let account = SharedString::from(self.account(cx));
        self.account_select.update(cx, |state, cx| {
            state.set_items(choices, window, cx);
            state.set_selected_value(&account, window, cx);
        });
    }

    /// The connected accounts.
    pub(super) fn accounts(&self, cx: &App) -> Vec<String> {
        crate::accounts::handle(cx).read(cx).connected()
    }

    /// The connected account rated puzzles go to.
    pub(super) fn account(&self, cx: &App) -> String {
        let preferred = crate::prefs::get(cx)
            .puzzle_account
            .clone()
            .unwrap_or_default();
        let connected = self.accounts(cx);
        let accounts: Vec<ListedAccount> = connected
            .iter()
            .map(|username| ListedAccount {
                username: Some(username),
                connected: true,
            })
            .collect();
        connected_account_index(&accounts, Some(&preferred))
            .and_then(|index| connected.get(index).cloned())
            .unwrap_or_default()
    }

    fn selection(&self, cx: &App) -> Selection {
        Selection {
            account: self.account(cx),
            angle: crate::prefs::get(cx)
                .puzzle_angle
                .clone()
                .unwrap_or_else(|| "mix".into()),
            difficulty: crate::prefs::get(cx)
                .puzzle_difficulty
                .clone()
                .unwrap_or_else(|| "normal".into()),
            color: crate::prefs::get(cx)
                .puzzle_color
                .clone()
                .unwrap_or_else(|| "random".into()),
            mode: Self::mode(cx),
        }
    }

    /// Play `puzzles` (missed ones due) one after another, then go on training as before.
    pub(crate) fn review(&mut self, puzzles: Vec<Puzzle>, cx: &mut Context<Self>) {
        self.reviews = puzzles.into();
        self.next(cx);
    }

    /// The next puzzle: the next missed one to review, or a new one.
    pub(super) fn next(&mut self, cx: &mut Context<Self>) {
        match self.reviews.pop_front() {
            Some(puzzle) => {
                self.retry(puzzle, cx);
                self.reviewing = true;
            }
            None => self.load_next(cx),
        }
    }

    /// A new puzzle, as chosen; the missed puzzles left to review are left for Home to offer.
    pub(super) fn load_next(&mut self, cx: &mut Context<Self>) {
        self.reviews.clear();
        self.reviewing = false;
        let step = self
            .session
            .load_begin(&self.selection(cx), true, &local_day());
        self.follow(step, Settle::Load, cx);
        self.sync_board(cx);
    }

    /// Run the steps' host calls in order until one asks for nothing more.
    pub(super) fn follow(&mut self, step: Step, settle: Settle, cx: &mut Context<Self>) {
        if let Some(record) = step.record {
            self.record(record, cx);
        }
        let Some(call) = step.call else {
            return;
        };
        let (method, request) = puzzle_request(cx.global::<AppCore>(), &call.request);
        cx.spawn(async move |this, cx| {
            let reply = request.await.map_err(|cause| {
                crate::log::write(
                    Level::Warn,
                    "puzzles",
                    &format!("{method} failed: {}", cause.message),
                );
                Failure {
                    message: cause.message,
                    kind: cause.kind,
                }
            });
            this.update(cx, |this, cx| {
                let selection = this.selection(cx);
                let next = settle.apply(&mut this.session, call.resume, reply, &selection);
                this.follow(next, settle, cx);
                this.sync_board(cx);
            })
            .ok();
        })
        .detach();
    }
}

/// A core call's answer, on its way.
type Sent = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Answer, kchess_contracts::CoreError>>>,
>;

/// The session's value as the contract's type of it, read by the contract's own check as the
/// core reads what is sent to it (a whole rating written `1500.0` is the integer 1500).
pub(super) fn as_contract<T: kchess_contracts::check::Validate>(
    value: &impl serde::Serialize,
) -> Result<T, kchess_contracts::CoreError> {
    let value = serde_json::to_value(value)
        .map_err(|cause| kchess_contracts::CoreError::new(cause.to_string()))?;
    T::validate(value).map_err(kchess_contracts::CoreError::new)
}

/// A call sent, its answer as the session reads it.
fn answer<C: kchess_contracts::calls::CoreCall + Send + 'static>(
    core: &AppCore,
    call: Result<C, kchess_contracts::CoreError>,
    read: fn(C::Answer) -> Answer,
) -> Sent
where
    C::Answer: Send,
{
    let sent = call.map(|call| core.request(call));
    Box::pin(async move { sent?.await.map(read) })
}

/// Lichess's answer, or that the account must be reconnected.
fn lichess<T>(reply: kchess_contracts::types::Reply<T>, read: impl FnOnce(T) -> Answer) -> Answer {
    match reply {
        kchess_contracts::types::Reply::Done(answer) => read(answer),
        kchess_contracts::types::Reply::NeedsReconnect => Answer::NeedsReconnect,
    }
}

/// A puzzle step's core call, sent, and its method's name.
fn puzzle_request(core: &AppCore, request: &Request) -> (&'static str, Sent) {
    use kchess_contracts::calls::CoreCall;
    match request {
        Request::LocalPuzzles(query) => (
            calls::LocalPuzzles::METHOD,
            answer(
                core,
                as_contract(query).map(|query| calls::LocalPuzzles { query }),
                Answer::Local,
            ),
        ),
        Request::PuzzleNext(draw) => (
            calls::PuzzleNext::METHOD,
            answer(
                core,
                as_contract(draw).map(|request| calls::PuzzleNext { request }),
                |reply| {
                    lichess(reply, |draw| Answer::Drawn {
                        puzzle: draw.puzzle,
                        rating: draw.glicko.and_then(|glicko| glicko.rating),
                    })
                },
            ),
        ),
        Request::PuzzleSolve(solve) => (
            calls::PuzzleSolve::METHOD,
            answer(
                core,
                as_contract(solve).map(|request| calls::PuzzleSolve { request }),
                |reply| {
                    lichess(reply, |solved| Answer::Solved {
                        rating_diff: solved.rating_diff.flatten().map(|diff| diff as f64),
                    })
                },
            ),
        ),
        Request::PuzzleReplay(query) => (
            calls::PuzzleReplay::METHOD,
            answer(
                core,
                (|| {
                    Ok(calls::PuzzleReplay {
                        account: as_contract(&query.account)?,
                        days: as_contract(&query.days)?,
                        theme: as_contract(&query.theme)?,
                    })
                })(),
                |reply| {
                    lichess(reply, |replay| Answer::Replay {
                        remaining: replay.remaining,
                        name: replay.name,
                    })
                },
            ),
        ),
        Request::PuzzleById(id) => (
            calls::PuzzleById::METHOD,
            answer(
                core,
                as_contract(id).map(|id| calls::PuzzleById { id }),
                |puzzle| Answer::Drawn {
                    puzzle: Some(puzzle),
                    rating: None,
                },
            ),
        ),
    }
}

impl PuzzlesPage {
    /// Keep an attempt in the local log; a failed write never interrupts training.
    fn record(&mut self, attempt: impl serde::Serialize, cx: &mut Context<Self>) {
        let save = as_contract(&attempt).map(|attempt| {
            cx.global::<AppCore>()
                .request(calls::RecordPuzzleAttempt { attempt })
        });
        let turn = self.progress_reads.start();
        cx.spawn(async move |this, cx| match async { save?.await }.await {
            Ok(progress) => {
                this.update(cx, |this, cx| {
                    if this.progress_reads.is_current(turn) {
                        this.progress = progress;
                        cx.notify();
                    }
                })
                .ok();
            }
            Err(cause) => crate::log::write(
                Level::Warn,
                "puzzles",
                &format!("recording the attempt failed: {}", cause.message),
            ),
        })
        .detach();
    }

    pub(super) fn report(&mut self, win: bool, detail: Detail, cx: &mut Context<Self>) {
        let step = self
            .session
            .report_begin(win, Some(detail), &self.selection(cx));
        self.follow(step, Settle::Report, cx);
    }

    /* ── The board ────────────────────────────────────────────────────── */

    /// A new puzzle (a new key) starts the board afresh.
    fn sync_board(&mut self, cx: &mut Context<Self>) {
        let ready = self.session.phase() == Phase::Ready;
        let key = self.session.puzzle_key();
        let shown = self.puzzle.read(cx).puzzle().is_some();
        match self.session.current().cloned() {
            Some(puzzle) if ready && (!shown || key != self.shown_key) => {
                self.shown_key = key;
                let outcome = self.session.state().attempt_outcome;
                self.puzzle
                    .update(cx, |board, cx| board.start(puzzle, outcome, cx));
            }
            _ if !ready => self.puzzle.update(cx, |board, cx| board.clear(cx)),
            _ => {}
        }
        cx.notify();
    }

    /// The puzzle is over: count and log it, and go on to the next one after a solve when asked.
    pub(super) fn done(&mut self, cx: &mut Context<Self>) {
        let step = self.session.end(&local_day());
        self.follow(step, Settle::Load, cx);
        let solved = self.puzzle.read(cx).status() == PuzzleStatus::Solved;
        let auto_next = crate::settings::frontend(cx).puzzle_auto_next;
        if solved && auto_next {
            let key = self.session.puzzle_key();
            // An earlier puzzle's countdown has nothing left to do (it was replaced): dropped,
            // not kept with every puzzle solved since the page opened.
            self.timers.clear();
            self.timers.push(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(AUTO_NEXT_DELAY).await;
                this.update(cx, |this, cx| {
                    // Moving on by hand, or changing what to train, already replaced the puzzle.
                    if this.session.puzzle_key() == key && this.session.phase() == Phase::Ready {
                        this.next(cx);
                    }
                })
                .ok();
            }));
        }
    }

    /// The Lichess stats view, made when first needed (the Stats tab, and Rush's results).
    pub(super) fn stats_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<stats::PuzzleStats> {
        if let Some(stats) = &self.stats {
            return stats.clone();
        }
        let themes = self.theme_list.clone();
        let stats = cx.new(|cx| stats::PuzzleStats::new(themes, window, cx));
        self._subscriptions.push(cx.subscribe_in(
            &stats,
            window,
            |this, view, event: &stats::StatsEvent, window, cx| match event {
                stats::StatsEvent::Train(key) => {
                    let key = key.clone();
                    this.train_theme(&key, window, cx);
                }
                stats::StatsEvent::Replay { theme, days } => {
                    let theme = theme.clone();
                    this.replay_mistakes(*days, &theme, cx);
                }
                stats::StatsEvent::Reconnect => {
                    crate::accounts::handle(cx)
                        .update(cx, |accounts, cx| accounts.connect(window, cx));
                }
                stats::StatsEvent::Account(name) => {
                    crate::prefs::set(cx, ViewPreference::PuzzleAccount(Some(name.clone())));
                    this.sync_accounts(window, cx);
                    let (account, accounts) = (this.account(cx), this.accounts(cx));
                    view.update(cx, |stats, cx| stats.shown(account, accounts, window, cx));
                    this.load_next(cx);
                }
            },
        ));
        self.stats = Some(stats.clone());
        stats
    }

    /// `retry`: play an earlier puzzle again on the Train tab (unrated, not counted).
    pub(crate) fn retry(&mut self, puzzle: Puzzle, cx: &mut Context<Self>) {
        Tab::Train.store(cx);
        self.reviewing = false;
        let step = self
            .session
            .retry(puzzle, &self.selection(cx), &local_day());
        self.follow(step, Settle::Load, cx);
        self.sync_board(cx);
        cx.notify();
    }

    /// Train any theme from the downloaded puzzles.
    pub(super) fn use_downloaded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Tab::Train.store(cx);
        crate::prefs::set(cx, ViewPreference::PuzzleMode(Some("offline".to_string())));
        self.choose_angle("mix", window, cx);
    }

    pub(super) fn choose_mode(&mut self, mode: &'static str, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::PuzzleMode(Some(mode.to_string())));
        self.load_next(cx);
    }

    /// Train another theme, as choosing it in the select does.
    pub(super) fn choose_angle(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::PuzzleAngle(Some(key.to_string())));
        let key = SharedString::from(key.to_string());
        self.theme_select.update(cx, |state, cx| {
            state.set_selected_value(&key, window, cx);
            if state.selected_value() != Some(&key) {
                state.set_selected_index(Some(IndexPath::default()), window, cx);
            }
        });
        self.load_next(cx);
    }

    /// Train a theme from another tab or a finished puzzle's themes: back on Train, with it chosen.
    pub(crate) fn train_theme(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        Tab::Train.store(cx);
        self.choose_angle(key, window, cx);
    }

    pub(super) fn choose_difficulty(
        &mut self,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::prefs::set(cx, ViewPreference::PuzzleDifficulty(Some(key.to_string())));
        let index = DIFFICULTIES
            .iter()
            .position(|(value, _)| *value == key)
            .unwrap_or(2);
        self.difficulty_select.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(index)), window, cx)
        });
        self.load_next(cx);
    }

    /// Remember the opening an opening page asked for puzzles of, as the theme to
    /// train; a page made after this starts with it.
    pub(crate) fn choose_opening(key: &str, name: &str, cx: &mut App) {
        crate::prefs::set(
            cx,
            ViewPreference::PuzzleOpening(Some(PuzzleOpening {
                key: key.to_string(),
                name: name.to_string(),
            })),
        );
        crate::prefs::set(cx, ViewPreference::PuzzleAngle(Some(key.to_string())));
        Tab::Train.store(cx);
    }

    /// The opening chosen with [`Self::choose_opening`], on a page made before it.
    pub(crate) fn opening_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme_list = theme_items(cx);
        let choices = theme_choices(cx);
        self.theme_select
            .update(cx, |state, cx| state.set_items(choices, window, cx));
        let angle = crate::prefs::get(cx)
            .puzzle_angle
            .clone()
            .unwrap_or_else(|| "mix".into());
        self.choose_angle(&angle, window, cx);
    }

    /// Back on Train, the puzzles of `theme` failed on Lichess in the last `days` days, one by
    /// one, until they run out or another choice is made.
    pub(super) fn replay_mistakes(&mut self, days: u32, theme: &str, cx: &mut Context<Self>) {
        Tab::Train.store(cx);
        let step = self
            .session
            .start_replay(days, theme, &self.selection(cx), true, &local_day());
        self.follow(step, Settle::Load, cx);
        self.sync_board(cx);
    }

    /// Back to training what was chosen.
    pub(super) fn stop_replay(&mut self, cx: &mut Context<Self>) {
        let step = self.session.stop_replay(&local_day());
        self.follow(step, Settle::Load, cx);
        self.load_next(cx);
    }

    pub(super) fn reset_session(&mut self, cx: &mut Context<Self>) {
        let step = self.session.reset_session();
        self.follow(step, Settle::Load, cx);
        cx.notify();
    }
}

/// Train a theme on the Puzzles page, after the click that asked for it.
pub(super) fn train_theme(key: String, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        if let Some(page) = kchess_ui_nav::shell::view::<PuzzlesPage>(cx) {
            page.update(cx, |page, cx| page.train_theme(&key, window, cx));
        }
    });
}

/// Which reply a host call settles: a load, or Lichess's answer to a result.
#[derive(Clone, Copy)]
pub(super) enum Settle {
    Load,
    Report,
}

impl Settle {
    fn apply(
        self,
        session: &mut PuzzleSession,
        resume: Resume,
        reply: Reply,
        selection: &Selection,
    ) -> Step {
        match self {
            Settle::Load => session.load_settled(resume, reply, selection, &local_day()),
            Settle::Report => session.report_settled(resume, reply, selection),
        }
    }
}
