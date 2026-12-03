//! The core's contract types as Rust (serde) shapes, shared by the core, the GPUI app and the CLI:
//! its methods (`core_api`, with their typed `calls`), its events (`events`), and the errors and
//! log levels that cross between them (`error`).

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(test, allow(clippy::disallowed_types, reason = "tests write their fixtures as JSON"))]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

mod api;
pub mod check;
pub mod core_api;
pub mod defaults;
pub mod error;
pub mod events;
pub mod host;
pub mod types;
pub mod voice;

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
