//! Core close cancels explorer HTTP instead of waiting out its response deadline.
use crate::fixtures::{Recording, Reply, serve};
use kchess_core::{Config, Core, TestSwitches};
use serde_json::json;
use std::{sync::Arc, time::Duration};

/// A profile at `dir` whose Lichess is `base`.
fn config(dir: &std::path::Path, base: &str) -> Config {
    Config {
        test: Some(TestSwitches {
            lichess_origin: Some(base.to_string()),
            ..TestSwitches::default()
        }),
        ..Config::new(dir.to_path_buf())
    }
}

