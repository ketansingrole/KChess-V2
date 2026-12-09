//! Settings → Chess engine: which Stockfish is in use, downloading, updating and deleting the one
//! KChess downloads, choosing another, the background review, and the engines registered on
//! Lichess.

use std::sync::{Arc, Mutex};

use kchess_contracts::calls;
use kchess_contracts::types::{
    EngineInstalled, EngineManaged, EngineStatus, LichessEngine, Reply, ReviewAuto,
};

use super::{Section, Settings, account, app_data, engine_status, open_with};

const MANAGED: &str = "/profile/engines/stockfish";

/// The engine the core finds with `path` set: Stockfish downloaded to `MANAGED` when `installed`.
fn found(path: &str, installed: bool) -> EngineStatus {
    EngineStatus {
        ready: true,
        path: path.into(),
        bundled: path.is_empty(),
        managed: EngineManaged {
            installed,
            path: MANAGED.into(),
            version: installed.then(|| "17.1".into()),
            bytes: if installed { 80 << 20 } else { 0 },
        },
        can_download: true,
        identity: Some("stockfish".into()),
    }
}

/// The core finds Stockfish downloaded when `installed` says, and trusts any file chosen.
fn core_finds(script: &kchess_ui_app::scripted::Script, installed: &Arc<Mutex<bool>>) {
    let installed = installed.clone();
    script
        .on::<calls::TrustEnginePath>(move |_| Ok(()))
        .on::<calls::EngineStatus>(move |_| Ok(found("", *installed.lock().unwrap())));
}

/// The engine path the settings hold now, which the page shows as in use.
fn in_use(settings: &mut Settings) -> String {
    settings.settings().core.engine_path
}

fn lichess_engine(id: &str, name: &str, here: bool) -> LichessEngine {
    LichessEngine {
        id: id.into(),
        name: name.into(),
        max_threads: 8,
        max_hash: 512,
        variants: vec!["chess".into()],
        here,
    }
}

