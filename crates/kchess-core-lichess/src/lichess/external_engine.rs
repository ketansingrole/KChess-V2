//! Engines registered on Lichess (`/api/external-engine`): an account's list, registering this
//! computer's engine, renaming and unregistering one, and on Lichess's engine host the provider's
//! work (acquire a request, stream the search up) and a client's analysis with a registered
//! engine.

use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::accounts::{Lichess, Reply, path_segment};
use super::client::LichessClient;
use super::decode::Loose;
use super::policy::Lane;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{LichessEngine, UsageKind};
// The protocol's shapes, below both this client and the engines that serve and use them.
use kchess_core_base::external_engine::{Acquired, Analysed, ExternalEngineHost, Work};

/// An engine as Lichess sends it. Its client secret lets anyone holding it request analysis, so
/// it stays in the core.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct EngineRaw {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: Loose<String>,
    #[serde(default)]
    client_secret: Loose<String>,
    #[serde(default)]
    max_threads: Loose<u32>,
    #[serde(default)]
    max_hash: Loose<u32>,
    #[serde(default)]
    variants: Loose<Vec<String>>,
}

/// An engine registered on Lichess with the secret that requests its analysis.
#[derive(Clone, Debug)]
pub struct Registered {
    pub engine: LichessEngine,
    pub client_secret: String,
}

impl From<EngineRaw> for Registered {
    fn from(raw: EngineRaw) -> Registered {
        Registered {
            engine: LichessEngine {
                id: raw.id,
                name: raw.name.0.unwrap_or_default(),
                max_threads: raw.max_threads.0.unwrap_or(1),
                max_hash: raw.max_hash.0.unwrap_or(1),
                variants: raw.variants.0.unwrap_or_default(),
                here: false,
            },
            client_secret: raw.client_secret.0.unwrap_or_default(),
        }
    }
}

/// What an engine is registered with (`ExternalEngineRegistration`).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Registration {
    pub name: String,
    pub max_threads: u32,
    pub max_hash: u32,
    pub variants: Vec<String>,
    /// The token this computer waits for the engine's work with; Lichess never shows it again.
    pub provider_secret: String,
    pub provider_data: String,
}

fn engine_path(id: &str) -> String {
    format!("/api/external-engine/{}", path_segment(id))
}

impl Lichess {
    /// The engines registered on `account`'s Lichess. Needs `engine:read`.
    pub async fn external_engines(&self, account: &str) -> CoreResult<Reply<Vec<Registered>>> {
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            let list: Vec<EngineRaw> = self
                .client()
                .get("/api/external-engine", &auth)
                .read_json()
                .await?;
            Ok(list.into_iter().map(Registered::from).collect())
        })
        .await
    }

    /// One engine registered on `account`'s Lichess. Needs `engine:read`.
    pub async fn external_engine(&self, account: &str, id: &str) -> CoreResult<Reply<Registered>> {
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            let raw: EngineRaw = self
                .client()
                .get(&engine_path(id), &auth)
                .read_json()
                .await?;
            Ok(raw.into())
        })
        .await
    }

    /// Registers an engine on `account`'s Lichess. Needs `engine:write`.
    pub async fn register_external_engine(
        &self,
        account: &str,
        registration: &Registration,
    ) -> CoreResult<Reply<Registered>> {
        let body = registration_body(registration)?;
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            let raw: EngineRaw = self
                .client()
                .post("/api/external-engine", &auth)
                .json(&body)
                .read_json()
                .await?;
            Ok(raw.into())
        })
        .await
    }

    /// Replaces an engine's registration. Needs `engine:write`.
    pub async fn update_external_engine(
        &self,
        account: &str,
        id: &str,
        registration: &Registration,
    ) -> CoreResult<Reply<Registered>> {
        let body = registration_body(registration)?;
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            let raw: EngineRaw = self
                .client()
                .request(reqwest::Method::PUT, &engine_path(id), &auth)
                .json(&body)
                .read_json()
                .await?;
            Ok(raw.into())
        })
        .await
    }

    /// Unregisters an engine. Needs `engine:write`.
    pub async fn delete_external_engine(&self, account: &str, id: &str) -> CoreResult<Reply<bool>> {
        self.as_account(account, UsageKind::Analysis, |auth| async move {
            self.client()
                .delete(&engine_path(id), &auth)
                .accept("application/json")
                .send()
                .await
                .map(|()| true)
        })
        .await
    }
}

fn registration_body(registration: &Registration) -> CoreResult<Value> {
    serde_json::to_value(registration)
        .map_err(|_| CoreError::new(kchess_contracts::said::THE_ENGINE_COULD_NOT_BE_REGISTERED))
}

#[derive(Deserialize)]
struct AcquiredRaw {
    id: String,
    work: Work,
    #[serde(default)]
    engine: EngineRaw,
}

/// Lichess's engine host (`engine.lichess.ovh`), which carries no login: its secrets say who asks.
#[derive(Clone)]
pub struct EngineHost {
    client: LichessClient,
}

impl EngineHost {
    pub fn new(client: LichessClient) -> EngineHost {
        EngineHost { client }
    }

    /// Waits for a request for any engine registered with `provider_secret`. `None` when none
    /// came before Lichess ended the poll.
    pub async fn acquire(
        &self,
        provider_secret: &str,
        cancel: &CancellationToken,
    ) -> CoreResult<Option<Acquired>> {
        let auth = self.client.anonymous(UsageKind::Analysis);
        let text = self
            .client
            .post("/api/external-engine/work", &auth)
            .json(&json!({ "providerSecret": provider_secret }))
            .lane(Lane::Provide)
            .cancel(cancel)
            .read_text(None)
            .await?;
        if text.trim().is_empty() {
            return Ok(None);
        }
        let raw: AcquiredRaw = serde_json::from_str(&text).map_err(|_| {
            CoreError::new(kchess_contracts::said::LICHESS_SENT_AN_ANALYSIS_REQUEST_KCHESS_CANT)
        })?;
        Ok(Some(Acquired {
            id: raw.id,
            work: raw.work,
            engine_id: raw.engine.id,
        }))
    }

    /// Streams the search's UCI output for request `id` as `body` yields it. Ends when the body
    /// does, or when Lichess closes the request because the asker went away.
    pub(crate) async fn submit(
        &self,
        id: &str,
        body: reqwest::Body,
        cancel: &CancellationToken,
    ) -> CoreResult<()> {
        let auth = self.client.anonymous(UsageKind::Analysis);
        self.client
            .post(
                &format!("/api/external-engine/work/{}", path_segment(id)),
                &auth,
            )
            .text_stream(body)
            .lane(Lane::Provide)
            .cancel(cancel)
            .send()
            .await
    }

    /// Analyses `work` with registered engine `id`, handing each report to `on_report` until the
    /// search ends or `cancel` stops it.
    pub(crate) async fn analyse(
        &self,
        id: &str,
        client_secret: &str,
        work: &Work,
        cancel: &CancellationToken,
        mut on_report: impl FnMut(Analysed),
    ) -> CoreResult<()> {
        let auth = self.client.anonymous(UsageKind::Analysis);
        let body = json!({ "clientSecret": client_secret, "work": work });
        self.client
            .post(
                &format!("/api/external-engine/{}/analyse", path_segment(id)),
                &auth,
            )
            .json(&body)
            .accept("application/x-ndjson")
            .lane(Lane::Live)
            .cancel(cancel)
            .lines(
                || {},
                |line: &str| {
                    if let Ok(report) = serde_json::from_str::<Analysed>(line) {
                        on_report(report);
                    }
                    Ok(())
                },
            )
            .await
    }
}

/// The engines reach the engine host through this, without building the Lichess client.
impl ExternalEngineHost for EngineHost {
    fn acquire<'a>(
        &'a self,
        provider_secret: &'a str,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, CoreResult<Option<Acquired>>> {
        Box::pin(EngineHost::acquire(self, provider_secret, cancel))
    }

    fn submit<'a>(
        &'a self,
        id: &'a str,
        body: reqwest::Body,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, CoreResult<()>> {
        Box::pin(EngineHost::submit(self, id, body, cancel))
    }

    fn analyse<'a>(
        &'a self,
        id: &'a str,
        client_secret: &'a str,
        work: &'a Work,
        cancel: &'a CancellationToken,
        on_report: &'a mut (dyn FnMut(Analysed) + Send),
    ) -> BoxFuture<'a, CoreResult<()>> {
        Box::pin(EngineHost::analyse(
            self,
            id,
            client_secret,
            work,
            cancel,
            on_report,
        ))
    }

    fn request_timeout(&self) -> Duration {
        super::policy::REQUEST_TIMEOUT
    }

    fn timed_out(&self) -> CoreError {
        super::policy::timed_out()
    }
}
