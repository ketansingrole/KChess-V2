//! The core in a frontend's own process (`Mode::Embedded`): what the programs that host the core
//! (the app, the command line) hand `CoreHandle::open` as `Options::embed`, so the handle and the
//! crates a frontend is built from never build the core themselves.
//!
//! It is served exactly as the shared service serves its socket (`server::handle`), over a pipe
//! in this process: the same frames, checks, connection ids, event routing and cancellation. A
//! frontend, and every test of one, runs the path its people run.

use std::sync::Arc;

use kchess_client::{BoxFuture, Embed, Embedding, InProcessCore, transport::Stream};
use kchess_core::{Core, Host};

use crate::discovery;
use crate::server::{ServiceHost, State, handle};

/// How much a pipe between a frontend and its core holds before a writer waits.
const PIPE: usize = 256 * 1024;

/// Opens a core in this process for the frontend that asks.
pub fn embed() -> Embed {
    Arc::new(|embedding| open(embedding).map(|core| core as Arc<dyn InProcessCore>))
}

/// A core served in this process.
pub(crate) struct InProcess {
    state: Arc<State>,
}

fn open(embedding: Embedding) -> Result<Arc<InProcess>, String> {
    let Embedding { config, log } = embedding;
    let host = Arc::new(ServiceHost::logging_to(log));
    let core = Core::open(config, Arc::clone(&host) as Arc<dyn Host>).map_err(|e| e.message)?;
    core.serve_connections();
    let token = discovery::new_token().map_err(|error| format!("No token: {error}"))?;
    Ok(Arc::new(InProcess {
        state: State::new(Arc::new(core), host, token),
    }))
}

impl InProcess {
    /// The core, for a test that reaches past the protocol.
    #[cfg(test)]
    pub(crate) fn core(&self) -> &Arc<Core> {
        self.state.core()
    }
}

impl InProcessCore for InProcess {
    fn connect(&self) -> Result<(Stream, String), String> {
        let (client, server) = tokio::io::duplex(PIPE);
        let state = Arc::clone(&self.state);
        tokio::spawn(async move { handle(state, Box::new(server), true).await });
        Ok((Box::new(client), self.state.token().to_string()))
    }

    fn close(&self) -> BoxFuture<()> {
        let core = Arc::clone(self.state.core());
        Box::pin(async move { core.close().await })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use kchess_client::{Answer, ClientEvent, CoreHandle, Hello, Log, Mode, Options};
    use kchess_contracts::{Capability, CoreError, CoreEvent, HostReply, HostRequest};
    use kchess_core::Config;
    use serde_json::{Value, json};

    use super::*;

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn quiet() -> Log {
        Arc::new(|_, _, _| {})
    }

    /// The core a test's handle opened, kept where the test can reach it.
    type Opened = Arc<Mutex<Option<Arc<InProcess>>>>;

    fn embedded(profile: &std::path::Path, answer: Option<Answer>) -> (Options, Opened) {
        embedded_as(
            profile,
            answer,
            vec![Capability::Browser, Capability::Focus],
        )
    }

    fn embedded_as(
        profile: &std::path::Path,
        answer: Option<Answer>,
        capabilities: Vec<Capability>,
    ) -> (Options, Opened) {
        let opened: Opened = Arc::default();
        let embed: Embed = {
            let opened = Arc::clone(&opened);
            Arc::new(move |embedding| {
                let core = open(embedding)?;
                *lock(&opened) = Some(Arc::clone(&core));
                Ok(core as Arc<dyn InProcessCore>)
            })
        };
        let options = Options {
            config: Config::new(profile.to_path_buf()),
            hello: Hello {
                kind: "test".into(),
                capabilities,
            },
            mode: Mode::Embedded,
            embed,
            reconnect: false,
            log: quiet(),
            answer,
        };
        (options, opened)
    }

    fn inner(opened: &Opened) -> Arc<Core> {
        Arc::clone(
            lock(opened)
                .as_ref()
                .expect("the core in this process")
                .core(),
        )
    }

    /// A frontend that answers where requests arrive is never handed one, and its answer
    /// reaches the core.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn host_requests_are_answered_where_they_arrive() {
        let profile = tempfile::tempdir().expect("profile");
        let asked: Arc<Mutex<Vec<HostRequest>>> = Arc::default();
        let answer: Answer = {
            let asked = Arc::clone(&asked);
            Arc::new(move |request| {
                lock(&asked).push(request);
                HostReply::Value(json!(true))
            })
        };
        let (options, opened) = embedded(profile.path(), Some(answer));
        let (core, mut events) = CoreHandle::open(options).await.expect("opens");
        let answer = inner(&opened)
            .capabilities()
            .request(HostRequest::Focus)
            .await
            .expect("answered");
        assert_eq!(answer, json!(true));
        assert_eq!(lock(&asked).clone(), [HostRequest::Focus]);
        while let Ok(event) = events.try_recv() {
            assert!(
                !matches!(event, ClientEvent::Event(CoreEvent::HostRequest(_))),
                "{event:?}"
            );
        }
        core.close().await;
    }

    /// A frontend's calls take effect in the order it made them, though each runs on whichever
    /// worker takes it: of two writes made one after the other, the first could land last.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn calls_take_effect_in_the_order_they_were_made() {
        let profile = tempfile::tempdir().expect("profile");
        let (options, _) = embedded(profile.path(), None);
        let (core, _events) = CoreHandle::open(options).await.expect("opens");
        let writes: Vec<_> = (0..200)
            .map(|n| {
                tokio::spawn(core.call(
                    "setViewPreference",
                    vec![json!({ "key": "kchess:book-page", "value": n })],
                ))
            })
            .collect();
        for write in writes {
            write.await.expect("ran").expect("written");
        }
        let preferences = core.call("viewPreferences", vec![]).await.expect("read");
        assert_eq!(preferences["kchess:book-page"], json!(199));
        core.close().await;
    }

    /// Typed calls join the same queue as the calls by name when they are made, not when they
    /// are first awaited: mixed, and awaited last to first, they still take effect in the order
    /// they were made.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn typed_calls_and_calls_by_name_share_one_order() {
        use kchess_contracts::calls::{SetViewPreference, ViewPreferences};
        use kchess_contracts::types::ViewPreference;
        let profile = tempfile::tempdir().expect("profile");
        let (options, _) = embedded(profile.path(), None);
        let (core, _events) = CoreHandle::open(options).await.expect("opens");
        let writes: Vec<BoxFuture<Result<(), CoreError>>> = (0..200)
            .map(|n| -> BoxFuture<Result<(), CoreError>> {
                if n % 2 == 0 {
                    Box::pin(core.request(SetViewPreference {
                        preference: ViewPreference::BookPage(Some(n)),
                    }))
                } else {
                    let write = core.call(
                        "setViewPreference",
                        vec![json!({ "key": "kchess:book-page", "value": n })],
                    );
                    Box::pin(async move { write.await.map(drop) })
                }
            })
            .collect();
        for write in writes.into_iter().rev() {
            write.await.expect("written");
        }
        let preferences = core.request(ViewPreferences {}).await.expect("read");
        assert_eq!(preferences.book_page, Some(199));
        core.close().await;
    }

    /// A call its frontend drops stops in the core: the sign-in it began stops listening.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_dropped_call_stops_its_work() {
        let profile = tempfile::tempdir().expect("profile");
        let (options, _) = embedded(profile.path(), None);
        let (core, mut events) = CoreHandle::open(options).await.expect("opens");
        let signing_in = tokio::spawn(core.call("connectLichess", vec![]));
        let page = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                match events.recv().await {
                    Some(ClientEvent::Event(CoreEvent::HostRequest(request)))
                        if matches!(request.request, HostRequest::OpenExternal(_)) =>
                    {
                        break request;
                    }
                    Some(_) => {}
                    None => panic!("the events ended"),
                }
            }
        })
        .await
        .expect("the sign-in page opens");
        let HostRequest::OpenExternal(page) = page.request else {
            unreachable!()
        };
        let port: u16 = page
            .split("redirect_uri=http%3A%2F%2F127.0.0.1%3A")
            .nth(1)
            .and_then(|rest| rest.split('%').next())
            .and_then(|port| port.parse().ok())
            .unwrap_or_else(|| panic!("a loopback redirect in {page}"));
        signing_in.abort();
        let stopped = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_ok()
            {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await;
        assert!(
            stopped.is_ok(),
            "the sign-in still listens after its call was dropped"
        );
        core.close().await;
    }

    /// A core in this process logs through its frontend.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_embedded_core_logs_through_its_frontend() {
        let profile = tempfile::tempdir().expect("profile");
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let (mut options, _) = embedded(profile.path(), None);
        options.log = {
            let lines = Arc::clone(&lines);
            Arc::new(move |_, scope, message| lock(&lines).push(format!("{scope}: {message}")))
        };
        let (core, _events) = CoreHandle::open(options).await.expect("opens");
        let refused = core.call("library", vec![json!("extra")]).await;
        assert!(refused.is_err());
        let lines = lock(&lines).clone();
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("core: Invalid method arguments: library")),
            "{lines:?}"
        );
        core.close().await;
    }

    /// Without an answer, a host request is an event, and `reply` answers it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn host_requests_are_events_without_an_answer() {
        let profile = tempfile::tempdir().expect("profile");
        let (options, opened) = embedded(profile.path(), None);
        let (core, mut events) = CoreHandle::open(options).await.expect("opens");
        let capabilities = inner(&opened).capabilities();
        let mut asking =
            tokio::spawn(async move { capabilities.request(HostRequest::Focus).await });
        let answer = loop {
            tokio::select! {
                asked = &mut asking => break asked.expect("asked").expect("answered"),
                Some(event) = events.recv() => {
                    if let ClientEvent::Event(CoreEvent::HostRequest(ask)) = event {
                        assert_eq!(ask.request, HostRequest::Focus);
                        core.reply(ask.id, HostReply::Value(json!(true)))
                            .await
                            .expect("replied");
                    }
                }
            }
        };
        assert_eq!(answer, json!(true));
        core.close().await;
        let refused: Result<Value, _> = core.call("library", Vec::new()).await;
        assert!(refused.is_err(), "a closed core answers nothing");
    }

    /// 2026-11-11: an embedded core sent every host request to its frontend, whatever the
    /// frontend declared, so an embedded command line was asked to focus a window it does not
    /// have. It hears only what it said it can answer, as the shared core's clients do.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_embedded_core_asks_only_what_its_frontend_can_answer() {
        let profile = tempfile::tempdir().expect("profile");
        let (options, opened) = embedded_as(profile.path(), None, vec![Capability::Browser]);
        let (core, _events) = CoreHandle::open(options).await.expect("opens");
        let me = core.connection();
        let inner = inner(&opened);
        let connections = inner.connections();
        let info = connections.info(me).expect("the frontend");
        assert_eq!(info.kind, "test");
        assert_eq!(info.capabilities, [Capability::Browser]);
        assert_eq!(connections.route(Capability::Focus, Some(me)), None);
        assert_eq!(connections.alert_owner(), None);
        assert_eq!(connections.route(Capability::Browser, Some(me)), Some(me));
        core.close().await;
    }

    /// The frontend's writes carry its own connection as their origin, as a window's on the
    /// shared core do: before, a core in the frontend's process named every write the app's
    /// (connection 0), whatever connection a test or a second window believed it had.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_write_names_the_frontend_s_connection() {
        let profile = tempfile::tempdir().expect("profile");
        let (options, _) = embedded(profile.path(), None);
        let (core, mut events) = CoreHandle::open(options).await.expect("opens");
        core.call("clearNotifications", vec![])
            .await
            .expect("cleared");
        let origin = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                if let Some(ClientEvent::Event(CoreEvent::ProfileChanged(change))) =
                    events.recv().await
                {
                    break change.origin;
                }
            }
        })
        .await
        .expect("the change is announced");
        assert_eq!(origin, core.connection());
        assert_ne!(origin, 0, "a connection of its own, not the app's");
        core.close().await;
    }
}
