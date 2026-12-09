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

}
