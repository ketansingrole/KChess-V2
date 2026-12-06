//! Leaderboards: a row of an arena's or a Swiss event's standings, and a finished arena's
//! results.

use super::RawStanding;
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::client::Lane;
use crate::lichess::decode::Loose;
use kchess_contracts::error::Result as CoreResult;
use kchess_contracts::types::{TournamentStanding, UsageKind};

/// A leaderboard row.
pub(super) fn standing_of(row: &RawStanding) -> TournamentStanding {
    let (scores, fire) = row.sheet.as_ref().map_or((None, None), |sheet| {
        (
            sheet.scores.as_ref().map(|scores| scores.0.clone()),
            sheet.fire,
        )
    });
    TournamentStanding {
        rank: row.rank.clone(),
        name: row
            .name
            .as_ref()
            .or(row.username.as_ref())
            .map_or_else(|| "?".into(), |name| name.0.clone()),
        title: row.title.as_ref().map(|title| title.0.clone()),
        rating: row.rating.clone(),
        score: row.score.clone().or_else(|| row.points.clone()),
        sheet: scores,
        fire,
        performance: row.performance.clone(),
        team: row.team.as_ref().map(|team| team.0.clone()),
    }
}

/// A finished arena's results, best first: the first `nb` players, with each one's performance.
pub async fn tournament_results(
    lichess: &Lichess,
    id: &str,
    nb: u64,
) -> CoreResult<Vec<TournamentStanding>> {
    let path = format!("/api/tournament/{}/results", path_segment(id));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .query(&[("nb", nb.to_string())])
        .lane(Lane::Export)
        .records("result", usize::MAX, |raw: Loose<RawStanding>| {
            raw.0.as_ref().map(standing_of)
        })
        .await
}
