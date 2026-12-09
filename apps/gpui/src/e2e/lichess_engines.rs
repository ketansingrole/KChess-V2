//! Engines registered on Lichess, signed in to the stand-in Lichess: Settings registers this
//! computer's, renames, serves and deletes it, and the analysis board analyses with one.

use std::sync::atomic::Ordering;

use gpui_kit::test::TestQueryExt as _;
use serde_json::json;

use super::Harness;
use super::fake_lichess::ENGINE_ANALYSES;

fn wait_for_write(app: &mut Harness, lichess: &super::fake_lichess::Handle, write: &str) {
    app.wait_for(&format!("{write:?} to reach Lichess"), |_, _| {
        lichess
            .lock()
            .writes
            .iter()
            .any(|sent| sent.starts_with(write))
    });
}

