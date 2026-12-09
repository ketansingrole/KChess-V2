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

}
