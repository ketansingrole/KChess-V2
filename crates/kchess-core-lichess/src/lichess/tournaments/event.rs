//! One tournament as its player meets it: read with the account's place, joined, left, ended,
//! and its games.

use serde::de::IgnoredAny;
use tokio_util::sync::CancellationToken;

use super::arena::arena_detail;
use super::swiss::swiss_detail;
use super::system_path;
use crate::lichess::accounts::{Lichess, Reply, path_segment};
use crate::lichess::client::Lane;
use kchess_contracts::error::Result as CoreResult;
use kchess_contracts::types::{TournamentDetail, TournamentSystem, UsageKind};

/// One tournament with its leaderboard (`tournament`). As `account` it also says whether you are
/// in it, when the account has a login; without one the answer is anonymous.
pub async fn tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    page: u32,
) -> CoreResult<TournamentDetail> {
    Ok(tournament_signed(lichess, system, id, account, page)
        .await?
        .0)
}

/// `tournament`, and whether it was asked with the account's login: only then does its missing
/// place (`me`) say the account is not in it.
pub async fn tournament_signed(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    page: u32,
) -> CoreResult<(TournamentDetail, bool)> {
    let auth = lichess.optional_login(account, UsageKind::Tournament).await;
    let detail = if system == TournamentSystem::Arena {
        arena_detail(lichess, id, page, &auth).await
    } else {
        swiss_detail(lichess, id, &auth).await
    }?;
    Ok((detail, auth.signed()))
}

/// Joins a tournament as `account`. An arena is joined with pairing as soon as
/// possible; the password is sent only when given, and the team a team battle is joined with
/// (Lichess refuses a first join of one without it: "Missing team"). `NeedsReconnect` when the
/// login is missing or lacks the tournament permission.
pub async fn join_tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    password: Option<&str>,
    team: Option<&str>,
) -> CoreResult<Reply<()>> {
    let team = team
        .filter(|team| !team.is_empty() && system == TournamentSystem::Arena)
        .map(str::to_string);
    let path = format!("/api/{}/{}/join", system_path(system), path_segment(id));
    let password = password
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let pair_me = (system == TournamentSystem::Arena).then(|| "true".to_string());
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            let mut form: Vec<(&str, &str)> = Vec::new();
            if let Some(password) = password.as_deref() {
                form.push(("password", password));
            }
            if let Some(pair_me) = pair_me.as_deref() {
                form.push(("pairMeAsap", pair_me));
            }
            if let Some(team) = team.as_deref() {
                form.push(("team", team));
            }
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

/// Withdraws `account` from a tournament.
pub async fn leave_tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
) -> CoreResult<Reply<()>> {
    let path = format!("/api/{}/{}/withdraw", system_path(system), path_segment(id));
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            lichess
                .client()
                .post(&path, &auth)
                .form::<&str, &str>(&[])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
}

/// Ends an arena or a Swiss event `account` made.
pub async fn terminate_tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
) -> CoreResult<Reply<()>> {
    let path = format!(
        "/api/{}/{}/terminate",
        system_path(system),
        path_segment(id)
    );
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            lichess
                .client()
                .post(&path, &auth)
                .form::<&str, &str>(&[])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
}

/// The games of an arena or Swiss event as PGN, handed to `on_text` as they arrive, with each
/// move's clock, the evals of the games Lichess analysed and the openings named.
pub async fn tournament_games(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    cancel: &CancellationToken,
    on_text: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
) -> CoreResult<()> {
    let path = format!("/api/{}/{}/games", system_path(system), path_segment(id));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Games))
        .query(&[("clocks", "true"), ("evals", "true"), ("opening", "true")])
        .accept("application/x-chess-pgn")
        .lane(Lane::Export)
        .cancel(cancel)
        .chunks(on_text)
        .await
}
