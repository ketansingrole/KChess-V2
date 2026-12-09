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
    use kchess_host::lock;
    use serde_json::{Value, json};

    use super::*;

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

}
