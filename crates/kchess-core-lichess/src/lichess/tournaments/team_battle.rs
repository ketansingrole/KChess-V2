//! Team battles: an arena's teams, setting them, and their standings.

use serde::de::IgnoredAny;

use super::{RawBattleTeams, RawTeamBattle, RawTeamStandings};
use crate::lichess::accounts::{Lichess, Reply, path_segment};
use crate::lichess::decode::{Entries, each};
use kchess_contracts::error::Result as CoreResult;
use kchess_contracts::types::{TeamBattle, TeamPlayer, TeamStanding, TournamentTeam, UsageKind};

/// A team battle's teams as the contract names them: a team's name, or its id without one.
pub(super) fn team_battle(raw: RawTeamBattle) -> TeamBattle {
    let teams = match raw.teams {
        RawBattleTeams::Named(Entries(teams)) => teams
            .into_iter()
            .map(|(id, name)| TournamentTeam {
                name: name.name().unwrap_or_else(|| id.clone()),
                id,
            })
            .collect(),
        RawBattleTeams::Ids(ids) => ids
            .into_iter()
            .map(|id| TournamentTeam {
                name: id.clone(),
                id,
            })
            .collect(),
    };
    TeamBattle {
        teams,
        nb_leaders: raw.nb_leaders.0,
        join_with: raw.join_with.0.unwrap_or_default(),
    }
}

/// Sets the teams of a team battle `account` made (every team: one left out leaves the battle),
/// and how many leaders of each team score.
pub async fn update_team_battle(
    lichess: &Lichess,
    account: &str,
    id: &str,
    teams: &[String],
    leaders: u64,
) -> CoreResult<Reply<()>> {
    let path = format!("/api/tournament/team-battle/{}", path_segment(id));
    let form = [
        ("teams", teams.join(",")),
        ("nbLeaders", leaders.to_string()),
    ];
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            lichess
                .client()
                .post(&path, &auth)
                .form(&form)
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
}

/// A team battle's teams, best first, with their top players.
pub async fn tournament_teams(lichess: &Lichess, id: &str) -> CoreResult<Vec<TeamStanding>> {
    let path = format!("/api/tournament/{}/teams", path_segment(id));
    let raw: RawTeamStandings = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .read_json()
        .await?;
    Ok(raw
        .teams
        .into_iter()
        .map(|team| TeamStanding {
            rank: team.rank,
            id: team.id.into(),
            score: team.score,
            players: each(&team.players)
                .map(|player| TeamPlayer {
                    name: player.user.name.0.clone(),
                    title: player.user.title.as_ref().map(|title| title.0.clone()),
                    score: player.score.clone(),
                })
                .collect(),
        })
        .collect())
}
