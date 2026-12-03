//! When the Watch page reads a watched game's spectators' chat. Lichess sends a watcher no chat
//! line, so it is read: when the watched game changes, again every `EVERY` while the game goes
//! on, whether or not a move came (a long think brings none), and once more after it finishes,
//! for what was said at its end. Only the latest read of the watched game counts; a failed one
//! keeps what was shown.

/// How often the chat of a game going on is read again, in seconds.
pub const EVERY: f64 = 15.0;

/// The chat a watch shows, and when to read it.
#[derive(Debug, Clone)]
pub struct WatchChat<T> {
    game: Option<String>,
    finished: bool,
    lines: Vec<T>,
    /// When the watched game's chat was last asked for, and whether that was once it finished.
    asked: Option<(f64, bool)>,
    turn: u64,
}

impl<T> Default for WatchChat<T> {
    fn default() -> Self {
        WatchChat {
            game: None,
            finished: false,
            lines: Vec::new(),
            asked: None,
            turn: 0,
        }
    }
}

/// A read of a game's chat to make: its answer goes to `WatchChat::settle`.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub game: String,
    turn: u64,
}

impl<T> WatchChat<T> {
    /// A frame of `game` arrived at `now`: the read it calls for, if any.
    pub fn frame(&mut self, game: &str, finished: bool, now: f64) -> Option<Read> {
        if self.game.as_deref() != Some(game) {
            self.game = Some(game.to_string());
            self.lines.clear();
            self.asked = None;
        }
        self.finished = finished;
        self.tick(now)
    }

    /// The time is `now`: the read due, if any.
    pub fn tick(&mut self, now: f64) -> Option<Read> {
        let game = self.game.clone()?;
        let due = match self.asked {
            None => true,
            // Once finished, a last read; then the chat no longer changes much.
            Some((_, after_finish)) if self.finished => !after_finish,
            Some((at, _)) => now - at >= EVERY,
        };
        if !due {
            return None;
        }
        self.asked = Some((now, self.finished));
        self.turn += 1;
        Some(Read {
            game,
            turn: self.turn,
        })
    }

    /// When a read may next be due, for a timer to call `tick`: none once the finished game's last
    /// read was asked for.
    pub fn next_due(&self) -> Option<f64> {
        match self.asked {
            Some((_, true)) => None,
            Some(_) if self.finished => Some(0.0),
            Some((at, _)) => Some(at + EVERY),
            None => self.game.as_ref().map(|_| 0.0),
        }
    }

    /// The answer to `read`: the chat's lines, or `None` when it failed. Whether it changed what is
    /// shown: only the latest read of the watched game counts.
    pub fn settle(&mut self, read: &Read, answer: Option<Vec<T>>) -> bool {
        if read.turn != self.turn || self.game.as_deref() != Some(read.game.as_str()) {
            return false;
        }
        match answer {
            Some(lines) => {
                self.lines = lines;
                true
            }
            None => false,
        }
    }

    /// The lines shown.
    pub fn lines(&self) -> &[T] {
        &self.lines
    }

    /// The watched game.
    pub fn game(&self) -> Option<&str> {
        self.game.as_deref()
    }

    /// Nothing is watched any more: a read on its way no longer counts.
    pub fn clear(&mut self) {
        self.game = None;
        self.finished = false;
        self.lines.clear();
        self.asked = None;
        self.turn += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game's chat is read when it is first watched, and again every `EVERY` while it goes on,
    /// though no move came; a read of a game no longer watched counts for nothing.
    #[test]
    fn a_watched_games_chat_is_read_on_a_timer_and_once_finished() {
        let mut chat = WatchChat::<&str>::default();
        let first = chat
            .frame("a", false, 0.0)
            .expect("read when first watched");
        assert_eq!(chat.frame("a", false, 1.0), None);
        assert!(chat.settle(&first, Some(vec!["hi"])));
        assert_eq!(chat.next_due(), Some(EVERY));
        assert_eq!(chat.tick(EVERY - 1.0), None);
        let again = chat.tick(EVERY).expect("read during a long think");
        // The game changes before that read's answer comes: it no longer counts.
        let other = chat
            .frame("b", false, EVERY + 1.0)
            .expect("read of the new game");
        assert!(chat.lines().is_empty());
        assert!(!chat.settle(&again, Some(vec!["late"])));
        assert!(chat.settle(&other, Some(vec!["b's"])));
        // A failed read keeps what is shown.
        let failed = chat.tick(2.0 * EVERY + 1.0).expect("due");
        assert!(!chat.settle(&failed, None));
        assert_eq!(chat.lines(), ["b's"]);
        // Once finished: one last read, then none.
        assert!(chat.frame("b", true, 2.0 * EVERY + 2.0).is_some());
        assert_eq!(chat.next_due(), None);
        assert_eq!(chat.tick(10.0 * EVERY), None);
    }
}
