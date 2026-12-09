//! `engineStatus` names the engine that plays a variant: Stockfish for standard chess and
//! Chess960, the bundled Fairy-Stockfish for the others. The computer page checks it before a
//! variant game, so a missing Fairy-Stockfish shows "not found" rather than a failed move.

use kchess_core::{Config, Core};
use kchess_core_base::test_host::TestHost;
use serde_json::json;

