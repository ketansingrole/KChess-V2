//! Positions read from pictures: a picture of a chess board (`picture`), and a chess book's pages
//! with the diagrams on them (`book`). Only the app uses them (pasting or dropping a picture, the
//! editor, the Books page), so they sit beside the board crate rather than in it: no page crate
//! waits for the picture recogniser or the PDF renderer to build.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

pub mod book;
pub mod picture;
