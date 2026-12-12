use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use kchess_contracts::error::{CoreError, Result};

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

#[derive(Clone, Debug)]
pub struct Acquired {
    pub id: String,
    pub work: Work,
    pub engine_id: String,
}

#[derive(Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Analysed {
    pub time: u64,
    pub depth: u32,
    pub nodes: u64,
    pub pvs: Vec<AnalysedPv>,
}

#[derive(Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct AnalysedPv {
    pub depth: u32,
    pub cp: Option<i64>,
    pub mate: Option<i64>,
    pub moves: Vec<String>,
}

pub trait ExternalEngineHost: Send + Sync {
    fn acquire<'a>(
        &'a self,
        provider_secret: &'a str,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Option<Acquired>>>;

    fn submit<'a>(
        &'a self,
        id: &'a str,
        body: reqwest::Body,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<()>>;

    fn analyse<'a>(
        &'a self,
        id: &'a str,
        client_secret: &'a str,
        work: &'a Work,
        cancel: &'a CancellationToken,
        on_report: &'a mut (dyn FnMut(Analysed) + Send),
    ) -> BoxFuture<'a, Result<()>>;

    fn request_timeout(&self) -> Duration;

    fn timed_out(&self) -> CoreError;
}
