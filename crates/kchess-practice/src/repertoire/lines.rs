//! The repertoire as lines: one tree from a study's chapters, its lines and their ids, which
//! line is weakest, and when each is due.

use super::*;

// The lines' rules, shared with Today's practice on Home.
pub(super) use kchess_domain::training::repertoire_lines::{leaves, line_id, study_roots};

/// Whether `a` and `b` are the same move from `fen`: castling written either way is one move,
/// and a rook's move from the king's square is never castling.
pub(super) fn same_move_at(fen: &str, a: &str, b: &str) -> bool {
    kchess_domain::rules::standard_from_fen(fen)
        .is_some_and(|position| kchess_domain::position::same_move(&position, a, b))
}

/// How often the moves at and below a node were missed: the trainer steers towards weak lines.
pub(super) fn weakness(start: &TreeNode, table: Option<&Keyed<serde_json::Number>>) -> f64 {
    let mut total = 0.;
    let mut stack = vec![start];
    while let Some(next) = stack.pop() {
        total += table
            .and_then(|table| table.get(&next.fen))
            .and_then(serde_json::Number::as_f64)
            .unwrap_or(0.);
        stack.extend(next.children.iter());
    }
    total
}

/// One of the nodes, more often those with weak lines below them; `draw` is in [0, 1).
pub(super) fn pick_weak(
    nodes: &[&TreeNode],
    table: Option<&Keyed<serde_json::Number>>,
    draw: f64,
) -> Option<usize> {
    let weights: Vec<f64> = nodes
        .iter()
        .map(|node| 1. + 2. * weakness(node, table))
        .collect();
    let mut pick = draw * weights.iter().sum::<f64>();
    for (index, weight) in weights.iter().enumerate() {
        pick -= weight;
        if pick <= 0. {
            return Some(index);
        }
    }
    (!nodes.is_empty()).then_some(0)
}

/// Whether `path` is `line` or on the way to it.
pub(super) fn leads_to(path: &str, line: &str) -> bool {
    line == path
        || line
            .strip_prefix(path)
            .is_some_and(|rest| rest.starts_with(' '))
}

/// When a line is next due, from now: "in 5 min", "in 3 h", "in 2 days".
pub(super) fn due_in(due: f64, now: f64) -> String {
    let minutes = ((due - now) / 60_000.).ceil().max(1.);
    if minutes < 60. {
        format!("in {minutes} min")
    } else if minutes < 24. * 60. {
        format!("in {} h", (minutes / 60.).round())
    } else {
        let days = (minutes / (24. * 60.)).round();
        format!("in {days} day{}", if days == 1. { "" } else { "s" })
    }
}

/// The panel's line on the schedule: how many lines are due, or when the next one is.
pub(super) fn schedule_text(summary: &repetition::Summary, now: f64) -> Option<String> {
    match (summary.due, summary.next_due) {
        (0, None) => None,
        (0, Some(due)) => Some(format!("Next line due {}", due_in(due, now))),
        (1, _) => Some("1 line due".into()),
        (due, _) => Some(format!("{due} lines due")),
    }
}

/// Whether `color` has a move to play at `node`: a line's last move leaves nothing to play,
/// whoever is on move, and the next line follows.
pub(super) fn to_play(node: &TreeNode, color: Color) -> bool {
    !node.children.is_empty() && kchess_domain::rules::fen_turn(&node.fen) == color
}
