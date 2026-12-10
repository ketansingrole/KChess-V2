//! A connection to the shared core (`docs/shared-core.md`), under a frontend's `CoreHandle`. It finds
//! the profile's core through `core.json`, proves itself with `core.token`, and otherwise starts
//! the core from this release's copy of the service binary (`connect_or_start`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kchess_contracts::CoreError;
use kchess_contracts::CoreEvent;
use kchess_host::config::Config;
use serde_json::Value;
use tokio::io::{ReadHalf, WriteHalf};
use tokio::sync::{mpsc, oneshot};

use crate::discovery;
use crate::protocol::{
    self, Capability, ClientSummary, Frame, RefuseReason, StartReport, read_frame, write_frame,
};
use crate::transport;

/// How long a started core has to accept its first client: a bound, not a wait, since a client
/// connects the moment the core serves. Starting copies the core into this release's folder and
/// opens the profile; on a loaded Windows PC, whose virus scanner reads the new executable first,
/// that took over 5 s, and the app said it could not open the profile while the core came up.
const START_DEADLINE: Duration = Duration::from_secs(30);
/// How long a core has to answer `hello`.
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(5);
const STOPPED: kchess_contracts::said::Said = kchess_contracts::said::THE_KCHESS_CORE_STOPPED;

/// Who this client is, for `hello`.
#[derive(Clone, Debug)]
pub struct Hello {
    /// `gpui`, `cli`, `mcp`...
    pub kind: String,
    pub capabilities: Vec<Capability>,
}

/// What reaches a client without being asked.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientEvent {
    Event(CoreEvent),
    /// The connection closed: the core stopped, or cut this client off.
    Closed,
    /// A frontend that reconnects after `Closed` reached a core again: what it had started on
    /// the old connection ended with it. The handle reports this once it has reconnected.
    Reconnected,
}

impl ClientEvent {
    /// The core event this is, if it is one.
    pub fn core(&self) -> Option<&CoreEvent> {
        match self {
            ClientEvent::Event(event) => Some(event),
            _ => None,
        }
    }
}

/// Why a client could not connect.
#[derive(Clone, Debug, PartialEq)]
pub enum ConnectError {
    /// No core runs for the profile.
    NotRunning,
    /// The core did not let this client in.
    Refused {
        reason: RefuseReason,
        message: kchess_contracts::said::Said,
        /// No other client used that core; it is closing.
        sole: bool,
        clients: Vec<ClientSummary>,
    },
    Failed(kchess_contracts::said::Said),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::NotRunning => {
                write!(
                    f,
                    "{}",
                    kchess_contracts::said::NO_KCHESS_CORE_RUNS_FOR_THIS_PROFILE
                )
            }
            ConnectError::Refused { message, .. } => write!(f, "{message}"),
            ConnectError::Failed(message) => write!(f, "{message}"),
        }
    }
}

/// Calls waiting for their answers; `None` once the connection closed, so a later call fails at
/// once instead of waiting for a reader that has gone.
/// Writes the calls queued on a connection, in order, until every handle is dropped or a write
/// fails. `writer_done` is dropped as it ends, which ends `read_frames` too.
async fn write_frames(
    mut writer: WriteHalf<transport::Stream>,
    mut queue: mpsc::UnboundedReceiver<Frame>,
    pending: Pending,
    writer_done: oneshot::Sender<()>,
) {
    let _writer_done = writer_done;
    while let Some(frame) = queue.recv().await {
        if write_frame(&mut writer, &frame).await.is_err() {
            // Nothing more reaches the core: waiting calls would never be answered.
            close(&pending);
            return;
        }
    }
    // Every handle was dropped: the core sees this client leave. A Unix socket
    // sees the shutdown at once; a Windows named pipe has no half-close and closes
    // only when the reader lets go too.
    let _ = tokio::io::AsyncWriteExt::shutdown(&mut writer).await;
}

/// Reads a connection's answers and events until it closes or `write_frames` ends: each answer
/// to the call waiting for it, each event to `events`, then `Closed`.
async fn read_frames(
    mut reader: ReadHalf<transport::Stream>,
    mut written: oneshot::Receiver<()>,
    pending: Pending,
    events: mpsc::UnboundedSender<ClientEvent>,
) {
    loop {
        let frame = tokio::select! {
            read = read_frame(&mut reader) => match read {
                Ok(Some(frame)) => frame,
                _ => break,
            },
            _ = &mut written => break,
        };
        match frame {
            Frame::Result { id, answer } => {
                let waiting = pending
                    .lock()
                    .ok()
                    .and_then(|mut p| p.as_mut().and_then(|p| p.remove(&id)));
                if let Some(waiting) = waiting {
                    let _ = waiting.send(answer.into_result());
                }
            }
            // The handshake matched the protocol, so every name is known and every
            // payload has its event's shape.
            Frame::Event { name, payload } => {
                if let Some(event) = CoreEvent::from_wire(&name, payload) {
                    let _ = events.send(ClientEvent::Event(event));
                }
            }
            _ => {}
        }
    }
    close(&pending);
    let _ = events.send(ClientEvent::Closed);
}

type Pending = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Result<Value, CoreError>>>>>>;

/// The connection closed: no call is admitted, and every waiting one fails.
fn close(pending: &Pending) {
    let waiting = pending.lock().ok().and_then(|mut pending| pending.take());
    for (_, waiting) in waiting.into_iter().flatten() {
        let _ = waiting.send(Err(CoreError::new(STOPPED)));
    }
}

/// A connection to the profile's core. Cloning shares it.
#[derive(Clone)]
pub struct Client {
    sender: mpsc::UnboundedSender<Frame>,
    pending: Pending,
    next: Arc<AtomicU64>,
    connection: u64,
    release: String,
}

impl Client {
    /// Connects to the core running for `profile`. A core that does not answer `hello` in time
    /// fails the connection.
    #[doc(hidden)]
    pub async fn connect(
        profile: &Path,
        hello: &Hello,
    ) -> Result<(Client, mpsc::UnboundedReceiver<ClientEvent>), ConnectError> {
        tokio::time::timeout(HANDSHAKE_DEADLINE, Self::handshake(profile, hello))
            .await
            .unwrap_or_else(|_| {
                Err(ConnectError::Failed(
                    kchess_contracts::said::THE_KCHESS_CORE_DID_NOT_ANSWER,
                ))
            })
    }

    async fn handshake(
        profile: &Path,
        hello: &Hello,
    ) -> Result<(Client, mpsc::UnboundedReceiver<ClientEvent>), ConnectError> {
        let profile = discovery::canonical(profile).map_err(|error| {
            ConnectError::Failed(kchess_contracts::said::the_profile_is_unavailable(
                error.to_string(),
            ))
        })?;
        let Some(info) = discovery::read_info(&profile) else {
            return Err(ConnectError::NotRunning);
        };
        let token = discovery::read_token(&profile).map_err(|_| ConnectError::NotRunning)?;
        let stream = transport::connect(Path::new(&info.socket))
            .await
            .map_err(|_| ConnectError::NotRunning)?;
        Self::over(stream, token, hello).await
    }

    /// Says `hello` with `token` on `stream`, a connection to a core already made (the socket's,
    /// or a pipe to a core served in this process), and speaks the protocol on it from then on.
    pub(crate) async fn over(
        stream: transport::Stream,
        token: String,
        hello: &Hello,
    ) -> Result<(Client, mpsc::UnboundedReceiver<ClientEvent>), ConnectError> {
        let (mut reader, mut writer) = tokio::io::split(stream);
        write_frame(
            &mut writer,
            &Frame::Hello {
                token,
                kind: hello.kind.clone(),
                release: protocol::release(),
                protocol: protocol::protocol(),
                capabilities: hello.capabilities.clone(),
            },
        )
        .await
        .map_err(|_| ConnectError::NotRunning)?;
        let (connection, release) = match read_frame(&mut reader).await {
            Ok(Some(Frame::Welcome {
                connection,
                release,
                ..
            })) => (connection, release),
            Ok(Some(Frame::Refuse {
                reason,
                message,
                said,
                sole,
                clients,
            })) => {
                return Err(ConnectError::Refused {
                    reason,
                    message: said.unwrap_or_else(|| kchess_contracts::said::Said::data(message)),
                    sole,
                    clients,
                });
            }
            _ => return Err(ConnectError::NotRunning),
        };

        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        // Unbounded: a call is queued as it is made, so calls reach the core in the order they were
        // made, and a cancel or a focus change is never lost to a full queue.
        let (sender, queue) = mpsc::unbounded_channel::<Frame>();
        // Dropped when the writer ends, which ends the reader too: the connection closes only
        // once both halves are gone.
        let (writer_done, written) = oneshot::channel::<()>();
        tokio::spawn(write_frames(
            writer,
            queue,
            Arc::clone(&pending),
            writer_done,
        ));
        let (events, received) = mpsc::unbounded_channel();
        tokio::spawn(read_frames(reader, written, Arc::clone(&pending), events));
        Ok((
            Client {
                sender,
                pending,
                next: Arc::new(AtomicU64::new(1)),
                connection,
                release,
            },
            received,
        ))
    }

    #[doc(hidden)]
    pub fn connection(&self) -> u64 {
        self.connection
    }

    #[doc(hidden)]
    pub fn release(&self) -> &str {
        &self.release
    }

    /// Runs a core method; the future resolves on any executor. The call is sent now, before
    /// the future is first polled, so the core starts calls in the order they were made.
    /// Dropped before its answer, it cancels the call: the core stops the work, not only the
    /// reply (`cancel`).
    #[doc(hidden)]
    pub fn call(
        &self,
        method: &str,
        args: Vec<Value>,
    ) -> impl std::future::Future<Output = Result<Value, CoreError>> + Send + 'static + use<> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (answer, answered) = oneshot::channel();
        // Admitted under the lock that closing drains: a call racing the close fails too.
        let admitted = self
            .pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.as_mut().map(|p| p.insert(id, answer)))
            .is_some();
        let frame = Frame::Call {
            id,
            method: method.to_string(),
            args,
        };
        let sent = admitted && self.sender.send(frame).is_ok();
        let call = Unanswered {
            id,
            sender: self.sender.clone(),
            pending: Arc::clone(&self.pending),
            sent,
        };
        async move {
            if !call.sent {
                return Err(CoreError::new(STOPPED));
            }
            let answer = answered
                .await
                .unwrap_or_else(|_| Err(CoreError::new(STOPPED)));
            drop(call);
            answer
        }
    }

    #[doc(hidden)]
    pub fn focus(&self, focused: bool) {
        let _ = self.sender.send(Frame::Focus { focused });
    }

    /// Tells the core this client has no window open: what it started stops.
    #[doc(hidden)]
    pub fn suspend(&self) {
        let _ = self.sender.send(Frame::Suspend);
    }
}

/// A call on its way. Dropped before its answer arrived (which takes it out of `pending`), it
/// forgets the call and, once sent, tells the core to cancel it.
struct Unanswered {
    id: u64,
    sender: mpsc::UnboundedSender<Frame>,
    pending: Pending,
    sent: bool,
}

impl Drop for Unanswered {
    fn drop(&mut self) {
        let waiting = self
            .pending
            .lock()
            .ok()
            .and_then(|mut pending| pending.as_mut().and_then(|p| p.remove(&self.id)));
        if self.sent && waiting.is_some() {
            let _ = self.sender.send(Frame::Cancel { id: self.id });
        }
    }
}

/// How to start the core when none runs.
#[derive(Clone, Debug)]
pub struct Start {
    /// The service binary shipped with this app.
    pub binary: PathBuf,
    /// The core's configuration; the profile is the one connected to.
    pub config: Config,
    pub runtime: Option<PathBuf>,
}

/// Connects to the profile's core, starting it when none runs (`docs/shared-core.md`, "Start"):
/// a running core is reused; else this release's copy is started; else the bundled binary is
/// copied to the runtime folder first. A core of another release used by no other client closes
/// and is replaced; one that others use is refused, and the error names them.
pub async fn connect_or_start(
    profile: &Path,
    hello: &Hello,
    start: &Start,
) -> Result<(Client, mpsc::UnboundedReceiver<ClientEvent>), ConnectError> {
    connect_or_start_within(profile, hello, start, START_DEADLINE).await
}

pub async fn connect_or_start_within(
    profile: &Path,
    hello: &Hello,
    start: &Start,
    wait: Duration,
) -> Result<(Client, mpsc::UnboundedReceiver<ClientEvent>), ConnectError> {
    let deadline = tokio::time::Instant::now() + wait;
    let mut closing = match Client::connect(profile, hello).await {
        Err(ConnectError::NotRunning) => false,
        Err(ConnectError::Refused {
            reason: RefuseReason::Version,
            sole: true,
            ..
        }) => true,
        other => return other,
    };
    loop {
        if closing {
            released(profile, deadline).await?;
        }
        let started = launch(profile, start)?;
        let report = match tokio::time::timeout_at(deadline, started).await {
            Ok(report) => report.map_err(|_| ConnectError::Failed(STOPPED_STARTING))?,
            Err(_) => return Err(ConnectError::Failed(late_start(profile))),
        };
        match report {
            Launched::Reported(StartReport::Ready) => {
                return Client::connect(profile, hello).await;
            }
            Launched::Reported(StartReport::AlreadyRunning) => {
                match Client::connect(profile, hello).await {
                    Err(ConnectError::NotRunning)
                    | Err(ConnectError::Refused {
                        reason: RefuseReason::Version,
                        sole: true,
                        ..
                    }) => closing = true,
                    other => return other,
                }
            }
            Launched::Reported(report @ StartReport::Failed { .. }) => {
                return Err(ConnectError::Failed(
                    report.said().unwrap_or(STOPPED_STARTING),
                ));
            }
            Launched::Unreadable(line) => {
                return Err(ConnectError::Failed(
                    kchess_contracts::said::the_kchess_core_did_not_say_whether_it_started(line),
                ));
            }
            Launched::Ended(status) => {
                return Err(ConnectError::Failed(
                    kchess_contracts::said::the_kchess_core_stopped_as_it_started_with(
                        status.to_string(),
                    ),
                ));
            }
        }
    }
}

const NOT_STARTED_IN_TIME: kchess_contracts::said::Said =
    kchess_contracts::said::THE_KCHESS_CORE_DID_NOT_START_IN_TIME;
const STOPPED_STARTING: kchess_contracts::said::Said =
    kchess_contracts::said::THE_KCHESS_CORE_STOPPED_AS_IT_STARTED;
const STILL_RUNNING: kchess_contracts::said::Said =
    kchess_contracts::said::ANOTHER_KCHESS_CORE_STILL_HOLDS_THIS_PROFILE;

fn late_start(profile: &Path) -> kchess_contracts::said::Said {
    let held = std::fs::OpenOptions::new()
        .read(true)
        .open(profile.join(kchess_host::config::PROFILE_LOCK))
        .is_ok_and(|file| {
            matches!(
                file.try_lock_shared(),
                Err(std::fs::TryLockError::WouldBlock)
            )
        });
    if held {
        STILL_RUNNING
    } else {
        NOT_STARTED_IN_TIME
    }
}

async fn released(profile: &Path, deadline: tokio::time::Instant) -> Result<(), ConnectError> {
    let lock = profile.join(kchess_host::config::PROFILE_LOCK);
    let waited = tokio::task::spawn_blocking(move || {
        match std::fs::OpenOptions::new().read(true).open(&lock) {
            Ok(file) => file.lock_shared(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    });
    match tokio::time::timeout_at(deadline, waited).await {
        Ok(Ok(Ok(()))) => Ok(()),
        Ok(Ok(Err(error))) => Err(ConnectError::Failed(
            kchess_contracts::said::the_profiles_lock_could_not_be_read(error.to_string()),
        )),
        Ok(Err(_)) | Err(_) => Err(ConnectError::Failed(STILL_RUNNING)),
    }
}

#[derive(Debug)]
enum Launched {
    Reported(StartReport),
    Unreadable(String),
    Ended(std::process::ExitStatus),
}

/// The program to start: this release's runtime copy, except in the App Sandbox. There a copy the
/// app wrote is quarantined and refused, and the App Store quits KChess before it replaces the
/// bundle, so the service runs from the bundle itself.
fn service_binary(bundled: &Path, runtime: Option<&Path>, sandboxed: bool) -> PathBuf {
    match runtime {
        Some(runtime) if !sandboxed => {
            crate::runtime::install(bundled, runtime).unwrap_or_else(|_| bundled.to_path_buf())
        }
        _ => bundled.to_path_buf(),
    }
}

/// Starts the service for `profile` from this release's runtime copy, detached from this app:
/// closing the window that started it does not stop it. Of two started at once, the second waits
/// on `core.start.lock`, then reports the first already running and exits.
fn launch(profile: &Path, start: &Start) -> Result<oneshot::Receiver<Launched>, ConnectError> {
    let binary = service_binary(
        &start.binary,
        start.runtime.as_deref(),
        kchess_host::app_store(),
    );
    let config = serde_json::to_string(&start.config).map_err(|error| {
        ConnectError::Failed(kchess_contracts::said::Said::data(error.to_string()))
    })?;
    let mut command = std::process::Command::new(binary);
    command
        .arg("serve")
        .arg("--profile")
        .arg(profile)
        .arg("--config")
        .arg(config)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    if let Some(runtime) = &start.runtime {
        command.arg("--runtime").arg(runtime);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    let mut child = kchess_host::executables::spawn_child(|| command.spawn()).map_err(|error| {
        ConnectError::Failed(kchess_contracts::said::the_kchess_core_could_not_start(
            error.to_string(),
        ))
    })?;
    let (reported, started) = oneshot::channel();
    let output = child.stdout.take();
    std::thread::spawn(move || {
        let line = output.and_then(|output| {
            let mut line = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(output), &mut line)
                .ok()
                .filter(|read| *read > 0)
                .map(|_| line)
        });
        let mut reported = Some(reported);
        if let (Some(line), Some(reported)) = (line, reported.take()) {
            let _ = reported.send(StartReport::read(&line).map_or_else(
                || Launched::Unreadable(line.trim().to_string()),
                Launched::Reported,
            ));
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "on a thread of its own, for the core's life"
        )]
        let ended = child.wait();
        if let (Some(reported), Ok(status)) = (reported, ended) {
            let _ = reported.send(Launched::Ended(status));
        }
    });
    Ok(started)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sandbox_starts_the_service_from_the_bundle() {
        // A copy the sandboxed app wrote was quarantined: "Operation not permitted" on start.
        let bundled = Path::new("/Applications/KChess.app/Contents/MacOS/kchess-service");
        let runtime = tempfile::tempdir().expect("runtime");
        assert_eq!(service_binary(bundled, Some(runtime.path()), true), bundled);
    }

    #[test]
    fn the_service_runs_from_its_copy_in_the_runtime_folder_it_is_given() {
        let source = tempfile::tempdir().expect("source");
        let runtime = tempfile::tempdir().expect("runtime");
        let bundled = source.path().join("kchess-service");
        std::fs::write(&bundled, b"the service").expect("bundled");
        let copy = service_binary(&bundled, Some(runtime.path()), false);
        assert_eq!(
            copy,
            runtime
                .path()
                .join(crate::protocol::release())
                .join("kchess-service")
        );
        assert_eq!(service_binary(&bundled, None, false), bundled);
    }

    /// A call was sent only once its future was first polled, on whatever worker picked it up,
    /// so a stop made before a start could reach the core after it. Each is now sent as it is
    /// made, and one dropped before it was polled is still cancelled.
    #[tokio::test]
    async fn calls_reach_the_core_in_the_order_they_were_made() {
        let (sender, mut queue) = mpsc::unbounded_channel();
        let client = Client {
            sender,
            pending: Arc::new(Mutex::new(Some(HashMap::new()))),
            next: Arc::new(AtomicU64::new(1)),
            connection: 1,
            release: String::new(),
        };
        let stop = client.call("stopAnalysis", Vec::new());
        let start = client.call("startAnalysis", Vec::new());
        drop(stop);
        let mut sent = Vec::new();
        while let Ok(frame) = queue.try_recv() {
            sent.push(match frame {
                Frame::Call { id, method, .. } => format!("call {id} {method}"),
                Frame::Cancel { id } => format!("cancel {id}"),
                _ => "other".to_string(),
            });
        }
        assert_eq!(
            sent,
            ["call 1 stopAnalysis", "call 2 startAnalysis", "cancel 1"]
        );
        drop(start);
        assert!(matches!(queue.try_recv(), Ok(Frame::Cancel { id: 2 })));
    }
}
