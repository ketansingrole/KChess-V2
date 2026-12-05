//! The evaluations the board keeps per position, so stepping back and forth shows them at once:
//! which update a position keeps, and when its search need not run again.

use std::collections::{HashMap, VecDeque};

use kchess_contracts::types::{AnalysisReason, AnalysisUpdate};

/// Evaluations by their search's context, the most recent `capacity` of them.
pub(crate) struct Evaluations {
    by_context: HashMap<String, AnalysisUpdate>,
    /// The keys, oldest first.
    order: VecDeque<String>,
    capacity: usize,
}

impl Evaluations {
    pub(crate) fn new(capacity: usize) -> Evaluations {
        Evaluations {
            by_context: HashMap::new(),
            order: VecDeque::new(),
            capacity,
        }
    }

    pub(crate) fn get(&self, context: &str) -> Option<&AnalysisUpdate> {
        self.by_context.get(context)
    }

    pub(crate) fn clear(&mut self) {
        self.by_context.clear();
        self.order.clear();
    }

    /// Keep `update` for its context, unless it has no lines or failed, or what is kept is better:
    /// a completed search by the same engine over one that did not complete, or a deeper one with
    /// as many lines.
    pub(crate) fn remember(&mut self, update: &AnalysisUpdate) {
        let key = update.context.clone();
        let lines = update.lines.len();
        if lines == 0 || update.error.is_some() || update.reason == Some(AnalysisReason::Failed) {
            return;
        }
        if let Some(known) = self.by_context.get(&key) {
            let completed = Some(AnalysisReason::Completed);
            if known.reason == completed
                && update.reason != completed
                && known.engine == update.engine
            {
                return;
            }
            if known.depth > update.depth && known.lines.len() >= lines {
                return;
            }
        }
        self.order.retain(|entry| *entry != key);
        self.order.push_back(key.clone());
        self.by_context.insert(key, update.clone());
        while self.order.len() > self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.by_context.remove(&oldest);
            }
        }
    }

    /// Whether the position of `context` already has a completed search by `engine` with at least
    /// `lines` lines, which a search to the usual depth would only repeat.
    pub(crate) fn settled(&self, context: &str, engine: Option<&str>, lines: usize) -> bool {
        self.get(context).is_some_and(|known| {
            known.reason == Some(AnalysisReason::Completed)
                && Some(known.engine.as_str()) == engine
                && known.lines.len() >= lines
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{AnalysisReason, AnalysisUpdate, Evaluations};
    use kchess_contracts::types::EngineLine;

    /// An update for `context` by `engine` at `depth` with `lines` lines, ended for `reason`.
    fn update(
        context: &str,
        engine: &str,
        depth: f64,
        lines: usize,
        reason: Option<AnalysisReason>,
    ) -> AnalysisUpdate {
        AnalysisUpdate {
            id: 1,
            fen: "fen".into(),
            depth,
            nps: None,
            lines: (1..=lines)
                .map(|rank| EngineLine {
                    rank: rank as u32,
                    depth,
                    cp: Some(20.),
                    mate: None,
                    pv: vec!["e2e4".into()],
                })
                .collect(),
            done: reason.is_some(),
            context: context.into(),
            client_id: None,
            reason,
            engine: engine.into(),
            error: None,
        }
    }

    const DONE: Option<AnalysisReason> = Some(AnalysisReason::Completed);
    const CUT: Option<AnalysisReason> = Some(AnalysisReason::Interrupted);

    #[test]
    fn an_update_is_kept_for_its_position() {
        let mut kept = Evaluations::new(10);
        kept.remember(&update("a", "sf", 12., 3, None));
        assert_eq!(kept.get("a").map(|known| known.depth), Some(12.));
        assert!(kept.get("b").is_none());
    }

    #[test]
    fn an_update_without_lines_or_that_failed_is_not_kept() {
        let mut kept = Evaluations::new(10);
        kept.remember(&update("a", "sf", 12., 0, DONE));
        kept.remember(&update("b", "sf", 12., 3, Some(AnalysisReason::Failed)));
        let mut erred = update("c", "sf", 12., 3, None);
        erred.error = Some("engine crashed".into());
        kept.remember(&erred);
        for context in ["a", "b", "c"] {
            assert!(kept.get(context).is_none(), "{context}");
        }
    }

    #[test]
    fn an_interrupted_search_does_not_replace_a_completed_one_by_the_same_engine() {
        let mut kept = Evaluations::new(10);
        kept.remember(&update("a", "sf", 20., 3, DONE));
        kept.remember(&update("a", "sf", 30., 3, CUT));
        assert_eq!(kept.get("a").map(|known| known.reason), Some(DONE));
        // Another engine's search is its own.
        kept.remember(&update("a", "lichess:x", 30., 3, CUT));
        assert_eq!(
            kept.get("a").map(|known| known.engine.as_str()),
            Some("lichess:x")
        );
    }

    #[test]
    fn a_shallower_search_replaces_a_deeper_one_only_with_more_lines() {
        let mut kept = Evaluations::new(10);
        kept.remember(&update("a", "sf", 20., 1, None));
        kept.remember(&update("a", "sf", 10., 1, None));
        assert_eq!(kept.get("a").map(|known| known.depth), Some(20.));
        kept.remember(&update("a", "sf", 10., 3, None));
        assert_eq!(kept.get("a").map(|known| known.lines.len()), Some(3));
    }

    #[test]
    fn the_oldest_position_is_forgotten_beyond_the_capacity() {
        let mut kept = Evaluations::new(2);
        kept.remember(&update("a", "sf", 10., 1, None));
        kept.remember(&update("b", "sf", 10., 1, None));
        // Seen again, "a" is the most recent.
        kept.remember(&update("a", "sf", 12., 1, None));
        kept.remember(&update("c", "sf", 10., 1, None));
        assert!(kept.get("b").is_none());
        assert!(kept.get("a").is_some() && kept.get("c").is_some());
    }

    #[test]
    fn clearing_forgets_every_position() {
        let mut kept = Evaluations::new(2);
        kept.remember(&update("a", "sf", 10., 1, None));
        kept.clear();
        assert!(kept.get("a").is_none());
        // The order went too: two more fit.
        kept.remember(&update("b", "sf", 10., 1, None));
        kept.remember(&update("c", "sf", 10., 1, None));
        assert!(kept.get("b").is_some() && kept.get("c").is_some());
    }

    #[test]
    fn a_position_is_settled_by_a_completed_search_of_its_engine_with_enough_lines() {
        let mut kept = Evaluations::new(10);
        kept.remember(&update("a", "sf", 26., 3, DONE));
        assert!(kept.settled("a", Some("sf"), 3));
        assert!(kept.settled("a", Some("sf"), 1));
        assert!(
            !kept.settled("a", Some("sf"), 4),
            "more lines are asked for"
        );
        assert!(!kept.settled("a", Some("lichess:x"), 3), "another engine");
        assert!(!kept.settled("a", None, 3), "no engine chosen");
        assert!(!kept.settled("b", Some("sf"), 1), "a position not searched");
        kept.remember(&update("c", "sf", 26., 3, CUT));
        assert!(!kept.settled("c", Some("sf"), 3), "an interrupted search");
    }
}
