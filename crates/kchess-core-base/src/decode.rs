//! Serde building blocks for reading JSON into typed records: `Loose`, `Object`/`object`/
//! `into_object`, `present` and `read`. They are the domain's (`kchess_domain::decode`), the
//! lowest crate that reads JSON, so that its pure readers and the core's crates share one copy.

pub use kchess_domain::decode::*;
