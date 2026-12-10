//! A page's requests to the core: the latest answer alone counts, the page says it is loading
//! until then, and a failure is logged as well as shown, as is an answer that the Lichess account
//! must connect again.

use std::future::Future;

use gpui_kit::*;
use kchess_contracts::types::Reply;
use kchess_contracts::{CoreError, Level};
use kchess_ui::text;

/// One request of a page's: its answer is the page's only while no later one was sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn(u64);

/// Which of a page's requests is the latest: only its answer counts. It holds the waits for the
/// latest request's answers (`hold`): the next request (`start`, `invalidate`) drops them, which
/// cancels them, so a superseded load stops rather than running on for an answer nobody reads.
#[derive(Default)]
pub struct Epoch {
    turn: u64,
    /// The waits for the latest request's answer, and for the requests that follow from it.
    work: Vec<Task<()>>,
}

impl std::fmt::Debug for Epoch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct(text::services::EPOCH.as_str())
            .field("turn", &self.turn)
            .field("held", &self.work.len())
            .finish()
    }
}

impl Epoch {
    /// A request goes out: answers to the ones before it no longer count, and their waits are
    /// dropped.
    pub fn start(&mut self) -> Turn {
        self.invalidate();
        Turn(self.turn)
    }

    /// Answers to every request so far no longer count, and their waits are dropped.
    pub fn invalidate(&mut self) {
        self.turn += 1;
        self.work.clear();
    }

    /// The latest request.
    pub fn current(&self) -> Turn {
        Turn(self.turn)
    }

    /// Whether `turn` is the latest request.
    pub fn is_current(&self, turn: Turn) -> bool {
        turn == Turn(self.turn)
    }

    /// Keep `task`, a wait for the latest request's answer (or for one that follows from it,
    /// asked under `current`), in place of detaching it: the next request drops it, which
    /// cancels it. A read the core makes with `AppCore::lookup` is then cancelled in the core
    /// too. Only for reads: a write must finish, and is detached.
    pub fn hold(&mut self, task: Task<()>) {
        self.work.retain(|held| !held.is_ready());
        self.work.push(task);
    }

    /// How many waits are held and not yet answered.
    #[cfg(any(test, feature = "test-support"))]
    pub fn held(&self) -> usize {
        self.work.iter().filter(|held| !held.is_ready()).count()
    }
}

impl std::fmt::Display for Turn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Where a page's loading of something is: whether it waits for an answer, what failed, and
/// whether Lichess answered that the account must connect again.
#[derive(Default)]
pub struct Loading {
    epoch: Epoch,
    busy: bool,
    error: Option<kchess_contracts::said::Said>,
    /// The latest answer was `Reply::NeedsReconnect`: the page offers to reconnect the account.
    reconnect: bool,
}

impl std::fmt::Debug for Loading {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct(text::services::LOADING.as_str())
            .field("epoch", &self.epoch)
            .field("busy", &self.busy)
            .field("error", &self.error)
            .field("reconnect", &self.reconnect)
            .finish_non_exhaustive()
    }
}

impl Loading {
    /// A request goes out: answers to the ones before it no longer count.
    pub fn start(&mut self) -> Turn {
        self.busy = true;
        self.error = None;
        self.reconnect = false;
        self.epoch.start()
    }

    /// Ask the core for what the page shows, the way every page loads: answers to earlier loads no
    /// longer count, and their waits are dropped (`hold`), the page is busy until this one's
    /// answer, and a failure is logged under `area` and shown (`error`). `done` receives the
    /// latest answer, a failure included, to keep or clear what the page showed; `slot` finds
    /// this `Loading` in the view again.
    pub fn load<V: 'static, T: 'static>(
        &mut self,
        cx: &mut Context<V>,
        area: &'static str,
        slot: fn(&mut V) -> &mut Loading,
        request: impl Future<Output = Result<T, CoreError>> + 'static,
        done: impl FnOnce(&mut V, Result<T, CoreError>, &mut Context<V>) + 'static,
    ) {
        self.spawn_load(cx, area, slot, Loading::settle, request, done);
    }

    /// `load` for a call made as a Lichess account: an answer that the account must connect
    /// again is recorded (`needs_reconnect`) until the next request, and `done` still hears it.
    pub fn load_reply<V: 'static, T: 'static>(
        &mut self,
        cx: &mut Context<V>,
        area: &'static str,
        slot: fn(&mut V) -> &mut Loading,
        request: impl Future<Output = Result<Reply<T>, CoreError>> + 'static,
        done: impl FnOnce(&mut V, Result<Reply<T>, CoreError>, &mut Context<V>) + 'static,
    ) {
        self.spawn_load(cx, area, slot, Loading::settle_reply, request, done);
    }

    /// `load`'s and `load_reply`'s wait: `settle` ends the loading with the answer.
    fn spawn_load<V: 'static, T: 'static>(
        &mut self,
        cx: &mut Context<V>,
        area: &'static str,
        slot: fn(&mut V) -> &mut Loading,
        settle: fn(&mut Loading, Turn, &str, &Result<T, CoreError>) -> bool,
        request: impl Future<Output = Result<T, CoreError>> + 'static,
        done: impl FnOnce(&mut V, Result<T, CoreError>, &mut Context<V>) + 'static,
    ) {
        let turn = self.start();
        let task = cx.spawn(async move |this, cx| {
            let answer = request.await;
            this.update(cx, |view, cx| {
                if settle(slot(view), turn, area, &answer) {
                    done(view, answer, cx);
                    cx.notify();
                }
            })
            .ok();
        });
        self.hold(task);
    }

    /// The answer to `turn` arrived: whether it is the latest request's, which ends the loading,
    /// and if it failed, the failure is logged under `area` and shown.
    pub fn settle<T>(&mut self, turn: Turn, area: &str, answer: &Result<T, CoreError>) -> bool {
        if !self.answered(turn) {
            return false;
        }
        if let Err(cause) = answer {
            self.failed(area, cause);
        }
        true
    }

    /// `settle` for a call made as a Lichess account: whether the account must connect again is
    /// the latest answer's to say (`needs_reconnect`).
    pub fn settle_reply<T>(
        &mut self,
        turn: Turn,
        area: &str,
        answer: &Result<Reply<T>, CoreError>,
    ) -> bool {
        if !self.settle(turn, area, answer) {
            return false;
        }
        self.reconnect = needs_reconnect(answer);
        true
    }

    /// Nothing is asked after all (no account to ask for): earlier answers no longer count, and
    /// no failure is shown.
    pub fn stop(&mut self) {
        self.epoch.invalidate();
        self.busy = false;
        self.error = None;
        self.reconnect = false;
    }

    /// Nothing is asked because what would be asked is wrong (a name that cannot be one): earlier
    /// answers no longer count, and `message` is shown as the failure.
    pub fn refuse(&mut self, message: impl Into<kchess_contracts::said::Said>) {
        self.stop();
        self.error = Some(message.into());
    }

    /// What failed is fine now (a later save worked): no failure is shown, nor a reconnect.
    pub fn clear_error(&mut self) {
        self.error = None;
        self.reconnect = false;
    }

    /// Show `message` in place of the failure's own (the logged one stays the core's).
    pub fn show_error(&mut self, message: impl Into<kchess_contracts::said::Said>) {
        self.error = Some(message.into());
    }

    /// Keep `task`, a wait for the latest request's answer or for one that follows from it
    /// (`current`), in place of detaching it: the next request drops it, which cancels it
    /// (`Epoch::hold`). Only for reads: a write must finish, and is detached.
    pub fn hold(&mut self, task: Task<()>) {
        self.epoch.hold(task);
    }

    /// How many waits are held and not yet answered.
    #[cfg(any(test, feature = "test-support"))]
    pub fn held(&self) -> usize {
        self.epoch.held()
    }

    /// The latest request, for the requests that follow from its answer (a player's games after
    /// their profile): they count only while it is still the latest.
    pub fn current(&self) -> Turn {
        self.epoch.current()
    }

    /// Whether `turn` is the latest request, without ending the loading.
    pub fn is_current(&self, turn: Turn) -> bool {
        self.epoch.is_current(turn)
    }

    /// The answer to `turn` arrived: whether it is the latest request's, which ends the loading.
    pub fn answered(&mut self, turn: Turn) -> bool {
        if !self.epoch.is_current(turn) {
            return false;
        }
        self.busy = false;
        true
    }

    /// The request failed: logged under `area`, and shown as its message.
    pub fn failed(&mut self, area: &str, cause: &CoreError) {
        crate::log::write(Level::Warn, area, &format!("{cause:#}"));
        self.error = Some(cause.said.clone());
    }

    /// A request that followed from this one's answer (or an action on what it read) answered
    /// that the account must connect again: shown as `needs_reconnect` until the next request.
    pub fn show_reconnect(&mut self) {
        self.reconnect = true;
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Whether Lichess answered that the account must connect again: the page offers to
    /// reconnect it (`widgets::reconnect_banner`).
    pub fn needs_reconnect(&self) -> bool {
        self.reconnect
    }

    pub fn error(&self) -> Option<SharedString> {
        self.error.as_ref().map(|said| text::said(said).into())
    }
}

/// A failure the page shows outside a `Loading` (an action's, a stream's): logged under `area`,
/// and its message to show.
pub fn failure(area: &str, cause: &CoreError) -> String {
    text::said(&failed(area, cause))
}

pub fn failed(area: &str, cause: &CoreError) -> kchess_contracts::said::Said {
    crate::log::write(Level::Warn, area, &format!("{cause:#}"));
    cause.said.clone()
}

/// Whether a call made as a Lichess account answered that the account must connect again, for
/// an answer read outside a `Loading` (one of several writes under way at once).
pub fn needs_reconnect<T>(answer: &Result<Reply<T>, CoreError>) -> bool {
    matches!(answer, Ok(Reply::NeedsReconnect))
}

/// Ask the core for something the page shows when it can: its answer goes to `done`, and a
/// failure is logged under `area`, the page keeping what it showed.
pub fn fetch<V: 'static, T: 'static>(
    cx: &mut Context<V>,
    area: &'static str,
    request: impl Future<Output = Result<T, CoreError>> + 'static,
    done: impl FnOnce(&mut V, T, &mut Context<V>) + 'static,
) {
    cx.spawn(async move |this, cx| match request.await {
        Ok(answer) => {
            this.update(cx, |this, cx| {
                done(this, answer, cx);
                cx.notify();
            })
            .ok();
        }
        Err(cause) => crate::log::write(Level::Warn, area, &format!("{cause:#}")),
    })
    .detach();
}
