//! Lichess's external-engine protocol, as the engines and the Lichess client both see it: the
//! search a provider is asked for (`Work`), a request acquired from the engine host (`Acquired`),
//! a registered engine's reports (`Analysed`), and the engine host that carries them
//! (`ExternalEngineHost`). Here, below both, so the engines (`kchess-core-engine`) serve and use
//! engines registered on Lichess without building the Lichess client (`kchess-core-lichess`),
//! which implements the host.

use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use kchess_contracts::error::{CoreError, Result};

/// A search Lichess asks a provider for (`ExternalEngineWork`): one of `movetime`, `depth` or
/// `nodes`, from `initial_fen` after `moves`.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    #[serde(default)]
    pub session_id: String,
    #[serde(default = "one")]
    pub threads: u32,
    #[serde(default = "one")]
    pub hash: u32,
    #[serde(default = "one")]
    pub multi_pv: u32,
    #[serde(default)]
    pub variant: String,
    #[serde(default)]
    pub initial_fen: String,
    #[serde(default)]
    pub moves: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub movetime: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodes: Option<u64>,
}

fn one() -> u32 {
    1
}

/// A request acquired from the engine host: its id, the search, and which engine it is for.
#[derive(Clone, Debug)]
pub struct Acquired {
    pub id: String,
    pub work: Work,
    pub engine_id: String,
}

/// One progress report of an analysis with a registered engine.
#[derive(Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Analysed {
    pub time: u64,
    pub depth: u32,
    pub nodes: u64,
    pub pvs: Vec<AnalysedPv>,
}

/// One line of it, scored from White's side.
#[derive(Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct AnalysedPv {
    pub depth: u32,
    pub cp: Option<i64>,
    pub mate: Option<i64>,
    pub moves: Vec<String>,
}

/// Lichess's engine host (`engine.lichess.ovh`), which carries no login: its secrets say who
/// asks. `kchess_core_lichess::lichess::external_engine::EngineHost` is the real one.
pub trait ExternalEngineHost: Send + Sync {
    /// Waits for a request for any engine registered with `provider_secret`. `None` when none
    /// came before Lichess ended the poll.
    fn acquire<'a>(
        &'a self,
        provider_secret: &'a str,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Option<Acquired>>>;

    /// Streams the search's UCI output for request `id` as `body` yields it. Ends when the body
    /// does, or when Lichess closes the request because the asker went away.
    fn submit<'a>(
        &'a self,
        id: &'a str,
        body: reqwest::Body,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<()>>;

    /// Analyses `work` with registered engine `id`, handing each report to `on_report` until the
    /// search ends or `cancel` stops it.
    fn analyse<'a>(
        &'a self,
        id: &'a str,
        client_secret: &'a str,
        work: &'a Work,
        cancel: &'a CancellationToken,
        on_report: &'a mut (dyn FnMut(Analysed) + Send),
    ) -> BoxFuture<'a, Result<()>>;

    /// How long a request to the host may take to answer (Lichess's `policy::REQUEST_TIMEOUT`).
    fn request_timeout(&self) -> Duration;

    /// The error of a request that took longer than `request_timeout`.
    fn timed_out(&self) -> CoreError;
}
