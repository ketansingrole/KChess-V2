//! Library documents.
//!
//! They stay in the domain because no one service owns them: the contracts' argument checks read
//! `patterns` and `constants`; the store and the core's library facade decode stored documents
//! with `documents`; and the rules corpus pins them.

pub mod constants;
pub mod documents;
pub mod patterns;
pub(crate) mod unicode_tables;

pub use constants::MAX_DOCUMENT;
