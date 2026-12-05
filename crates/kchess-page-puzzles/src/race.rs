//! A Lichess puzzle race's results, opened from a lichess.org/racer link: the racers, best score
//! first. Races are played on lichess.org; KChess shows how one went.

use super::*;
use kchess_contracts::check::RacerId;
use kchess_contracts::types::PuzzleRace;

pub(crate) struct RaceResults {
    id: String,
    /// None until read.
    race: Option<PuzzleRace>,
    loading: crate::loading::Loading,
    /// Reads the results again once the race read while running has finished.
    at_finish: Option<Task<()>>,
}

impl RaceResults {
    pub(crate) fn new(id: String, cx: &mut Context<Self>) -> RaceResults {
        let mut results = RaceResults {
            id,
            race: None,
            loading: crate::loading::Loading::default(),
            at_finish: None,
        };
        results.load(cx);
        results
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let race = cx.global::<AppCore>().request(calls::PuzzleRace {
            id: RacerId(self.id.clone()),
        });
        self.loading.load(
            cx,
            "puzzles",
            |this: &mut Self| &mut this.loading,
            race,
            |this, answer, cx| {
                if let Ok(race) = answer {
                    // Still running: read again as it finishes, for the final scores. The
                    // standings of the moment once stayed as its result.
                    this.at_finish = until_finish(&race).map(|left| {
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(left).await;
                            this.update(cx, |this, cx| this.load(cx)).ok();
                        })
                    });
                    this.race = Some(race);
                }
            },
        );
        cx.notify();
    }
}

/// Whether the race is still being run, by this computer's clock.
fn racing(race: &PuzzleRace) -> bool {
    race.finishes_at > now_ms()
}

/// How long until a race still running has finished and Lichess has its last scores: a second
/// past its end.
fn until_finish(race: &PuzzleRace) -> Option<std::time::Duration> {
    let left = race
        .finishes_at
        .checked_sub(now_ms())
        .filter(|left| *left > 0)?;
    Some(std::time::Duration::from_millis(
        u64::try_from(left)
            .unwrap_or(u64::MAX)
            .saturating_add(1_000),
    ))
}

/// This computer's clock, in milliseconds.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

impl Render for RaceResults {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let body = v_flex().id("puzzle-race").test_support().gap(px(8.));
        if let Some(error) = self.loading.error() {
            return body.child(widgets::retry_line(
                "puzzle-race-retry",
                error.clone(),
                palette.error,
                cx.listener(|this, _, _, cx| this.load(cx)),
            ));
        }
        let Some(race) = &self.race else {
            return body.child(widgets::loading_rows(
                "puzzle-race-loading",
                "Loading…",
                4,
                &palette,
            ));
        };
        let me = crate::accounts::handle(cx)
            .read(cx)
            .active(cx)
            .unwrap_or_default()
            .to_lowercase();
        let rows: Vec<widgets::Standing> = race
            .players
            .iter()
            .enumerate()
            .map(|(index, player)| widgets::Standing {
                rank: u32::try_from(index + 1).unwrap_or(u32::MAX),
                title: None,
                name: player.name.clone(),
                rating: None,
                detail: None,
                score: player.score.to_string().into(),
                hot: false,
                mine: player.user && player.name.to_lowercase() == me,
                team: false,
            })
            .collect();
        let users: std::collections::HashSet<String> = race
            .players
            .iter()
            .filter(|player| player.user)
            .map(|player| player.name.clone())
            .collect();
        let running = racing(race);
        body.child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(widgets::hint(
                    format!(
                        "{} puzzles{}",
                        race.puzzles,
                        if running { " · racing now" } else { "" }
                    ),
                    &palette,
                ))
                .when(running, |line| {
                    line.child(
                        widgets::text_button("puzzle-race-refresh")
                            .label("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    )
                }),
        )
        .when(rows.is_empty(), |body| {
            body.child(widgets::hint("Nobody raced", &palette))
        })
        .children(
            widgets::standings_rows_linked(
                "puzzle-race-player",
                &rows,
                move |row| users.contains(&row.name),
                &palette,
            )
            .zip(&rows)
            .enumerate()
            .map(|(index, (line, row))| {
                div()
                    .id(("puzzle-race-row", index))
                    .test_support()
                    .aria_label(SharedString::from(format!(
                        "{}. {}, {}",
                        row.rank, row.name, row.score
                    )))
                    .child(line)
            }),
        )
    }
}
