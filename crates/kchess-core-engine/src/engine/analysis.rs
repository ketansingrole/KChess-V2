use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::EngineContext;
use super::job::{self, Line, Place};
use super::scheduler::Priority;
use super::slot::EngineSlot;
use super::uci::truncate_for_log;
use crate::external_engine::{Analysed, AnalysedPv, ExternalEngineHost, Work};
use crate::tasks::{aborted as signal_aborted, lock};
use kchess_contracts::check::check;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::AnalysisRequest;
#[doc(hidden)]
pub use kchess_contracts::types::{AnalysisReason as Reason, AnalysisUpdate, EngineLine};
use kchess_domain::training::uci_info::parse_info;
use kchess_domain::variant::Variant;

pub(crate) const DEPTH_LIMIT: u32 = 26;
pub(crate) const TIME_LIMIT_MS: u64 = 60_000;
const IDLE: Duration = Duration::from_secs(120);
const EMIT_EVERY: Duration = Duration::from_millis(120);

#[derive(Clone)]
pub struct Remote {
    pub host: Arc<dyn ExternalEngineHost>,
    pub id: String,
    pub client_secret: String,
    pub max_threads: u32,
    pub max_hash: u32,
}

const REMOTE_INFINITE_DEPTH: u32 = 99;
const REMOTE_HASH: u32 = 256;

#[doc(hidden)]
pub type AnalysisSink = Arc<dyn Fn(AnalysisUpdate) + Send + Sync>;

#[derive(Default)]
struct State {
    current: Option<Current>,
    next_id: u64,
    newest_client: u64,
    line: Line,
}

struct Current {
    id: u64,
    client: Option<u64>,
    token: CancellationToken,
}

struct Shared {
    ctx: EngineContext,
    state: Mutex<State>,
    engine: Arc<EngineSlot>,
}

#[derive(Clone)]
pub(crate) struct AnalysisEngine {
    shared: Arc<Shared>,
}

#[derive(Clone)]
pub struct Analysis {
    ctx: EngineContext,
    engines: Arc<Mutex<BTreeMap<u64, AnalysisEngine>>>,
    admission: Arc<Mutex<()>>,
}

impl Analysis {
    pub fn new(ctx: EngineContext) -> Analysis {
        Analysis {
            ctx,
            engines: Arc::new(Mutex::new(BTreeMap::new())),
            admission: Arc::new(Mutex::new(())),
        }
    }

    fn mine(&self) -> AnalysisEngine {
        let connection = crate::connection::current_or_app();
        lock(&self.engines)
            .entry(connection)
            .or_insert_with(|| AnalysisEngine::new(self.ctx.clone()))
            .clone()
    }

    fn all(&self) -> Vec<AnalysisEngine> {
        lock(&self.engines).values().cloned().collect()
    }

    fn interrupt_others(&self) {
        let connection = crate::connection::current_or_app();
        let others: Vec<AnalysisEngine> = lock(&self.engines)
            .iter()
            .filter(|(id, _)| **id != connection)
            .map(|(_, engine)| engine.clone())
            .collect();
        for engine in others {
            engine.stop_analysis(false);
        }
    }

    #[doc(hidden)]
    pub fn start_analysis(&self, raw: Value, configured: &str, send: AnalysisSink) -> Result<u64> {
        let request = check::<AnalysisRequest>(raw)
            .map_err(|cause| CoreError::new(kchess_contracts::said::Said::data(cause)))?;
        let (engine, pending) = self.admit(request)?;
        Ok(engine.start_pending(pending, configured.to_string(), send, None))
    }

    fn admit(&self, request: AnalysisRequest) -> Result<(AnalysisEngine, PendingAnalysis)> {
        let _admission = lock(&self.admission);
        let engine = self.mine();
        let pending = engine.reserve(request)?;
        self.interrupt_others();
        Ok((engine, pending))
    }

    pub async fn start_analysis_with_settings(
        &self,
        request: AnalysisRequest,
        configured: impl Future<Output = Result<String>>,
        send: AnalysisSink,
        remote: Option<Remote>,
    ) -> Result<u64> {
        let (engine, pending) = self.admit(request)?;
        engine
            .start_reserved(pending, configured, send, remote)
            .await
    }

    pub fn analysis_running(&self) -> bool {
        self.all().iter().any(AnalysisEngine::analysis_running)
    }

    pub fn stop_analysis(&self, kill: bool) {
        for engine in self.all() {
            engine.stop_analysis(kill);
        }
    }

    pub async fn settled(&self) {
        for engine in self.all() {
            engine.settled().await;
        }
    }

    pub fn stop_mine(&self, kill: bool, client: Option<u64>) {
        self.mine().stop_client(kill, client);
    }

    pub fn forget(&self, connection: u64) {
        let engine = lock(&self.engines).remove(&connection);
        if let Some(engine) = engine {
            engine.stop_analysis(true);
        }
    }
}

struct Session {
    id: u64,
    fen: String,
    context: String,
    client_id: Option<i64>,
    sink: AnalysisSink,
    progress: Mutex<Progress>,
}

#[derive(Default)]
struct Progress {
    lines: BTreeMap<u32, EngineLine>,
    nps: Option<f64>,
    last_emit: Option<Instant>,
    engine: String,
}

impl Session {
    fn snapshot(
        &self,
        reason: Option<Reason>,
        error: Option<kchess_contracts::said::Said>,
    ) -> AnalysisUpdate {
        let progress = lock(&self.progress);
        let lines: Vec<EngineLine> = progress.lines.values().cloned().collect();
        AnalysisUpdate {
            id: self.id,
            fen: self.fen.clone(),
            depth: lines.first().map_or(0.0, |line| line.depth),
            nps: progress.nps,
            lines,
            done: reason.is_some(),
            context: self.context.clone(),
            client_id: self.client_id,
            reason,
            engine: progress.engine.clone(),
            error,
        }
    }

    fn emit(&self, reason: Option<Reason>, error: Option<kchess_contracts::said::Said>) {
        let update = self.snapshot(reason, error);
        (self.sink)(update);
    }

    fn on_info(&self, text: &str, white_to_move: bool, wanted: u32, token: &CancellationToken) {
        if token.is_cancelled() {
            return;
        }
        let Some(parsed) = parse_info(text, white_to_move) else {
            return;
        };
        let Some(rank) = requested_rank(parsed.line.rank, wanted) else {
            return;
        };
        let due = {
            let mut progress = lock(&self.progress);
            progress.lines.insert(
                rank,
                EngineLine {
                    rank,
                    depth: parsed.line.depth,
                    cp: parsed.line.cp,
                    mate: parsed.line.mate,
                    pv: parsed.line.pv,
                },
            );
            if let Some(nps) = parsed.nps {
                progress.nps = Some(nps);
            }
            let due = progress
                .last_emit
                .is_none_or(|last| last.elapsed() >= EMIT_EVERY);
            if due {
                progress.last_emit = Some(Instant::now());
            }
            due
        };
        if due {
            self.emit(None, None);
        }
    }
}

fn requested_rank(multipv: f64, wanted: u32) -> Option<u32> {
    let written_as_number = multipv.is_finite();
    (written_as_number && multipv <= f64::from(wanted)).then_some(multipv as u32)
}

struct Finish {
    shared: Arc<Shared>,
    id: u64,
}

struct PendingAnalysis {
    request: AnalysisRequest,
    id: u64,
    token: CancellationToken,
    place: Place,
    finish: Finish,
}

impl Drop for Finish {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        if state
            .current
            .as_ref()
            .is_some_and(|current| current.id == self.id)
        {
            state.current = None;
            self.shared.engine.release();
        }
    }
}

impl AnalysisEngine {
    pub(crate) fn new(ctx: EngineContext) -> AnalysisEngine {
        AnalysisEngine {
            shared: Arc::new(Shared {
                engine: EngineSlot::new(ctx.clone(), IDLE),
                ctx,
                state: Mutex::new(State::default()),
            }),
        }
    }

    async fn start_reserved(
        &self,
        mut pending: PendingAnalysis,
        configured: impl Future<Output = Result<String>>,
        send: AnalysisSink,
        remote: Option<Remote>,
    ) -> Result<u64> {
        pending.place.turn().await;
        let configured = job::configured(&pending.token, configured).await?;
        Ok(self.start_pending(pending, configured, send, remote))
    }

    fn reserve(&self, request: AnalysisRequest) -> Result<PendingAnalysis> {
        let (id, token, place) = {
            let mut state = lock(&self.shared.state);
            if let Some(client) = request.client_id {
                if client <= state.newest_client {
                    return Err(signal_aborted());
                }
                state.newest_client = client;
            }
            state.next_id += 1;
            let id = state.next_id;
            if let Some(running) = &state.current {
                running.token.cancel();
            }
            let token = CancellationToken::new();
            state.current = Some(Current {
                id,
                client: request.client_id,
                token: token.clone(),
            });
            self.shared.engine.keep();
            (id, token, state.line.join())
        };
        Ok(PendingAnalysis {
            request,
            id,
            token,
            place,
            finish: Finish {
                shared: Arc::clone(&self.shared),
                id,
            },
        })
    }

    fn start_pending(
        &self,
        pending: PendingAnalysis,
        configured: String,
        send: AnalysisSink,
        remote: Option<Remote>,
    ) -> u64 {
        let PendingAnalysis {
            request,
            id,
            token,
            place,
            finish,
        } = pending;
        let shared = Arc::clone(&self.shared);
        crate::tasks::spawn(async move {
            let mut place = place;
            let _finish = finish;
            place.turn().await;
            let root = request
                .root_fen
                .clone()
                .unwrap_or_else(|| request.fen.clone());
            let moves = request.moves.clone().unwrap_or_default();
            let context = kchess_domain::records::context::analysis_context(&root, &moves);
            let session = Arc::new(Session {
                id,
                fen: request.fen.clone(),
                context,
                client_id: request.client_id.map(|id| id as i64),
                sink: send,
                progress: Mutex::new(Progress::default()),
            });
            let outcome = match &remote {
                Some(remote) => {
                    analyse_remote(&session, &request, &root, &moves, remote, &token).await
                }
                None => {
                    analyse(
                        &shared,
                        &session,
                        &request,
                        &root,
                        &moves,
                        &configured,
                        &token,
                    )
                    .await
                }
            };
            if let Err(cause) = outcome {
                let context = format!(
                    "fen={} client={}",
                    truncate_for_log(&request.fen, 60),
                    truncate_for_log(
                        &request
                            .client_id
                            .map_or("none".to_string(), |id| id.to_string()),
                        40
                    ),
                );
                let labels = ("Analysis interrupted", "Analysis failed");
                if job::interrupted(
                    &*shared.ctx.host,
                    "analysis",
                    labels,
                    &context,
                    &cause,
                    &token,
                ) {
                    session.emit(Some(Reason::Interrupted), None);
                } else {
                    session.emit(Some(Reason::Failed), Some(cause.said));
                }
            }
        });
        id
    }

    pub(crate) fn analysis_running(&self) -> bool {
        lock(&self.shared.state).current.is_some()
    }

    pub(crate) fn stop_analysis(&self, kill: bool) {
        self.stop_client(kill, None);
    }

    pub(crate) fn stop_client(&self, kill: bool, client: Option<u64>) {
        let mut state = lock(&self.shared.state);
        if let Some(client) = client {
            let newer = state
                .current
                .as_ref()
                .and_then(|current| current.client)
                .is_some_and(|running| running > client);
            if newer {
                return;
            }
            state.newest_client = state.newest_client.max(client);
        }
        if let Some(current) = &state.current {
            current.token.cancel();
        }
        if kill {
            self.shared.engine.close();
        }
    }

    pub(crate) async fn settled(&self) {
        let mut place = lock(&self.shared.state).line.join();
        place.turn().await;
    }
}

async fn analyse(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    request: &AnalysisRequest,
    root: &str,
    moves: &[String],
    configured: &str,
    token: &CancellationToken,
) -> Result<()> {
    if token.is_cancelled() {
        return Err(signal_aborted());
    }
    let fairy = request.variant.and_then(Variant::fairy_name);
    let located = shared.engine.locate(configured, fairy.is_some()).await;
    if token.is_cancelled() {
        return Err(signal_aborted());
    }
    let located = located?;
    lock(&session.progress).engine = located.key.clone();
    let target = shared.engine.open(&located, || token.is_cancelled())?.uci;
    let white_to_move = kchess_domain::rules::fen_turn(&request.fen).is_white();
    shared
        .ctx
        .lease(Priority::Analysis, token, async {
            target.ready().await?;
            if token.is_cancelled() {
                return Err(signal_aborted());
            }
            let threads = shared.ctx.scheduler.search_threads().to_string();
            let lines = request.lines.to_string();
            let options = [
                ("Threads", threads.as_str()),
                ("Hash", "128"),
                ("MultiPV", lines.as_str()),
                job::rules_option(fairy),
            ];
            target.ensure_options(&options).await?;
            if token.is_cancelled() {
                return Err(signal_aborted());
            }
            target.write(&job::position_command(Some(root), moves))?;
            let (command, timeout) = if request.infinite == Some(true) {
                ("go infinite".to_string(), None)
            } else {
                (
                    format!("go depth {DEPTH_LIMIT} movetime {TIME_LIMIT_MS}"),
                    Some(Duration::from_millis(TIME_LIMIT_MS + 10_000)),
                )
            };
            let listener = Arc::clone(session);
            let listener_token = token.clone();
            let wanted = request.lines;
            target
                .search(
                    &command,
                    move |line: &str| {
                        listener.on_info(line, white_to_move, wanted, &listener_token);
                    },
                    timeout,
                    Some(token),
                )
                .await?;
            session.emit(Some(Reason::Completed), None);
            Ok(())
        })
        .await
}

async fn analyse_remote(
    session: &Arc<Session>,
    request: &AnalysisRequest,
    root: &str,
    moves: &[String],
    remote: &Remote,
    token: &CancellationToken,
) -> Result<()> {
    if token.is_cancelled() {
        return Err(signal_aborted());
    }
    lock(&session.progress).engine = format!("lichess:{}", remote.id);
    let white_to_move = kchess_domain::rules::fen_turn(&request.fen).is_white();
    let depth = if request.infinite == Some(true) {
        REMOTE_INFINITE_DEPTH
    } else {
        DEPTH_LIMIT
    };
    let work = Work {
        session_id: format!("kchess-{}", session.id),
        threads: remote.max_threads.max(1),
        hash: remote.max_hash.clamp(1, REMOTE_HASH),
        multi_pv: request.lines.clamp(1, 5),
        variant: request
            .variant
            .and_then(Variant::fairy_name)
            .unwrap_or("chess")
            .to_string(),
        initial_fen: root.to_string(),
        moves: moves.to_vec(),
        depth: Some(depth),
        ..Work::default()
    };
    let wanted = request.lines;
    remote
        .host
        .analyse(
            &remote.id,
            &remote.client_secret,
            &work,
            token,
            &mut |report: Analysed| {
                for (index, pv) in report.pvs.iter().enumerate() {
                    let line = info_line(&report, index, pv, white_to_move);
                    session.on_info(&line, white_to_move, wanted, token);
                }
            },
        )
        .await?;
    if token.is_cancelled() {
        return Err(signal_aborted());
    }
    session.emit(Some(Reason::Completed), None);
    Ok(())
}

fn info_line(report: &Analysed, index: usize, pv: &AnalysedPv, white_to_move: bool) -> String {
    let mover = |value: i64| if white_to_move { value } else { -value };
    let score = match (pv.mate, pv.cp) {
        (Some(mate), _) => format!("mate {}", mover(mate)),
        (None, Some(cp)) => format!("cp {}", mover(cp)),
        (None, None) => "cp 0".to_string(),
    };
    let nps = (report.nodes * 1000).checked_div(report.time).unwrap_or(0);
    format!(
        "info depth {} multipv {} score {score} nodes {} nps {nps} time {} pv {}",
        if pv.depth > 0 { pv.depth } else { report.depth },
        index + 1,
        report.nodes,
        report.time,
        pv.moves.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registered_engines_report_reads_as_lines() {
        let report = Analysed {
            time: 1000,
            depth: 20,
            nodes: 2_000_000,
            pvs: vec![
                AnalysedPv {
                    depth: 20,
                    cp: Some(35),
                    mate: None,
                    moves: vec!["e7e5".into(), "g1f3".into()],
                },
                AnalysedPv {
                    depth: 20,
                    cp: None,
                    mate: Some(-3),
                    moves: vec!["f7f6".into()],
                },
            ],
        };
        let black = |index: usize| {
            parse_info(&info_line(&report, index, &report.pvs[index], false), false)
                .expect("a line")
                .line
        };
        let first = black(0);
        assert_eq!((first.rank, first.depth, first.cp), (1.0, 20.0, Some(35.0)));
        assert_eq!(first.pv, vec!["e7e5", "g1f3"]);
        let second = black(1);
        assert_eq!((second.rank, second.mate), (2.0, Some(-3.0)));
    }
}
