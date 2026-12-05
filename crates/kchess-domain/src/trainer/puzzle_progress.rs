//! What a training attempt counts as, and the day streak derived from the attempt log.
//!
//! The puzzle session (`puzzle_session`) classifies each attempt for its tally, and the puzzle
//! service (`crates/kchess-core/src/puzzles`) classifies it again when it stores it, so the log and
//! the session agree. Rated Lichess results stay binary; these outcomes are local only.

use serde::{Deserialize, Serialize};

use crate::training::repetition::{self, Card, DAY_MS};

/// How an attempt went. Each player move of the solution is scored by the first try at it, so a
/// mistake does not end the scoring: wrong, right, wrong on a 3-move puzzle is 1 found, 2 wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Every player move found, no hint.
    Solved,
    /// Every player move found after asking for a hint.
    Hinted,
    /// Some player moves found at the first try, others missed.
    Partial,
    /// No player move found at the first try.
    Missed,
    /// The solution was shown before any wrong move.
    Revealed,
}

impl Outcome {
    pub fn name(self) -> &'static str {
        match self {
            Outcome::Solved => "solved",
            Outcome::Hinted => "hinted",
            Outcome::Partial => "partial",
            Outcome::Missed => "missed",
            Outcome::Revealed => "revealed",
        }
    }

    pub fn parse(name: &str) -> Option<Outcome> {
        [
            Outcome::Solved,
            Outcome::Hinted,
            Outcome::Partial,
            Outcome::Missed,
            Outcome::Revealed,
        ]
        .into_iter()
        .find(|outcome| outcome.name() == name)
    }

    /// A solved puzzle, with or without a hint: what the day streak counts.
    pub(crate) fn solved(self) -> bool {
        matches!(self, Outcome::Solved | Outcome::Hinted)
    }
}

/// The facts of a finished attempt.
#[derive(Clone, Copy, Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub win: bool,
    /// The solution was shown.
    #[serde(default)]
    pub revealed: bool,
    /// A hint was asked for at some point before the verdict.
    #[serde(default)]
    pub hinted: bool,
    /// Player moves right at the first try.
    #[serde(default)]
    pub found: u32,
    /// Player moves wrong at the first try (each counts once, however many tries followed).
    #[serde(default)]
    pub wrong: u32,
    /// Player moves in the solution.
    #[serde(default)]
    pub total: u32,
}

/// A win (every move right at the first try) is solved, with or without a
/// hint; otherwise a reveal before any wrong move is revealed, and an attempt with a wrong move is
/// partial when some move was found at the first try, else missed.
pub fn classify(verdict: &Verdict) -> Outcome {
    if verdict.win {
        return if verdict.hinted {
            Outcome::Hinted
        } else {
            Outcome::Solved
        };
    }
    if verdict.revealed && verdict.wrong == 0 {
        return Outcome::Revealed;
    }
    if verdict.found > 0 {
        Outcome::Partial
    } else {
        Outcome::Missed
    }
}

/// Player moves found and tried by an attempt, first tries only. A solve finds them all (a mate other
/// than the solution's can end it early); moves never tried (shown, or left) count as neither.
pub fn moves(outcome: Outcome, verdict: &Verdict) -> (u32, u32) {
    if outcome.solved() {
        let all = verdict.total.max(verdict.found);
        return (all, all);
    }
    (verdict.found, verdict.found + verdict.wrong)
}

pub(crate) use crate::calendar::day_number;

/// The day streak: consecutive calendar days with a solved puzzle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DayStreak {
    /// Ending today, or yesterday while today has no solve yet; 0 once a day was missed.
    pub current: u32,
    /// The longest run ever.
    pub best: u32,
}

/// The streak of `days` (days with a solve, in any order, repeats allowed) as of
/// `today`. Unreadable days are ignored; days after `today` (a clock moved back) end no run.
pub fn day_streak<'a>(days: impl IntoIterator<Item = &'a str>, today: &str) -> DayStreak {
    let mut numbers: Vec<i64> = days.into_iter().filter_map(day_number).collect();
    numbers.sort_unstable();
    numbers.dedup();
    let mut streak = DayStreak::default();
    let mut run = 0u32;
    let mut previous: Option<i64> = None;
    for &day in &numbers {
        run = if previous == Some(day - 1) {
            run + 1
        } else {
            1
        };
        streak.best = streak.best.max(run);
        previous = Some(day);
    }
    let Some(today) = day_number(today) else {
        return streak;
    };
    // The run that reaches today or yesterday, counted back from its last day.
    let Some(end) = [today, today - 1]
        .into_iter()
        .find(|day| numbers.binary_search(day).is_ok())
    else {
        return streak;
    };
    streak.current = (0..)
        .take_while(|back| numbers.binary_search(&(end - back)).is_ok())
        .count() as u32;
    streak
}

/// When a missed puzzle comes back: the spaced-repetition card its attempts leave, `(outcome,
/// at)` oldest first, a solve (with or without a hint) answered right and anything else wrong.
/// A miss brings the puzzle back the next day, not at once; solved then, it comes back a day
/// later, then six, then further apart. None for a puzzle never missed.
pub fn review_card(attempts: impl IntoIterator<Item = (Outcome, f64)>) -> Option<Card> {
    let mut missed = false;
    let mut card = repetition::replay(attempts.into_iter().map(|(outcome, at)| {
        missed |= !outcome.solved();
        (outcome.solved(), at)
    }))?;
    if !missed {
        return None;
    }
    // Only a lapse leaves no right answers in a row.
    if card.reps == 0 {
        card.due += DAY_MS;
    }
    Some(card)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(win: bool, revealed: bool, hinted: bool, found: u32, total: u32) -> Verdict {
        let wrong = if win || revealed { 0 } else { 1 };
        Verdict {
            win,
            revealed,
            hinted,
            found,
            wrong,
            total,
        }
    }

    #[test]
    fn scores_every_move_by_its_first_try() {
        // Wrong on the first move, right on the second, wrong on the third.
        let mixed = Verdict {
            found: 1,
            wrong: 2,
            total: 3,
            ..Verdict::default()
        };
        assert_eq!(classify(&mixed), Outcome::Partial);
        assert_eq!(moves(classify(&mixed), &mixed), (1, 3));
        let all_wrong = Verdict {
            wrong: 3,
            total: 3,
            ..Verdict::default()
        };
        assert_eq!(classify(&all_wrong), Outcome::Missed);
        assert_eq!(moves(classify(&all_wrong), &all_wrong), (0, 3));
        // A mistake then the solution shown: the moves shown were never tried.
        let shown = Verdict {
            revealed: true,
            wrong: 1,
            total: 3,
            ..Verdict::default()
        };
        assert_eq!(classify(&shown), Outcome::Missed);
        assert_eq!(moves(classify(&shown), &shown), (0, 1));
    }

    #[test]
    fn counts_moves_found_and_tried() {
        let partial = verdict(false, false, false, 3, 5);
        assert_eq!(moves(classify(&partial), &partial), (3, 4));
        let missed = verdict(false, false, false, 0, 2);
        assert_eq!(moves(classify(&missed), &missed), (0, 1));
        let revealed = verdict(false, true, false, 1, 3);
        assert_eq!(moves(classify(&revealed), &revealed), (1, 1));
        // A mate other than the solution's can end a puzzle early: it is still every move.
        let solved = verdict(true, false, false, 2, 3);
        assert_eq!(moves(classify(&solved), &solved), (3, 3));
    }

    #[test]
    fn streak_survives_until_today_ends_and_breaks_on_a_missed_day() {
        let days = ["2026-10-16", "2026-10-17", "2026-10-18"];
        // Nothing solved yet today: yesterday's run still stands.
        assert_eq!(day_streak(days, "2026-10-19").current, 3);
        // A whole day without a solve ends it; the best run is kept.
        assert_eq!(
            day_streak(days, "2026-10-20"),
            DayStreak {
                current: 0,
                best: 3
            }
        );
        let gap = [
            "2026-10-14",
            "2026-10-15",
            "2026-10-17",
            "2026-10-18",
            "2026-10-19",
        ];
        assert_eq!(
            day_streak(gap, "2026-10-19"),
            DayStreak {
                current: 3,
                best: 3
            }
        );
        assert_eq!(day_streak([], "2026-10-19"), DayStreak::default());
        assert_eq!(day_streak(["junk"], "2026-10-19"), DayStreak::default());
    }
    #[test]
    fn outcomes_are_stored_by_name() {
        let all = [
            (Outcome::Solved, "solved"),
            (Outcome::Hinted, "hinted"),
            (Outcome::Partial, "partial"),
            (Outcome::Missed, "missed"),
            (Outcome::Revealed, "revealed"),
        ];
        for (outcome, name) in all {
            assert_eq!(outcome.name(), name);
            assert_eq!(Outcome::parse(name), Some(outcome));
        }
        assert_eq!(Outcome::parse("won"), None);
        assert_eq!(Outcome::parse(""), None);
    }

    /// A missed puzzle is due the next day, not at once; solved then, a day after that, then
    /// six; missed again, the next day again. A puzzle only ever solved has no card.
    #[test]
    fn a_missed_puzzle_comes_back_the_next_day_then_further_apart() {
        const DAY: f64 = DAY_MS;
        let t = 1_800_000_000_000.0;
        let due = |attempts: &[(Outcome, f64)]| {
            review_card(attempts.iter().copied()).map(|card| (card.due, card.reps, card.lapses))
        };
        assert_eq!(due(&[(Outcome::Missed, t)]), Some((t + DAY, 0, 1)));
        assert_eq!(due(&[(Outcome::Revealed, t)]), Some((t + DAY, 0, 1)));
        let solved_next_day = [(Outcome::Partial, t), (Outcome::Solved, t + DAY)];
        assert_eq!(due(&solved_next_day), Some((t + 2.0 * DAY, 1, 1)));
        let twice = [
            (Outcome::Partial, t),
            (Outcome::Solved, t + DAY),
            (Outcome::Hinted, t + 2.0 * DAY),
        ];
        assert_eq!(due(&twice), Some((t + 8.0 * DAY, 2, 1)));
        let again = [
            (Outcome::Missed, t),
            (Outcome::Solved, t + DAY),
            (Outcome::Missed, t + 2.0 * DAY),
        ];
        assert_eq!(due(&again), Some((t + 3.0 * DAY, 0, 2)));
        assert_eq!(
            due(&[(Outcome::Solved, t), (Outcome::Hinted, t + DAY)]),
            None
        );
        assert_eq!(due(&[]), None);
    }
}
