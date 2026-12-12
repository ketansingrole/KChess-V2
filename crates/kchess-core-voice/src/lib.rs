#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]

use kchess_hack as _;

use kchess_core_base::{archive, connection, download, host, process, sources, tasks};
use kchess_core_store::usage;

pub mod voice;
