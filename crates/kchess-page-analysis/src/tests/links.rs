//! Where the board sends its position: the editor, a game against Stockfish or a friend from
//! it, the games that reached it, and the Studies page.

use kchess_contracts::calls;
use kchess_contracts::types::{DatabaseInfo, DatabaseSource, GameDbStatus, ProfileArea};

use super::{AFTER_E4, open, open_board};

