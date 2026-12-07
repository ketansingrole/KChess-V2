//! Chess.com archive games, as the sync reads each one from the public API.
#![no_main]

use kchess_domain::chesscom;
use kchess_readers::chesscom::{archive_month, game_row};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    let _ = chesscom::game_id(text);
    let _ = archive_month(text);
    if let Ok(game) = serde_json::from_str::<serde_json::Value>(text) {
        let _ = game_row("hikaru", &game);
    }
});
