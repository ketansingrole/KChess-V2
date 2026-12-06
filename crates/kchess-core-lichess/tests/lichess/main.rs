//! The Lichess service's integration tests as one test binary, built against this crate alone:
//! they ran in `kchess-core`'s, so an edit here rebuilt the whole core before they could run.
//! What starts a `Core` stays in `kchess-core`'s tests.

#![allow(
    clippy::disallowed_types,
    reason = "Lichess answers JSON; its tests write it so"
)]

// The fixtures and helpers `kchess-core`'s tests share (`kchess-core-testkit`).
use kchess_core_testkit::lichess_http as fixtures;

/// Helpers shared by the Lichess tests.
mod support {
    pub use kchess_core_testkit::waits::{until, wait_until};

    /// The wire recordings' check, on this crate's `tests/wire`.
    pub mod wire {
        kchess_core_testkit::wire_recordings!();
    }
}

mod lichess_account;
mod lichess_accounts;
mod lichess_broadcasts;
mod lichess_client;
mod lichess_endpoints;
mod lichess_fide;
mod lichess_lookups;
mod lichess_oauth;
mod lichess_online;
mod lichess_play;
mod lichess_policy;
mod lichess_puzzles;
mod lichess_reviews;
mod lichess_social;
mod lichess_store_fake;
mod lichess_studies;
mod lichess_teams;
mod lichess_tournaments;
mod lichess_watch;
mod lichess_watch_games;
mod lichess_watch_tv;
