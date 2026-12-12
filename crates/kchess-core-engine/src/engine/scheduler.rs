use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::uci::search_cancelled;
use crate::tasks::{aborted as signal_aborted, lock};
use kchess_contracts::error::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[doc(hidden)]
pub enum Priority {
    Review,
    Analysis,
    Computer,
}

#[doc(hidden)]
pub trait Power: Send + Sync {
    fn on_battery(&self) -> bool;
    fn refresh(&self) {}
}

impl<F: Fn() -> bool + Send + Sync> Power for F {
    fn on_battery(&self) -> bool {
        self()
    }
}

struct Shared {
    budget: usize,
    power: Box<dyn Power>,
    state: Mutex<State>,
    next_id: AtomicU64,
}

#[derive(Default)]
struct State {
    active: Option<Active>,
    waiting: Vec<Waiting>,
}

impl State {
    fn end_active(&mut self, id: u64) {
        if self.active.as_ref().is_some_and(|active| active.id == id) {
            self.active = None;
        }
    }
}

struct Active {
    id: u64,
    priority: Priority,
    stop: CancellationToken,
}

struct Waiting {
    id: u64,
    priority: Priority,
    stop: CancellationToken,
    grant: oneshot::Sender<Lease>,
}

pub fn default_budget(cpus: usize) -> usize {
    cpus.saturating_sub(1).clamp(1, 4)
}

#[derive(Clone)]
pub struct Scheduler {
    shared: Arc<Shared>,
}

impl Scheduler {
    pub fn new(power: impl Power + 'static) -> Scheduler {
        let cpus = kchess_host::env::cores();
        Scheduler::with_budget(default_budget(cpus), power)
    }

    pub fn with_budget(budget: usize, power: impl Power + 'static) -> Scheduler {
        Scheduler {
            shared: Arc::new(Shared {
                budget: budget.max(1),
                power: Box::new(power),
                state: Mutex::new(State::default()),
                next_id: AtomicU64::new(1),
            }),
        }
    }

    pub(crate) fn on_battery(&self) -> bool {
        self.shared.power.on_battery()
    }

    pub(crate) fn search_threads(&self) -> usize {
        if self.shared.power.on_battery() {
            self.shared.budget.min(2)
        } else {
            self.shared.budget
        }
    }

    #[doc(hidden)]
    pub async fn acquire(&self, priority: Priority, token: &CancellationToken) -> Result<Lease> {
        if token.is_cancelled() {
            return Err(search_cancelled());
        }
        self.shared.power.refresh();
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let (grant, mut granted) = oneshot::channel();
        let preempt = {
            let mut state = lock(&self.shared.state);
            state.waiting.push(Waiting {
                id,
                priority,
                stop: token.clone(),
                grant,
            });
            match &state.active {
                Some(active) if priority > active.priority => Some(active.stop.clone()),
                _ => None,
            }
        };
        if let Some(stop) = preempt {
            stop.cancel();
        }
        Shared::pump(&self.shared);
        let _queued = Queued {
            shared: &self.shared,
            id,
        };
        tokio::select! {
            biased;
            lease = &mut granted => lease.map_err(|_| search_cancelled()),
            () = token.cancelled() => Err(search_cancelled()),
        }
    }

    #[doc(hidden)]
    pub async fn with_lease<T>(
        &self,
        priority: Priority,
        token: &CancellationToken,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let lease = self.acquire(priority, token).await?;
        if token.is_cancelled() {
            return Err(signal_aborted());
        }
        let outcome = work.await;
        drop(lease);
        outcome
    }
}

impl Shared {
    fn pump(this: &Arc<Shared>) {
        loop {
            let next = {
                let mut state = lock(&this.state);
                if state.active.is_some() || state.waiting.is_empty() {
                    return;
                }
                state.waiting.sort_by_key(|a| std::cmp::Reverse(a.priority));
                let next = state.waiting.remove(0);
                state.active = Some(Active {
                    id: next.id,
                    priority: next.priority,
                    stop: next.stop.clone(),
                });
                next
            };
            let lease = Lease {
                shared: Arc::clone(this),
                id: next.id,
                armed: true,
            };
            match next.grant.send(lease) {
                Ok(()) => return,
                Err(mut lease) => {
                    lease.armed = false;
                    lock(&this.state).end_active(next.id);
                }
            }
        }
    }
}

struct Queued<'a> {
    shared: &'a Shared,
    id: u64,
}

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        lock(&self.shared.state)
            .waiting
            .retain(|waiter| waiter.id != self.id);
    }
}

#[must_use = "dropping the lease releases the engine budget"]
pub struct Lease {
    shared: Arc<Shared>,
    id: u64,
    armed: bool,
}

impl Drop for Lease {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        lock(&self.shared.state).end_active(self.id);
        Shared::pump(&self.shared);
    }
}
