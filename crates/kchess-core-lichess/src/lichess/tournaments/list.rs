//! The lists: the timeline's tournaments (with the account's teams' arenas and Swiss events),
//! a team's latest events, and the arenas a player made or played.

use super::arena::arena_summary;
use super::swiss::swiss_read;
use super::{RawArena, RawArenaList, RawPlayed, RawSwiss};
use crate::host::Level;
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::client::Lane;
use crate::lichess::decode::Loose;
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{
    PlayedTournament, TournamentList, TournamentStatus, TournamentSummary, TournamentTeam,
    UsageKind,
};

/// A short reason for the Swiss list, never Lichess's raw response. Only a refused login asks
/// to connect again: a 403 for another reason did, and reconnecting changed nothing.
fn team_problem(cause: &CoreError) -> &'static str {
    match cause.kind {
        Some(ErrorKind::Login) => ". Connect the account again to allow it.",
        Some(ErrorKind::RateLimited) => ". Lichess asked to slow down.",
        _ => ".",
    }
}

/// The tournaments of the timeline (`tournaments`). Arenas are listed for everyone; with an
/// account, its teams' upcoming arenas and Swiss events are listed too (signed in), and the teams
/// it leads.
pub async fn tournaments(lichess: &Lichess, account: &str) -> CoreResult<TournamentList> {
    let raw: Loose<RawArenaList> = lichess
        .client()
        .get(
            "/api/tournament",
            &lichess.client().counted(account, UsageKind::Tournament),
        )
        .read_json()
        .await?;
    let RawArenaList {
        started,
        created,
        finished,
    } = raw.0.unwrap_or_default();
    // Recently finished arenas stay on the timeline, faded, for context.
    let mut arenas: Vec<TournamentSummary> = [started, created, finished]
        .into_iter()
        .flat_map(|list| list.0.into_iter().flatten())
        .filter_map(|entry| entry.0.map(arena_summary))
        .collect();
    let mut events = TeamEvents::default();
    let teams = if account.is_empty() {
        Ok(())
    } else {
        team_events(lichess, account, &mut events).await
    };
    let TeamEvents {
        arenas: team_arenas,
        mut swiss,
        led_teams,
        mut problems,
    } = events;
    // A team's arena the public list also has is listed once, as the team's.
    arenas.retain(|arena| !team_arenas.iter().any(|team| team.id == arena.id));
    arenas.extend(team_arenas);
    if let Err(cause) = teams {
        lichess.host().log(
            Level::Warn,
            "tournaments",
            &format!("Could not load teams: {account} {}", cause.message),
        );
        problems.push(format!(
            "Could not load the teams of @{account}{}",
            team_problem(&cause)
        ));
    }
    arenas.sort_by_key(|tournament| tournament.starts_at);
    swiss.sort_by_key(|tournament| tournament.starts_at);
    Ok(TournamentList {
        arenas,
        swiss,
        problems,
        led_teams,
    })
}

/// What the account's teams add to the timeline.
#[derive(Default)]
struct TeamEvents {
    arenas: Vec<TournamentSummary>,
    swiss: Vec<TournamentSummary>,
    led_teams: Vec<TournamentTeam>,
    problems: Vec<String>,
}

/// The upcoming arenas and Swiss events of the account's teams (the first eight teams), and the
/// teams it leads. A team whose events cannot be read adds a problem and the others still load.
async fn team_events(lichess: &Lichess, account: &str, events: &mut TeamEvents) -> CoreResult<()> {
    let teams = super::teams::teams_of(lichess, account, UsageKind::Tournament).await?;
    // Lichess asks for one request at a time; a few teams are plenty.
    for raw_team in teams.into_iter().take(8) {
        let leads = raw_team
            .leaders
            .iter()
            .any(|leader| leader.eq_ignore_ascii_case(account));
        let team = TournamentTeam {
            id: raw_team.id,
            name: raw_team.name,
        };
        if leads {
            events.led_teams.push(team.clone());
        }
        let upcoming = |summary: &TournamentSummary| summary.status != TournamentStatus::Finished;
        // A malformed line fails the team's read as it arrives.
        let outcome = team_swiss(lichess, account, &team.id, Some(&team)).await;
        let swiss_failed = outcome.is_err();
        match outcome {
            Ok(summaries) => events.swiss.extend(summaries.into_iter().filter(upcoming)),
            Err(cause) => {
                lichess.host().log(
                    Level::Warn,
                    "tournaments",
                    &format!("Could not load Swiss events: {} {}", team.id, cause.message),
                );
                events.problems.push(format!(
                    "Could not load Swiss events of {}{}",
                    team.name,
                    team_problem(&cause)
                ));
            }
        }
        let outcome = team_arenas(lichess, account, &team.id, Some(&team)).await;
        match outcome {
            Ok(summaries) => events.arenas.extend(summaries.into_iter().filter(upcoming)),
            Err(cause) => {
                lichess.host().log(
                    Level::Warn,
                    "tournaments",
                    &format!("Could not load team arenas: {} {}", team.id, cause.message),
                );
                // One line a team: a failed Swiss list already named it.
                if swiss_failed {
                    continue;
                }
                events.problems.push(format!(
                    "Could not load arenas of {}{}",
                    team.name,
                    team_problem(&cause)
                ));
            }
        }
    }
    Ok(())
}

/// How many of a team's latest arenas and Swiss events are read.
const TEAM_EVENTS: &str = "10";

/// The latest Swiss events of the team `id` (ten at most), finished ones too, counted against
/// `account`; each names `team` when given. An unreadable event is left out.
pub(crate) async fn team_swiss(
    lichess: &Lichess,
    account: &str,
    id: &str,
    team: Option<&TournamentTeam>,
) -> CoreResult<Vec<TournamentSummary>> {
    let path = format!("/api/team/{}/swiss", path_segment(id));
    lichess
        .client()
        .get(
            &path,
            &lichess.client().counted(account, UsageKind::Tournament),
        )
        .query(&[("max", TEAM_EVENTS)])
        .records("tournament", usize::MAX, |raw: Loose<RawSwiss>| {
            Some(swiss_read(raw.0?, team.cloned()).0)
        })
        .await
}

/// The latest arenas of the team `id` (ten at most), finished ones too, as `team_swiss` reads
/// its Swiss events.
pub(crate) async fn team_arenas(
    lichess: &Lichess,
    account: &str,
    id: &str,
    team: Option<&TournamentTeam>,
) -> CoreResult<Vec<TournamentSummary>> {
    let path = format!("/api/team/{}/arena", path_segment(id));
    lichess
        .client()
        .get(
            &path,
            &lichess.client().counted(account, UsageKind::Tournament),
        )
        .query(&[("max", TEAM_EVENTS)])
        .records("tournament", usize::MAX, |raw: Loose<RawArena>| {
            let mut summary = arena_summary(raw.0?);
            summary.team = team.cloned();
            Some(summary)
        })
        .await
}

/// How many of a player's arenas are listed.
const PLAYER_ARENAS: usize = 30;

/// The arenas `username` made, the last starting first.
pub async fn created_tournaments(
    lichess: &Lichess,
    username: &str,
) -> CoreResult<Vec<TournamentSummary>> {
    let path = format!("/api/user/{}/tournament/created", path_segment(username));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .query(&[("nb", PLAYER_ARENAS.to_string())])
        .lane(Lane::Export)
        .records("tournament", PLAYER_ARENAS, |raw: Loose<RawArena>| {
            raw.0.map(arena_summary)
        })
        .await
}

/// The arenas `username` played, the last first, with their rank, score and performance.
pub async fn played_tournaments(
    lichess: &Lichess,
    username: &str,
) -> CoreResult<Vec<PlayedTournament>> {
    let path = format!("/api/user/{}/tournament/played", path_segment(username));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .query(&[
            ("nb", PLAYER_ARENAS.to_string()),
            ("performance", "true".to_string()),
        ])
        .lane(Lane::Export)
        .records("tournament", PLAYER_ARENAS, |raw: Loose<RawPlayed>| {
            let raw = raw.0?;
            Some(PlayedTournament {
                tournament: arena_summary(raw.tournament),
                rank: raw.player.rank,
                score: raw.player.score,
                games: raw.player.games,
                performance: raw.player.performance,
            })
        })
        .await
}
