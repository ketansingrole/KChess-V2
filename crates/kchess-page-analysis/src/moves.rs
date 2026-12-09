//! Moving through the tree and changing it: a move played, a line shown, going to a move, its
//! variations, removing or promoting one, loading a position, a PGN or a line, and the board redrawn.

use super::position::{game_over, now_square, position_of};
use super::{AnalysisPage, Tool, practice, review};
use crate::board::{Arrow, Badge, BoardState};
use crate::game::tree::{TreeNode, child_path, move_glyph, moves_of, path_of};
use crate::prefs::ViewPreference;
use crate::theme::Palette;
use gpui_kit::*;
use kchess_domain::variant::Setup;
use shakmaty::{Color, Position as _};

impl AnalysisPage {
    /// Play a move from the position shown; false when it is not kept (not legal there, or a
    /// wrong answer while practising).
    pub(super) fn play(&mut self, uci: &str, cx: &mut Context<Self>) -> bool {
        if let Some(kept) = self.computer_attempt(uci, cx) {
            return kept;
        }
        if let Some(kept) = self.practice_attempt(uci, cx) {
            return kept;
        }
        self.play_move(uci, cx)
    }

    pub(super) fn play_move(&mut self, uci: &str, cx: &mut Context<Self>) -> bool {
        match self.root.add_move(&self.path, uci) {
            Some(next) => {
                self.path = next;
                if !self.quiet_moves {
                    self.move_sound(cx);
                }
                self.changed(cx);
                true
            }
            None => {
                self.redraw(cx);
                false
            }
        }
    }

    /// Show the end of `moves` (UCI) from the start, adding those the tree does not have, as if
    /// played on the board; the moves stop at one that is not legal.
    pub(crate) fn show_line(&mut self, moves: &[String], cx: &mut Context<Self>) {
        let mut path = String::new();
        for uci in moves {
            match self.root.add_move(&path, uci) {
                Some(next) => path = next,
                None => break,
            }
        }
        self.path = path;
        self.changed(cx);
    }

    /// Show the position at `path`.
    ///
    /// Which moves sound, as on Lichess's analysis board: a move played here (board, typed,
    /// spoken, explorer, engine, in `play_move`) and a step one move forward, by → or the wheel,
    /// "next", Shift → or a click on the next move in the list. Stepping back, jumping further
    /// (start, end, a move elsewhere in the list, the review's graph), loading a game, undo and
    /// deleting are silent, so no step plays a clip for a move it did not just show being made.
    pub(super) fn go_to(&mut self, path: &str, cx: &mut Context<Self>) {
        let next = self.root.existing_path(path);
        let forward = moves_of(&next)
            .split_last()
            .is_some_and(|(_, before)| *before == *moves_of(&self.path));
        self.path = next;
        if forward {
            self.move_sound(cx);
        }
        self.changed(cx);
    }

    /// The clip for the move that led to the position shown: a capture's or a quiet move's.
    pub(super) fn move_sound(&self, cx: &mut Context<Self>) {
        let san = &self.node().san;
        if !san.is_empty() {
            crate::sound::move_sound_in(san, self.root.variant(), cx);
        }
    }

    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        let mut moves = moves_of(&self.path);
        moves.pop();
        self.go_to(&path_of(&moves), cx);
    }

    pub fn forward(&mut self, cx: &mut Context<Self>) {
        if let Some(child) = self.node().children.first() {
            let next = child_path(&self.path, &child.uci);
            self.go_to(&next, cx);
        }
    }

    /// Into the first variation from here (Shift →), as Lichess's analysis board does.
    pub(super) fn enter_variation(&mut self, cx: &mut Context<Self>) {
        if let Some(child) = self.node().children.get(1) {
            let next = child_path(&self.path, &child.uci);
            self.go_to(&next, cx);
        }
    }

    /// Out of the variation shown, back to where it branched off (Shift ←).
    pub(super) fn exit_variation(&mut self, cx: &mut Context<Self>) {
        if let Some(fork) = self.root.fork_before(&self.path) {
            self.go_to(&fork, cx);
        }
    }

    /// E shows the explorer, or the moves again.
    pub(super) fn toggle_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = Tool::of(
            &crate::prefs::get(cx)
                .analysis_tool
                .clone()
                .unwrap_or_else(|| "moves".into()),
        );
        let next = if shown == Tool::Explorer {
            Tool::Moves
        } else {
            Tool::Explorer
        };
        crate::prefs::set(cx, ViewPreference::AnalysisTool(Some(next.key().into())));
        window.refresh();
        cx.notify();
    }

    pub fn go_to_start(&mut self, cx: &mut Context<Self>) {
        self.go_to("", cx);
    }

    pub(super) fn go_to_end(&mut self, cx: &mut Context<Self>) {
        let end = self.root.line_end(&self.path);
        self.go_to(&end, cx);
    }

    pub(crate) fn flip(&mut self, cx: &mut Context<Self>) {
        self.orientation = !self.orientation;
        self.changed(cx);
    }

    /// Remove a move and what follows it; the board stays where it was unless that was removed.
    pub(super) fn remove(&mut self, at: &str, cx: &mut Context<Self>) {
        if at.is_empty() {
            return;
        }
        let parent = self.root.delete_at(at);
        if self.path == at || self.path.starts_with(&format!("{at} ")) {
            self.path = parent;
        }
        self.changed(cx);
    }

    pub(super) fn promote_one_level(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.root.promote_one_level(&path);
        self.changed(cx);
    }

    pub(super) fn promote(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        self.root.promote(&path);
        self.changed(cx);
    }

    /// Start again from a position (`load`), or the usual start.
    pub fn load(&mut self, fen: Option<&str>, cx: &mut Context<Self>) {
        self.take_board(TreeNode::new(fen), cx);
        self.changed(cx);
    }

    /// Analyse a position set up in the board editor, facing as it did there.
    /// The board editor's position, in its variant. False when the board cannot take it.
    pub(crate) fn analyse_setup(
        &mut self,
        setup: &Setup,
        orientation: Color,
        cx: &mut Context<Self>,
    ) -> bool {
        let fen = setup.fen.as_str();
        if setup.variant.standard_rules() {
            self.orientation = orientation;
            self.load(Some(fen), cx);
            return true;
        }
        // Another variant opens as a game of it from that position.
        let pgn = format!(
            "[Variant \"{}\"]\n[FEN \"{fen}\"]\n[SetUp \"1\"]\n\n*",
            setup.variant.label()
        );
        let loaded = self.load_pgn(&pgn, cx);
        if loaded {
            self.orientation = orientation;
        }
        loaded
    }

    /// Load a game, opened at its start; refused for a variant this board cannot play.
    pub(super) fn load_pgn(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if !crate::game::pgn_analysable(text) {
            return false;
        }
        let Some(tree) = TreeNode::from_pgn(text) else {
            return false;
        };
        self.take_board(tree, cx);
        self.changed(cx);
        true
    }

    /// Another document takes the board: the open study keeps its last edits and is let go.
    pub(super) fn take_board(&mut self, tree: TreeNode, cx: &mut Context<Self>) {
        self.navigation += 1;
        // After a session that could not be read, the board's new document is saved.
        self.saver.open();
        self.persist_study(cx);
        self.root = tree;
        self.path.clear();
        self.edits.reset(&self.root, "");
        self.clear_evaluations();
        // The study is let go whole, its chapter and saved text with it.
        self.study.clear();
        self.chapter.clear();
        self.study_pgn.clear();
        self.review.origin = None;
        // A review asked for the game before is not this one's.
        self.review.requests.invalidate();
    }

    /* ── Studies ──────────────────────────────────────────────────────── */

    /// Load a line from the starting position, opened at its end (an opening's Analyse).
    pub fn load_line(&mut self, moves: &[String], cx: &mut Context<Self>) {
        let pgn = kchess_domain::pgn::pgn_from_uci(moves);
        // Straight to its end, not by `go_to`: a loaded line of one move is not a move played.
        if self.load_pgn(&pgn, cx) {
            self.path = self.root.line_end("");
            self.changed(cx);
        }
    }

    /// The board shows the position, its last move and the engine's arrows.
    pub(super) fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        // Another move shown: its comment goes in the notes field, which needs the window.
        if self.notes.filled_for.as_deref() != Some(self.path.as_str()) {
            kchess_ui::with_window(cx, Self::sync_notes);
        }
        let node = self.node();
        let position = position_of(self.root.variant(), &node.fen).unwrap_or_default();
        let last_move = now_square(&node.uci, 0..2).zip(now_square(&node.uci, 2..4));
        let mut state = BoardState::of(
            &position,
            self.orientation,
            Some(position.turn()),
            last_move,
        );
        // The glyph you gave the move just played; without one, the review's label on it, then
        // checkmate's "#", then the game's novelty.
        let dark = cx.global::<Palette>().dark;
        let own = move_glyph(node)
            .and_then(|(glyph, _)| review::glyph_look(&glyph, dark))
            .zip(last_move)
            .map(|((glyph, color), (_, to))| Badge {
                square: to,
                glyph,
                color,
            });
        state.drawn = Some(self.drawn_on_node());
        let marks = self.review_marks(cx);
        let mate = state.badge.take();
        let novelty = self.novelty_badge(last_move);
        state.badge = own
            .or_else(|| {
                marks
                    .get(&self.path)
                    .and_then(|mark| mark.classification)
                    .zip(last_move)
                    .map(|(classification, (_, to))| {
                        let (_, glyph, color) =
                            review::classification_look(classification.as_str(), dark);
                        Badge {
                            square: to,
                            glyph,
                            color,
                        }
                    })
            })
            .or(mate)
            .or(novelty);
        // Practising with the computer: the rating of your move, the piece to move once hinted,
        // and none of the engine's arrows.
        if let Some((badge, hint)) = self.computer_shapes(dark) {
            state.badge = badge.or(state.badge);
            state.arrows = Vec::new();
            state.hint = hint;
            self.board
                .update(cx, |board, cx| board.set_state(state, cx));
            cx.notify();
            return;
        }
        // Practising: the game's move in red, to find a better one, and the piece to move once
        // hinted.
        if let Some(practice::PracticeShapes { played, hint }) = self.practice_shapes() {
            state.arrows = played
                .map(|(from, to)| Arrow::brush("red", from, to))
                .into_iter()
                .collect();
            // The piece to move ringed as a puzzle's hint is, which the board also says.
            state.hint = hint;
            self.board
                .update(cx, |board, cx| board.set_state(state, cx));
            cx.notify();
            return;
        }
        let engine_shown = (Self::engine_on(cx) || self.using_cloud(cx))
            && crate::prefs::get(cx).analysis_arrows.unwrap_or(true)
            && game_over(Some(&position)).is_none();
        let threat = self.threat_position().is_some();
        if engine_shown {
            state.arrows = self
                .lines(cx)
                .iter()
                .enumerate()
                // The threat is the opponent's best move, in red.
                .take(if threat { 1 } else { usize::MAX })
                .filter_map(|(rank, line)| {
                    let uci = line.pv.first()?;
                    let (from, to) = (now_square(uci, 0..2)?, now_square(uci, 2..4)?);
                    Some(if threat {
                        Arrow::brush("red", from, to)
                    } else {
                        Arrow::engine(from, to, rank)
                    })
                })
                .collect();
        }
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    /* ── Keys, wheel, menus ───────────────────────────────────────────── */
}
