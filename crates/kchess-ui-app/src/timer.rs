//! Work a view repeats while it lives: a running clock's redraw, a poll, a periodic check.

use std::time::Duration;

use gpui_kit::{Context, Task};

/// How often a running clock is looked at: a face shows tenths in its last ten seconds. A tick
/// redraws only what changed (`game::surface::Faces`), so every clock in the app uses it.
pub const TICK: Duration = Duration::from_millis(100);

/// Run `tick` every `period` while the view lives and `tick` says to go on; dropping the task
/// stops it.
pub fn every<V: 'static>(
    period: Duration,
    cx: &mut Context<V>,
    mut tick: impl FnMut(&mut V, &mut Context<V>) -> bool + 'static,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(period).await;
            match this.update(cx, |this, cx| tick(this, cx)) {
                Ok(true) => {}
                Ok(false) | Err(_) => break,
            }
        }
    })
}

/// `every`, for a view that only redraws: each period it is drawn again.
pub fn redraw_every<V: 'static>(period: Duration, cx: &mut Context<V>) -> Task<()> {
    every(period, cx, |_, cx| {
        cx.notify();
        true
    })
}

pub fn after<V: 'static>(
    delay: Duration,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, &mut Context<V>) + 'static,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(delay).await;
        this.update(cx, then).ok();
    })
}

#[derive(Default)]
pub struct Debounce(Option<Task<()>>);

impl Debounce {
    pub fn restart<V: 'static>(
        &mut self,
        delay: Duration,
        cx: &mut Context<V>,
        then: impl FnOnce(&mut V, &mut Context<V>) + 'static,
    ) {
        self.0 = Some(after(delay, cx, then));
    }

    pub fn cancel(&mut self) {
        self.0 = None;
    }

    pub fn is_pending(&self) -> bool {
        self.0.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AppContext as _, TestAppContext};

    #[derive(Default)]
    struct Counted {
        fired: Vec<u32>,
        debounce: Debounce,
    }

    #[gpui_kit::test]
    fn a_restarted_debounce_runs_once_after_the_last_start(cx: &mut TestAppContext) {
        let counted = cx.new(|_| Counted::default());
        for value in 1..=3 {
            counted.update(cx, |counted, cx| {
                let mut debounce = std::mem::take(&mut counted.debounce);
                debounce.restart(Duration::from_millis(100), cx, move |counted, _| {
                    counted.fired.push(value);
                });
                counted.debounce = debounce;
            });
            cx.executor().advance_clock(Duration::from_millis(50));
        }
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        counted.read_with(cx, |counted, _| assert_eq!(counted.fired, [3]));
    }

    #[gpui_kit::test]
    fn a_cancelled_debounce_never_runs(cx: &mut TestAppContext) {
        let counted = cx.new(|_| Counted::default());
        counted.update(cx, |counted, cx| {
            let mut debounce = Debounce::default();
            debounce.restart(Duration::from_millis(100), cx, |counted, _| {
                counted.fired.push(1);
            });
            assert!(debounce.is_pending());
            debounce.cancel();
            counted.debounce = debounce;
        });
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        counted.read_with(cx, |counted, _| assert!(counted.fired.is_empty()));
    }
}
