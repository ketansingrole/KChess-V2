//! The engine services' integration tests as one test binary, built against this crate alone:
//! they ran in `kchess-core`'s, so an edit here rebuilt the whole core before they could run.
//! What starts a `Core` stays in `kchess-core`'s tests.

#![allow(
    clippy::disallowed_types,
    reason = "the engine services answer JSON; their tests write it so"
)]

#[path = "../support/mod.rs"]
mod support;

mod engine_analysis;
mod engine_options;
mod engine_review;
mod engine_review_stockfish;
mod engine_scheduler;
mod engine_search;
mod engine_services_stockfish;
mod engine_stockfish;
mod engine_variant_fairy;
mod review_admission;
mod uci_lifecycle;
