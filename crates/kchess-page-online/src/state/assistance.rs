//! Engine help beside a live game: held back while a game is played, looked for, or not yet
//! known to be over, and the checks for a game in progress that let it back.

use super::*;

/// Why engine help is held back now (`OnlineState::pause`), as the board and the pages know it.
pub use kchess_ui_board::live_game::Pause;

impl OnlineState {
    /// The engine may help: no live game, none still being looked for, and the core lends it.
    /// (The app's phase alone took a failed check for a game as all clear, while the core kept
    /// refusing every engine call.)
    #[doc(hidden)]
    pub fn assistance_allowed(&self) -> bool {
        matches!(self.phase, Phase::Idle | Phase::Finished)
            && self.assistance == Assistance::Allowed
    }

    /// Why engine help is held back, if it is.
    #[doc(hidden)]
    pub fn pause(&self) -> Option<Pause> {
        if self.assistance_allowed() {
            return None;
        }
        let checking = self.phase == Phase::Checking
            || self
                .model
                .online_connection
                .as_ref()
                .is_some_and(OnlineConnection::checking);
        Some(if checking {
            Pause::Checking
        } else if matches!(self.phase, Phase::Idle | Phase::Finished)
            && self.assistance == Assistance::Unverified
        {
            Pause::Unverified
        } else if matches!(self.phase, Phase::Idle | Phase::Finished)
            && self.assistance == Assistance::Arena
        {
            Pause::Arena
        } else {
            Pause::LiveGame
        })
    }

    /// Ask the core what help it lends now, unless it reports a change first.
    pub(super) fn read_assistance(&mut self, cx: &mut Context<Self>) {
        let seen = self.assistance_reports;
        let status = cx.global::<AppCore>().request(calls::AssistanceStatus {});
        cx.spawn(async move |this, cx| match status.await {
            Ok(assistance) => {
                this.update(cx, |state, cx| {
                    if state.assistance_reports == seen {
                        state.assistance = assistance;
                        cx.notify();
                    }
                })
                .ok();
            }
            Err(cause) => log(&format!("reading engine help failed: {cause:#}")),
        })
        .detach();
    }
}

/// Ask Lichess again for a game in progress after a check that failed (its Check again button):
/// the core lends engine help only once one answers.
pub(crate) fn check_again(cx: &mut App) {
    let Some(state) = cx
        .try_global::<OnlineHandle>()
        .map(|handle| handle.0.clone())
    else {
        return;
    };
    let failed = state.update(cx, |state, cx| {
        if state.pause() != Some(Pause::Unverified) {
            return false;
        }
        state.transition(Model::checking, None, cx);
        true
    });
    if failed {
        resume(state, cx);
    }
}
