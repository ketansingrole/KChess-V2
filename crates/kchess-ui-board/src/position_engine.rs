use kchess_contracts::calls;
use kchess_contracts::types::{AnalysisRequest, AnalysisRequestFields, AnalysisUpdate, EngineLine};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::*;
use kchess_contracts::{CoreError, Level};

use crate::core::AppCore;
use crate::game::tree::analysis_context;

static NEXT_CLIENT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn next_client() -> u64 {
    let now = crate::dates::now_millis().max(0) as u64;
    let _ = NEXT_CLIENT.compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed);
    NEXT_CLIENT.fetch_add(1, Ordering::Relaxed) + 1
}

fn context_of(request: &AnalysisRequestFields) -> String {
    let root = request.root_fen.as_deref().unwrap_or(&request.fen);
    analysis_context(root, request.moves.as_deref().unwrap_or_default())
}

pub(crate) fn stop_analysis(
    client: Option<u64>,
    release: bool,
    source: &'static str,
    cx: &mut App,
) -> Task<()> {
    let Some(client) = client else {
        return Task::ready(());
    };
    let stop = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::StopAnalysis {
            kill: release.then_some(true),
            client: Some(kchess_contracts::check::Bounded::new(client)?),
        })
    }));
    cx.background_executor().spawn(async move {
        if let Err(cause) = stop.await {
            crate::log::write(
                Level::Warn,
                source,
                &format!("stopping analysis failed: {}", cause.message),
            );
        }
    })
}

pub(crate) fn start_error(cause: CoreError) -> Option<kchess_contracts::said::Said> {
    (!cause.aborted).then_some(cause.said)
}

#[derive(Default)]
pub struct PositionEngine {
    wanted: Option<AnalysisRequestFields>,
    context: String,
    client_id: u64,
    started: Option<u64>,
    latest_id: u64,
    pub update: Option<AnalysisUpdate>,
    pub error: Option<kchess_contracts::said::Said>,
    pub busy: bool,
    _start: Option<Task<()>>,
}

impl PositionEngine {
    pub fn search<V: 'static>(
        &mut self,
        request: Option<AnalysisRequestFields>,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        if request == self.wanted {
            return;
        }
        self.restart(request, engine, cx);
    }

    pub fn retry<V: 'static>(
        &mut self,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        self.restart(self.wanted.clone(), engine, cx);
    }

    pub fn restart<V: 'static>(
        &mut self,
        request: Option<AnalysisRequestFields>,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        let Some(mut request) = request else {
            self.stop(false, cx);
            return;
        };
        let id = self.forget(Some(&request));
        request.client_id = Some(id);
        self.started = Some(id);
        let core = cx.global::<AppCore>().clone();
        self._start = Some(cx.spawn(async move |this, cx| {
            let start = core.request(calls::build(|| {
                Ok(calls::StartAnalysis {
                    request: AnalysisRequest::new(request)?,
                })
            }));
            let Err(cause) = start.await else {
                return;
            };
            this.update(cx, |owner, cx| {
                let engine = engine(owner);
                if engine.client_id != id {
                    return;
                }
                engine.busy = false;
                cx.notify();
                let Some(error) = start_error(cause) else {
                    return;
                };
                crate::log::write(
                    Level::Warn,
                    "position-engine",
                    &format!("starting analysis failed: {error}"),
                );
                engine.error = Some(error);
            })
            .ok();
        }));
    }

    pub fn stop<V: 'static>(&mut self, release: bool, cx: &mut Context<V>) {
        self.forget(None);
        self._start = None;
        stop_analysis(self.started, release, "position-engine", cx).detach();
    }

    fn forget(&mut self, request: Option<&AnalysisRequestFields>) -> u64 {
        let id = next_client();
        self.client_id = id;
        self.latest_id = 0;
        self.context = request.map(context_of).unwrap_or_default();
        self.wanted = request.cloned();
        self.update = None;
        self.error = None;
        self.busy = request.is_some();
        id
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn started(&self) -> Option<u64> {
        self.started
    }

    pub fn receive(&mut self, update: &AnalysisUpdate) -> bool {
        let Some(wanted) = &self.wanted else {
            return false;
        };
        if update.client_id != i64::try_from(self.client_id).ok()
            || wanted.fen != update.fen
            || update.context != self.context
            || update.id < self.latest_id
        {
            return false;
        }
        self.latest_id = update.id;
        self.error.clone_from(&update.error);
        self.update = self.error.is_none().then(|| update.clone());
        self.busy = !update.done;
        true
    }

    pub fn best(&self) -> Option<&EngineLine> {
        self.update.as_ref()?.lines.first()
    }

    pub fn lines(&self) -> &[EngineLine] {
        self.update
            .as_ref()
            .map_or(&[], |update| update.lines.as_slice())
    }
}

const LOOK_START: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct EngineLook {
    ends: Option<Task<()>>,
    reported: bool,
    long: Duration,
}

impl EngineLook {
    pub fn start<V: 'static>(
        &mut self,
        long: Duration,
        done: fn(&mut V, &mut Context<V>),
        cx: &mut Context<V>,
    ) {
        self.long = long;
        self.reported = false;
        self.ends = Some(Self::end_after(LOOK_START, done, cx));
    }

    pub fn reported<V: 'static>(&mut self, done: fn(&mut V, &mut Context<V>), cx: &mut Context<V>) {
        if self.ends.is_some() && !self.reported {
            self.reported = true;
            self.ends = Some(Self::end_after(self.long, done, cx));
        }
    }

    pub fn clear(&mut self) {
        self.ends = None;
        self.reported = false;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn running(&self) -> bool {
        self.ends.is_some()
    }

    fn end_after<V: 'static>(
        after: Duration,
        done: fn(&mut V, &mut Context<V>),
        cx: &mut Context<V>,
    ) -> Task<()> {
        kchess_ui_app::timer::after(after, cx, done)
    }
}
