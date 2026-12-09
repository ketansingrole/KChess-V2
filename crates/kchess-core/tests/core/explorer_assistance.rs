//! A game starting mid-lookup still blocks: the explorer answer must not reach a live game.

use crate::fixtures::{Reply, serve};
use crate::signed_in;
use kchess_contracts::core_api::CoreApi;
use kchess_contracts::types::Assistance;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{sync::Arc, time::Duration};

const PLAYING: &str = "/api/account/playing";

