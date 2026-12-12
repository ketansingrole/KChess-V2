//! The core's contract types as Rust (serde) shapes, shared by the core, the GPUI app and the CLI:
//! its methods (`core_api`, with their typed `calls`), its events (`events`), and the errors and
//! log levels that cross between them (`error`).

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

#[expect(
    clippy::disallowed_types,
    reason = "the typed calls' plumbing: arguments and answers travel as JSON"
)]
mod api;
#[expect(
    clippy::disallowed_types,
    reason = "the wire check reads what a caller sent as JSON, before it has a type"
)]
pub mod check;
#[expect(
    clippy::disallowed_types,
    reason = "core_api! declares the plumbing that turns JSON into typed calls"
)]
pub mod core_api;
pub mod defaults;
pub mod error;
#[expect(
    clippy::disallowed_types,
    reason = "an event travels as its name and a JSON payload"
)]
pub mod events;
#[expect(
    clippy::disallowed_types,
    reason = "a host request and its reply travel as JSON"
)]
pub mod host;
pub use kchess_domain::said;
pub mod setting_key;
pub mod types;
pub mod voice;
#[expect(
    clippy::disallowed_types,
    reason = "the wire schema is a JSON Schema document, written and read as JSON"
)]
pub mod wire;

pub use core_api::calls;
pub use error::{CoreError, ErrorKind, Level};
pub use events::CoreEvent;
pub use host::{Capability, HostAsk, HostReply, HostRequest};
pub use kchess_domain::perf::{Perf, Speed};
pub use kchess_domain::variant::{Setup, Variant};

/// How KChess names itself to the services it calls (Lichess refuses a request that names no
/// program with a 403 page; GitHub asks every API caller for one): its name, its version and
/// where to reach the project, as Lichess's API asks, so it can tell us of a problem or a
/// breaking change. No contact email: every install sends this with every request.
pub const USER_AGENT: &str = concat!(
    "KChess/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/ketansingrole/KChess-V2)"
);
