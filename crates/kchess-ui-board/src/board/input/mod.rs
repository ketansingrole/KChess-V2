//! The board under the pointer and the keys: pressing, dragging and dropping, drawing arrows and
//! circles, editing a position, promotion, and the cursor the keyboard moves.

mod drawing;
mod drops;
mod editor;
mod keys;
mod moves;
mod pointer;

use super::*;

pub(super) use drawing::Drawing;
pub use drawing::Drawn;
