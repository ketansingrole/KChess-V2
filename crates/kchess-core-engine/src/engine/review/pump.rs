//! The queue's worker: one pump at a time works through it, and the status the host hears.

use std::sync::{Arc, Weak};

use super::background::{background_block, next_background_job};
use super::run::run;
use super::{Pause, RECHECK_MS, ReviewHost, ReviewStatus, Shared, State};
use crate::engine::{after, replace_timer};
use crate::host::Level;
use crate::tasks::lock;
use kchess_contracts::error::Result;

pub(super) fn host_of(s: &Shared) -> Option<Arc<dyn ReviewHost>> {
    lock(&s.state).host.clone()
}

pub(super) fn set_paused(s: &Shared, pause: Option<Pause>) {
    lock(&s.state).paused = pause;
}

pub(super) fn review_status_of(s: &Shared) -> ReviewStatus {
    let state = lock(&s.state);
    ReviewStatus {
        current: state.progress.clone(),
        waiting: state.asked.len() + state.waiting_background,
        paused: state.paused,
        failed: state.failed.clone(),
        cancelled: state.cancelled.clone(),
    }
}

/// The host hears of the status outside the state lock.
pub(super) fn send_status(s: &Shared) {
    let Some(host) = host_of(s) else { return };
    host.status(review_status_of(s));
}

/// Starts a pump on the runtime, if there is one.
pub(super) fn kick(s: &Arc<Shared>) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    crate::tasks::spawn_on(&runtime, pump(Arc::clone(s)));
}

/// Looks again for work after `ms`.
pub(super) fn schedule_recheck(s: &Arc<Shared>, ms: u64) {
    let weak: Weak<Shared> = Arc::downgrade(s);
    let timer = after(ms, move || {
        if let Some(shared) = weak.upgrade() {
            kick(&shared);
        }
    });
    replace_timer(&mut lock(&s.state).recheck, timer);
}

/// Under the state lock: stops the search and closes the engine.
pub(super) fn close_engine_locked(s: &Shared, state: &State) {
    if let Some((_, token)) = &state.search {
        token.cancel();
    }
    s.engine.close();
}

pub(super) fn close_engine(s: &Shared) {
    close_engine_locked(s, &lock(&s.state));
}

pub(super) fn host_log(s: &Shared, level: Level, message: &str) {
    s.ctx.host.log(level, "review", message);
}

/// Works through the queue while nothing else needs the computer. Only one pump runs.
pub(super) async fn pump(s: Arc<Shared>) {
    {
        let mut state = lock(&s.state);
        if state.pumping || state.host.is_none() {
            return;
        }
        state.pumping = true;
        s.idle_tx.send_replace(false);
    }
    // A failed or panicking pass still ends as a pass: `pumping` and `idle` must be reset, or no
    // review runs again and quitting waits on `idle` forever. It looks again later, since the
    // timer that started it has fired and nothing else may.
    let (idle, failure) = match crate::tasks::caught(pump_loop(&s)).await {
        Ok(Ok(idle)) => (idle, None),
        Ok(Err(cause)) => (false, Some(cause.to_string())),
        Err(_) => (false, Some("a review step panicked".to_string())),
    };
    if let Some(cause) = failure {
        host_log(&s, Level::Warn, &format!("Review queue failed: {cause}"));
        schedule_recheck(&s, RECHECK_MS);
    }
    {
        let mut state = lock(&s.state);
        state.pumping = false;
        state.progress = None;
        // Only a pass runs reviews: one that failed or panicked mid-review left its job named
        // as running, and every later request for that game joined the dead job instead.
        state.running = None;
        state.search = None;
        s.idle_tx.send_replace(true);
    }
    send_status(&s);
    let (arm_idle, asked) = {
        let state = lock(&s.state);
        after_pass(
            state.host.is_some(),
            state.running.is_some(),
            !state.asked.is_empty(),
        )
    };
    // A review asked for while this pass was deciding it had nothing to do found it still
    // pumping and left the work to it: it would otherwise wait for the next recheck. Only then:
    // a paused pass leaves its queue for its recheck, or it would start again at once, forever.
    if idle && asked {
        kick(&s);
    }
    if arm_idle {
        s.engine.release();
    }
}

/// After a pass, with the queue still set up (`present`): whether the engine's idle countdown
/// starts (nothing runs or is asked for), and whether reviews are asked for.
pub(super) fn after_pass(present: bool, running: bool, asked: bool) -> (bool, bool) {
    (present && !running && !asked, present && asked)
}

/// Works through the queue; whether it ended because it found nothing to do. A pass that ends
/// paused (a live game, the setting, battery) has scheduled its own recheck instead.
pub(super) async fn pump_loop(s: &Arc<Shared>) -> Result<bool> {
    loop {
        let Some(host) = host_of(s) else {
            break;
        };
        if host.busy() == Some(Pause::Online) {
            set_paused(s, Some(Pause::Online));
            send_status(s);
            schedule_recheck(s, RECHECK_MS);
            break;
        }
        let queued = {
            let mut state = lock(&s.state);
            if state.asked.is_empty() {
                None
            } else {
                Some(state.asked.remove(0))
            }
        };
        let job = match queued {
            Some(job) => job,
            None => {
                let blocked = background_block(s).await?;
                if host_of(s).is_none() {
                    break;
                }
                if let Some(pause) = blocked {
                    set_paused(s, Some(pause));
                    send_status(s);
                    schedule_recheck(s, RECHECK_MS);
                    break;
                }
                let next = next_background_job(s).await?;
                if host_of(s).is_none() {
                    break;
                }
                match next {
                    Some(job) => job,
                    None => {
                        send_status(s);
                        schedule_recheck(s, 5 * 60_000);
                        return Ok(true);
                    }
                }
            }
        };
        set_paused(s, None);
        run(s, job).await;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_idles_only_when_nothing_runs_or_is_asked_for() {
        for (present, running, asked, expected) in [
            (true, false, false, (true, false)),
            (true, false, true, (false, true)),
            (true, true, false, (false, false)),
            (false, false, false, (false, false)),
            (false, false, true, (false, false)),
        ] {
            assert_eq!(
                after_pass(present, running, asked),
                expected,
                "{present} {running} {asked}"
            );
        }
    }
}
