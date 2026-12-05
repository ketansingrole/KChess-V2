//! Today's practice: what is due now in each practice that comes back on a schedule, the
//! repertoires' lines, the mistakes from your games, the endgames and the puzzles you missed,
//! counted as each counts them, for Home to list.

use shakmaty::Color;

use crate::library::{Drill, Study};
use crate::training::puzzle::Puzzle;
use crate::training::repetition::{Card, RepertoireSchedule};

/// What `Today::at` reads: the library's studies, their repertoires' schedule and the mistakes
/// it keeps; the endgame drills missed (the core's `runSchedule`, each its drill's id and card);
/// and the puzzles missed (the core's `puzzleSchedule`, soonest first).
pub struct Due<'a> {
    pub studies: &'a [Study],
    pub schedule: &'a RepertoireSchedule,
    pub mistakes: &'a [Drill],
    pub endgames: Vec<(&'a str, &'a Card)>,
    pub puzzles: Vec<(&'a Puzzle, &'a Card)>,
}

/// A repertoire with lines due: its study, the study's name and the side drilled.
#[derive(Clone, Debug, PartialEq)]
pub struct DueRepertoire {
    pub study: String,
    pub name: String,
    pub color: Color,
    pub due: usize,
}

/// What is due now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Today {
    /// The study repertoires with lines due, most first.
    pub repertoires: Vec<DueRepertoire>,
    pub mistakes: usize,
    pub endgames: usize,
    /// The missed puzzles due, the one due longest first.
    pub puzzles: Vec<Puzzle>,
}

impl Today {
    /// What is due at `now`: of the repertoires drilled from a study still saved, in their
    /// schedule; of the mistakes kept; of the endgame drills missed that are the app's drills or
    /// your games' endgames; of the puzzles missed.
    pub fn at(due: &Due<'_>, now: f64) -> Today {
        let mut repertoires: Vec<DueRepertoire> = due
            .schedule
            .0
            .iter()
            .filter_map(|(key, table)| {
                // A study's repertoire is `studyId:color`; an opening's (`opening:…`) is drilled
                // from the explorer's replies, so its lines are not known ahead.
                let (study, color) = key.rsplit_once(':')?;
                let color = match color {
                    "white" => Color::White,
                    "black" => Color::Black,
                    _ => return None,
                };
                let study = due.studies.iter().find(|saved| saved.id == study)?;
                let count = crate::training::repertoire_lines::due_in_study(study, table, now);
                (count > 0).then(|| DueRepertoire {
                    study: study.id.clone(),
                    name: study.name.clone(),
                    color,
                    due: count,
                })
            })
            .collect();
        repertoires.sort_by_key(|repertoire| std::cmp::Reverse(repertoire.due));
        let drills = &crate::training::data::data().endgame_drills;
        Today {
            repertoires,
            mistakes: due
                .mistakes
                .iter()
                .filter(|drill| drill.due_at_ms() <= now)
                .count(),
            // A drill the app no longer has (its id from an older one) cannot be practised.
            endgames: due
                .endgames
                .iter()
                .filter(|(_, card)| card.is_due(now))
                .filter(|(drill, _)| {
                    drill.starts_with("own:") || drills.iter().any(|known| known.id == *drill)
                })
                .count(),
            puzzles: due
                .puzzles
                .iter()
                .filter(|(_, card)| card.is_due(now))
                .map(|(puzzle, _)| (*puzzle).clone())
                .collect(),
        }
    }

    /// Nothing is due.
    pub fn is_empty(&self) -> bool {
        self.repertoires.is_empty()
            && self.mistakes == 0
            && self.endgames == 0
            && self.puzzles.is_empty()
    }

    /// The repertoire lines due, in every repertoire.
    #[cfg(test)]
    pub(crate) fn lines(&self) -> usize {
        self.repertoires
            .iter()
            .map(|repertoire| repertoire.due)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyed::Keyed;
    use crate::training::repetition::DAY_MS;
    use serde_json::json;

    const NOW: f64 = 1_800_000_000_000.0;

    fn due<'a>(
        studies: &'a [Study],
        schedule: &'a RepertoireSchedule,
        mistakes: &'a [Drill],
        missed: &'a [(&'static str, Card)],
        puzzles: &'a [(Puzzle, Card)],
    ) -> Due<'a> {
        Due {
            studies,
            schedule,
            mistakes,
            endgames: missed.iter().map(|(drill, card)| (*drill, card)).collect(),
            puzzles: puzzles
                .iter()
                .map(|(puzzle, card)| (puzzle, card))
                .collect(),
        }
    }

    fn card(due: f64) -> Card {
        Card {
            interval: 0.0,
            ease: 2.5,
            due,
            reps: 0,
            lapses: 1,
        }
    }

    /// A study's repertoire counts its lines due, as Practice → Repertoire does: a line no longer
    /// in the study, a line not due yet, an opening's repertoire and a deleted study's count
    /// for nothing. Mistakes count when due; endgames when their card is, and the drill is one
    /// the app has or your game's; puzzles when their card is.
    #[test]
    fn what_is_due_is_counted_as_each_practice_counts_it() {
        let studies: Vec<Study> = serde_json::from_value(json!([{
            "id": "s1", "name": "1. e4", "pgn": "1. e4 e5 2. Nf3 (2. Bc4) *", "updatedAt": 1,
            "chapters": [{ "id": "c1", "name": "Main", "pgn": "1. e4 e5 2. Nf3 (2. Bc4) *" }],
        }]))
        .expect("a study");
        let mistakes: Vec<Drill> = serde_json::from_value(json!([
            { "id": "due", "fen": "8/8/8/8/8/8/1k6/R3K3 w - - 0 1", "solution": ["a1a8"],
              "judgment": "mistake", "dueAt": NOW - 1.0, "streak": 0, "attempts": 1 },
            { "id": "later", "fen": "8/8/8/8/8/8/1k6/R3K3 w - - 0 1", "solution": ["a1a8"],
              "judgment": "mistake", "dueAt": NOW + DAY_MS, "streak": 1, "attempts": 1 },
        ]))
        .expect("the mistakes");
        let schedule: RepertoireSchedule = Keyed(vec![
            (
                "s1:white".into(),
                Keyed(vec![
                    ("e2e4 e7e5 g1f3".into(), card(NOW - 1.0)),
                    ("e2e4 e7e5 f1c4".into(), card(NOW + DAY_MS)),
                    ("e2e4 c7c5".into(), card(NOW - 1.0)),
                ]),
            ),
            (
                "s1:black".into(),
                Keyed(vec![("e2e4 e7e5 f1c4".into(), card(NOW))]),
            ),
            (
                "opening:Italian Game:white".into(),
                Keyed(vec![("e2e4".into(), card(NOW - 1.0))]),
            ),
            (
                "gone:white".into(),
                Keyed(vec![("e2e4".into(), card(NOW - 1.0))]),
            ),
        ]);
        let missed = [
            ("kr-vs-k", card(NOW)),
            ("kq-vs-k", card(NOW + DAY_MS)),
            ("own:8/8/8/8/8/8/1k6/R3K3 w - - 0 1", card(NOW)),
            ("a-drill-since-removed", card(NOW)),
        ];
        let puzzle = |id: &str| Puzzle {
            id: id.into(),
            fen: "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1".into(),
            last_move: None,
            solution: vec!["d1d8".into()],
            rating: 1500.0,
            themes: Vec::new(),
            plays: None,
            game_id: None,
            variant: crate::variant::Variant::Standard,
        };
        let puzzles = [
            (puzzle("overdue"), card(NOW - DAY_MS)),
            (puzzle("due"), card(NOW)),
            (puzzle("tomorrow"), card(NOW + DAY_MS)),
        ];
        let empty = RepertoireSchedule::default();
        let today = Today::at(&due(&studies, &schedule, &mistakes, &missed, &puzzles), NOW);
        assert_eq!(
            today.repertoires,
            [
                DueRepertoire {
                    study: "s1".into(),
                    name: "1. e4".into(),
                    color: Color::White,
                    due: 1,
                },
                DueRepertoire {
                    study: "s1".into(),
                    name: "1. e4".into(),
                    color: Color::Black,
                    due: 1,
                },
            ]
        );
        assert_eq!((today.lines(), today.mistakes, today.endgames), (2, 1, 2));
        let ids: Vec<&str> = today.puzzles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["overdue", "due"]);
        assert!(!today.is_empty());
        assert!(Today::at(&due(&[], &empty, &[], &[], &[]), NOW).is_empty());
        let only_puzzles = Today::at(&due(&[], &empty, &[], &[], &puzzles), NOW);
        assert!(!only_puzzles.is_empty());
    }
}
