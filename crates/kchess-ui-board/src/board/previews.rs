use std::collections::HashMap;
use std::hash::Hash;

use gpui_kit::{App, AppContext as _, Entity};

use super::{BoardState, ChessBoard};

pub struct Previews<K = String> {
    boards: HashMap<K, Entity<ChessBoard>>,
}

impl<K> Default for Previews<K> {
    fn default() -> Self {
        Previews {
            boards: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash> Previews<K> {
    pub fn board(
        &mut self,
        key: K,
        state: impl FnOnce() -> BoardState,
        cx: &mut App,
    ) -> Entity<ChessBoard> {
        self.boards
            .entry(key)
            .or_insert_with(|| cx.new(|_| ChessBoard::new(state())))
            .clone()
    }

    pub fn show(&mut self, key: K, state: BoardState, cx: &mut App) -> Entity<ChessBoard> {
        match self.boards.get(&key) {
            Some(board) => {
                board.update(cx, |board, cx| board.set_state(state, cx));
                board.clone()
            }
            None => {
                let board = cx.new(|_| ChessBoard::new(state));
                self.boards.insert(key, board.clone());
                board
            }
        }
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.boards.retain(|key, _| keep(key));
    }

    pub fn remove(&mut self, key: &K) {
        self.boards.remove(key);
    }

    pub fn clear(&mut self) {
        self.boards.clear();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn kept(&self) -> impl Iterator<Item = (&K, &Entity<ChessBoard>)> {
        self.boards.iter()
    }
}
