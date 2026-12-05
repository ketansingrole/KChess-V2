//! Serving engines registered on Lichess from this computer: while on, a task waits on Lichess's
//! engine host for analysis requests to the engines registered with this profile's provider
//! secret, runs each on this computer's engine and streams the engine's output back as it searches.
//!
//! A search runs under the engine budget at the lowest priority (`Priority::Review`), so the
//! person's own analysis, games and reviews take the engine first; it is released on every path.
//! A live game of the person's stops the search at once (`interrupt`) and no request is taken
//! until it ends.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::EngineContext;
use super::job;
use super::scheduler::Priority;
use super::slot::EngineSlot;
use crate::external_engine::{Acquired, ExternalEngineHost, Work};
use crate::host::Level;
use crate::tasks::lock;
use kchess_contracts::error::{CoreError, Result};

/// How long a provider waits before asking again while the person plays a live game.
const BLOCKED_WAIT: Duration = Duration::from_secs(5);
/// The shortest wait between two polls that found nothing: a host that answers at once is not
/// asked in a busy loop.
const MIN_POLL: Duration = Duration::from_secs(2);
/// How long it waits after the engine host failed, before asking again.
const RETRY_WAIT: Duration = Duration::from_secs(15);
/// The most hash a request may take, in MiB, whatever it asks for.
pub const MAX_HASH: u32 = 1024;
/// How long an engine stays open after its last request.
const IDLE: Duration = Duration::from_secs(120);
/// The variants an engine registered from here plays, by Lichess's UCI names: standard chess
/// and Chess960 with Stockfish, the rest with the bundled Fairy-Stockfish.
pub fn variants() -> Vec<String> {
    std::iter::once("chess".to_string())
        .chain(fairy_names().map(str::to_string))
        .collect()
}

/// Fairy-Stockfish's names of the variants KChess plays with it.
fn fairy_names() -> impl Iterator<Item = &'static str> {
    kchess_domain::variant::VARIANTS
        .iter()
        .filter_map(|key| kchess_domain::variant::Variant::from_key(key)?.fairy_name())
}

/// The rules a request's variant needs: `None` for chess (Chess960 mode, as Lichess asks of every
/// engine), Fairy-Stockfish's name otherwise. An unknown variant is refused.
fn rules(variant: &str) -> Result<Option<&'static str>> {
    if variant.is_empty() || variant == "chess" {
        return Ok(None);
    }
    fairy_names()
        .find(|name| *name == variant)
        .map(Some)
        .ok_or_else(|| CoreError::new(format!("No engine here plays {variant}.")))
}

/// The engine path the settings name now, read before each request.
pub(crate) type Configured =
    Arc<dyn Fn() -> futures_util::future::BoxFuture<'static, Result<String>> + Send + Sync>;

/// What a provider needs from the core.
#[derive(Clone)]
pub struct ProviderParts {
    /// Lichess's engine host, which the requests come from and the searches go up to.
    pub host: Arc<dyn ExternalEngineHost>,
    pub configured: Configured,
    /// Whether the person is in a live game, when no engine may help.
    pub blocked: Arc<dyn Fn() -> bool + Send + Sync>,
}

struct Running {
    /// Which start this is, so a loop that ended never clears a later one.
    generation: u64,
    /// Ends the serving loop.
    serving: CancellationToken,
    /// Ends the search in progress only.
    job: Option<CancellationToken>,
}

struct Inner {
    ctx: EngineContext,
    engine: Arc<EngineSlot>,
    running: Mutex<Option<Running>>,
    generations: std::sync::atomic::AtomicU64,
}

/// The provider of one core. Cloning shares it.
#[derive(Clone)]
pub struct Provider {
    inner: Arc<Inner>,
}

impl Provider {
    pub fn new(ctx: EngineContext) -> Provider {
        Provider {
            inner: Arc::new(Inner {
                engine: EngineSlot::new(ctx.clone(), IDLE),
                ctx,
                running: Mutex::new(None),
                generations: std::sync::atomic::AtomicU64::new(0),
            }),
        }
    }

    pub fn serving(&self) -> bool {
        lock(&self.inner.running).is_some()
    }

    /// Serves the engines registered with `secret`, replacing any serving before.
    pub fn start(&self, secret: String, parts: ProviderParts) {
        let serving = CancellationToken::new();
        let generation = 1 + self
            .inner
            .generations
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if let Some(old) = lock(&self.inner.running).replace(Running {
            generation,
            serving: serving.clone(),
            job: None,
        }) {
            old.serving.cancel();
            if let Some(job) = old.job {
                job.cancel();
            }
        }
        let inner = Arc::clone(&self.inner);
        crate::tasks::spawn(async move {
            serve(&inner, &secret, &parts, &serving, generation).await;
            let mut running = lock(&inner.running);
            if running
                .as_ref()
                .is_some_and(|now| now.generation == generation)
            {
                *running = None;
            }
        });
    }

    /// Stops serving; the search in progress ends and its engine closes.
    pub fn stop(&self) {
        if let Some(running) = lock(&self.inner.running).take() {
            running.serving.cancel();
            if let Some(job) = running.job {
                job.cancel();
            }
        }
        self.inner.engine.close();
    }

    /// The engine changed in Settings: the search in progress ends and its engine closes; the
    /// next request opens the new one.
    pub fn restart_engine(&self) {
        self.interrupt();
        self.inner.engine.close();
    }

    /// A live game began: the search in progress ends; serving waits for the game to end.
    pub fn interrupt(&self) {
        if let Some(job) = lock(&self.inner.running)
            .as_ref()
            .and_then(|running| running.job.clone())
        {
            job.cancel();
        }
    }
}

impl Inner {
    fn log(&self, level: Level, message: &str) {
        self.ctx.host.log(level, "engine-provider", message);
    }

    /// The token of a new search of start `generation`, kept so `interrupt` can end it.
    fn begin_job(&self, generation: u64) -> Option<CancellationToken> {
        let mut running = lock(&self.running);
        let current = running
            .as_mut()
            .filter(|now| now.generation == generation)?;
        let job = current.serving.child_token();
        current.job = Some(job.clone());
        self.engine.keep();
        Some(job)
    }

    fn end_job(&self, generation: u64) {
        if let Some(current) = lock(&self.running)
            .as_mut()
            .filter(|now| now.generation == generation)
        {
            current.job = None;
        }
    }
}

async fn wait(duration: Duration, cancel: &CancellationToken) {
    tokio::select! {
        () = tokio::time::sleep(duration) => {}
        () = cancel.cancelled() => {}
    }
}

/// The serving loop: one request at a time, until `serving` is cancelled.
async fn serve(
    inner: &Arc<Inner>,
    secret: &str,
    parts: &ProviderParts,
    serving: &CancellationToken,
    generation: u64,
) {
    while !serving.is_cancelled() {
        if (parts.blocked)() {
            wait(BLOCKED_WAIT, serving).await;
            continue;
        }
        let asked = tokio::time::Instant::now();
        match parts.host.acquire(secret, serving).await {
            Ok(None) => {
                if let Some(left) = MIN_POLL.checked_sub(asked.elapsed()) {
                    wait(left, serving).await;
                }
            }
            Ok(Some(acquired)) => {
                let Some(job) = inner.begin_job(generation) else {
                    return;
                };
                // A live game that began during the poll found no search to interrupt: asked
                // again now that the job can be interrupted, it refuses the request.
                if (parts.blocked)() {
                    inner.log(
                        Level::Debug,
                        &format!("Request {} left during a live game", acquired.id),
                    );
                    inner.end_job(generation);
                    // `begin_job` stopped the engine's idle countdown: it starts again, or a
                    // warm engine stayed open for good.
                    inner.engine.release();
                    continue;
                }
                let id = acquired.id.clone();
                if let Err(cause) = answer(inner, parts, acquired, &job, serving).await {
                    let level = if job.is_cancelled() {
                        Level::Debug
                    } else {
                        Level::Warn
                    };
                    inner.log(level, &format!("Request {id} ended: {}", cause.message));
                }
                inner.end_job(generation);
                // On every way out, a failed start included, the engine counts down to closing
                // again: one that failed before its search stayed open for good.
                inner.engine.release();
            }
            Err(cause) => {
                if serving.is_cancelled() {
                    return;
                }
                inner.log(
                    Level::Warn,
                    &format!("Waiting for requests failed: {}", cause.message),
                );
                wait(RETRY_WAIT, serving).await;
            }
        }
    }
}

/// Runs one request's search and streams it up. Lichess closing the upload (the asker went
/// away) stops the search; the search ending ends the upload with its `bestmove`, and an
/// interrupted job (`job`) ends it without one. Only the end of `serving` aborts the upload.
async fn answer(
    inner: &Arc<Inner>,
    parts: &ProviderParts,
    acquired: Acquired,
    job: &CancellationToken,
    serving: &CancellationToken,
) -> Result<()> {
    let Acquired { id, work, .. } = acquired;
    let fairy = rules(&work.variant)?;
    let configured = (parts.configured)().await?;
    let located = inner.engine.locate(&configured, fairy.is_some()).await?;
    let target = inner.engine.open(&located, || job.is_cancelled())?.uci;
    let (lines, received) = mpsc::unbounded_channel::<String>();
    // An ended job ends the body, never the request: a request cancelled before its head was
    // written is dropped unsent, so the asker never heard the search had ended (CI, 2026-12-02:
    // `job2`'s upload lost on a loaded runner). Only the end of serving aborts it.
    let body = reqwest::Body::wrap_stream(futures_util::stream::unfold(
        (received, job.clone()),
        |(mut received, job)| async move {
            let mut line = tokio::select! {
                biased;
                () = job.cancelled() => None,
                line = received.recv() => line,
            }?;
            line.push('\n');
            Some((
                Ok::<Bytes, std::io::Error>(Bytes::from(line)),
                (received, job),
            ))
        },
    ));
    let upload = parts.host.submit(&id, body, serving);
    let search = async {
        let outcome = search(inner, &target, &work, fairy, job, lines.clone()).await;
        // The body ends with the search, which ends the upload.
        drop(lines);
        outcome
    };
    tokio::pin!(upload);
    tokio::pin!(search);
    tokio::select! {
        uploaded = &mut upload => {
            // Lichess closed the request first: nobody waits for this search any more.
            job.cancel();
            let _ = search.await;
            inner.engine.release();
            uploaded
        }
        searched = &mut search => {
            // An interrupted job's upload still waits for its turn and Lichess's answer, but not
            // for ever: serving goes on without it once the request deadline passes.
            let uploaded = if job.is_cancelled() {
                tokio::time::timeout(parts.host.request_timeout(), upload)
                    .await
                    .unwrap_or_else(|_| Err(parts.host.timed_out()))
            } else {
                upload.await
            };
            inner.engine.release();
            searched.and(uploaded)
        }
    }
}

/// The search of `work`, its `info` lines and final `bestmove` sent to `lines`.
async fn search(
    inner: &Arc<Inner>,
    target: &super::uci::UciController,
    work: &Work,
    fairy: Option<&'static str>,
    job: &CancellationToken,
    lines: mpsc::UnboundedSender<String>,
) -> Result<()> {
    inner
        .ctx
        .lease(Priority::Review, job, async {
            target.ready().await?;
            let allowed = inner.ctx.scheduler.search_threads().max(1);
            let threads = (work.threads.max(1) as usize).min(allowed).to_string();
            let hash = work.hash.clamp(1, MAX_HASH).to_string();
            let multi_pv = work.multi_pv.clamp(1, 5).to_string();
            let options = [
                ("Threads", threads.as_str()),
                ("Hash", hash.as_str()),
                ("MultiPV", multi_pv.as_str()),
                ("UCI_AnalyseMode", "true"),
                job::rules_option(fairy),
            ];
            target.ensure_options(&options).await?;
            let root = Some(work.initial_fen.as_str()).filter(|fen| !fen.is_empty());
            target.write(&job::position_command(root, &work.moves))?;
            let info = lines.clone();
            let finished = target
                .search(
                    &go_command(work),
                    move |line: &str| {
                        if line.starts_with("info ") && line.contains(" pv ") {
                            let _ = info.send(line.to_string());
                        }
                    },
                    None,
                    Some(job),
                )
                .await?;
            if finished.starts_with("bestmove") {
                let _ = lines.send(finished);
            }
            Ok(())
        })
        .await
}

/// The `go` command of a request's limit; a request with none searches for a second.
fn go_command(work: &Work) -> String {
    if let Some(movetime) = work.movetime {
        format!("go movetime {}", movetime.max(1))
    } else if let Some(depth) = work.depth {
        format!("go depth {}", depth.max(1))
    } else if let Some(nodes) = work.nodes {
        format!("go nodes {}", nodes.max(1))
    } else {
        "go movetime 1000".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_searches_to_its_own_limit() {
        let work = |movetime, depth, nodes| Work {
            movetime,
            depth,
            nodes,
            ..Work::default()
        };
        assert_eq!(go_command(&work(Some(500), None, None)), "go movetime 500");
        assert_eq!(go_command(&work(None, Some(20), None)), "go depth 20");
        assert_eq!(go_command(&work(None, None, Some(1000))), "go nodes 1000");
        assert_eq!(go_command(&work(None, None, None)), "go movetime 1000");
    }

    #[test]
    fn every_variant_here_is_served_by_its_rules() {
        let served = variants();
        assert_eq!(served[0], "chess");
        for variant in &served {
            assert!(rules(variant).is_ok(), "{variant}");
        }
        assert_eq!(rules("chess").unwrap(), None);
        assert_eq!(rules("3check").unwrap(), Some("3check"));
        assert!(rules("bughouse").is_err());
    }
}
