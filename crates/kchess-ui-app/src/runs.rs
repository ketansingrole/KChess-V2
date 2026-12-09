//! Timed runs as the core keeps them (Puzzle Rush, the practice trainers): a run to save, the
//! best score saved, and the saved runs a page shows (`Records`).

use gpui_kit::Context;
use kchess_contracts::calls;
use kchess_contracts::types::{Keyed, RunInput, RunKind, RunRecord, RunSaved, RunSummary};
use kchess_contracts::{CoreError, Level};

use crate::core::AppCore;
use crate::loading::Epoch;

/// The best score of a variant in a summary.
pub fn best(summary: Option<&RunSummary>, variant: &str) -> Option<f64> {
    Some(summary?.best.get(variant)?.score)
}

/// A page's saved runs of one kind: read when it opens (`runSummary`), then the summary each save
/// answers (`saveRun`). The core answers in any order, so only the latest request's summary is
/// kept: the opening read answered after a save, or one save's answer after the next's, once put
/// back a summary without the later run, and its best score and tick with it.
#[derive(Default)]
pub struct Records {
    summary: Option<RunSummary>,
    requests: Epoch,
}

impl Records {
    /// Records that start from `summary`, already read (a lesson opened from its course).
    pub fn new(summary: Option<RunSummary>) -> Self {
        Self {
            summary,
            requests: Epoch::default(),
        }
    }

    /// The saved runs; `None` until the first answer.
    pub fn summary(&self) -> Option<&RunSummary> {
        self.summary.as_ref()
    }

    /// The best score of a variant in the saved runs.
    pub fn best(&self, variant: &str) -> Option<f64> {
        best(self.summary.as_ref(), variant)
    }

    /// Keep `summary`, a save's answer heard from elsewhere (a lesson's, told to its course
    /// list): reads and saves sent before it no longer count.
    pub fn adopt(&mut self, summary: RunSummary) {
        self.requests.invalidate();
        self.summary = Some(summary);
    }

    /// Read the saved runs of `kind`, unless a later read or save is sent before the answer.
    /// `slot` finds these records in the view again; a failure is logged under `area` and the
    /// summary shown stays.
    pub fn load<V: 'static>(
        &mut self,
        kind: RunKind,
        area: &'static str,
        slot: impl Fn(&mut V) -> &mut Records + 'static,
        cx: &mut Context<V>,
    ) {
        let turn = self.requests.start();
        let summary = cx.global::<AppCore>().lookup(calls::RunSummary { kind });
        let task = cx.spawn(async move |this, cx| match summary.await {
            Ok(summary) => {
                this.update(cx, |view, cx| {
                    let records = slot(view);
                    if records.requests.is_current(turn) {
                        records.summary = Some(summary);
                        cx.notify();
                    }
                })
                .ok();
            }
            Err(cause) => crate::log::write(
                Level::Warn,
                area,
                &format!("Could not load saved runs: {}", cause.message),
            ),
        });
        self.requests.hold(task);
    }

    /// Save a finished run. Its answer is kept, and `saved` hears it (whether the run is a best,
    /// or why it was not saved), only while no later read or save was sent: a later save's answer
    /// holds this run too. A failure is logged under `area`; the summary shown stays.
    pub fn save<V: 'static>(
        &mut self,
        run: RunInput,
        area: &'static str,
        slot: impl Fn(&mut V) -> &mut Records + 'static,
        saved: impl FnOnce(&mut V, Result<RunSaved, CoreError>, &mut Context<V>) + 'static,
        cx: &mut Context<V>,
    ) {
        let turn = self.requests.start();
        let answer = cx.global::<AppCore>().request(calls::SaveRun { run });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            if let Err(cause) = &answer {
                crate::log::write(
                    Level::Warn,
                    area,
                    &format!("Could not save the run: {}", cause.message),
                );
            }
            this.update(cx, |view, cx| {
                let records = slot(view);
                if !records.requests.is_current(turn) {
                    return;
                }
                if let Ok(answer) = &answer {
                    records.summary = Some(answer.summary.clone());
                }
                saved(view, answer, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// One of the numbers, words and flags shown with a run's score.
pub(crate) use kchess_contracts::types::RunDetailValue as Detail;

/// A finished run of `kind` to save, with its detail (each value a number, word or flag: `87.5`,
/// `"white"`, `true`, converted with `.into()`) in the order it is shown.
pub fn input<const N: usize>(
    kind: RunKind,
    variant: impl Into<String>,
    score: f64,
    detail: [(&str, Detail); N],
) -> RunInput {
    RunInput {
        kind,
        variant: variant.into(),
        score,
        detail: Keyed(
            detail
                .into_iter()
                // A number that is not one (NaN) is left out: the core refuses it.
                .filter(|(_, value)| value.as_f64().is_none_or(f64::is_finite))
                .map(|(name, value)| (name.to_string(), value))
                .collect(),
        ),
    }
}

/// A saved run's number `name` (its accuracy, …).
pub fn number(run: &RunRecord, name: &str) -> Option<f64> {
    run.detail.get(name)?.as_f64()
}

/// A saved run's word `name` (the side played, …).
pub fn text<'a>(run: &'a RunRecord, name: &str) -> Option<&'a str> {
    run.detail.get(name)?.as_str()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, Entity};
    use serde_json::json;

    use super::*;

    /// A drill's records as a page keeps them, and what its saves told it.
    struct Drill {
        records: Records,
        bests: Vec<bool>,
    }

    fn summary(total: i64) -> RunSummary {
        RunSummary {
            kind: RunKind::Coordinates,
            best: Keyed::default(),
            recent: Vec::new(),
            total,
        }
    }

    fn drill(cx: &mut gpui_kit::TestAppContext) -> Entity<Drill> {
        cx.new(|_| Drill {
            records: Records::default(),
            bests: Vec::new(),
        })
    }

    fn save(drill: &Entity<Drill>, score: f64, cx: &mut gpui_kit::TestAppContext) {
        drill.update(cx, |drill, cx| {
            drill.records.save(
                input(RunKind::Coordinates, "find", score, []),
                "runs-test",
                |drill: &mut Drill| &mut drill.records,
                |drill, saved, _| drill.bests.push(saved.is_ok_and(|saved| saved.is_best)),
                cx,
            )
        });
    }

}
