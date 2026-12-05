//! Lichess teams: a player's teams, finding teams, one team with its events and members, joining
//! and leaving, the messages leaders send their teams, and the leaders' tools (join requests,
//! removing a member, a message to every member).
//!
//! Lichess's answers are read into typed shapes (`decode`): a required key must be present and
//! well typed, an optional key may be absent or null, and unknown keys pass. A list skips the
//! entries it cannot read. Every write is sent once: nothing here is retried. An answer to a join
//! request and a message to the team, whose outcome is unknown, are settled from what Lichess
//! holds (`settle`): sent again, the answer is refused as gone and the message as a duplicate, so
//! KChess said they failed when they had not. 2026-12-03, `simulation::teams`.

use serde::Deserialize;
use serde::de::IgnoredAny;

use super::accounts::{Lichess, Reply, path_segment};
use super::client::{Auth, Lane};
use super::decode::{List, Loose, Millis, Text, each};
use super::settle::{outcome_unknown, settle};
use super::tournaments::{team_arenas, team_swiss};
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{
    LichessTeam, TeamJoinRequest, TeamList, TeamMember, TeamUpdate, TeamUpdatePage,
    TournamentSummary, TournamentTeam, UsageKind,
};

/// The most members Lichess sends of a team.
pub(crate) const TEAM_MEMBERS: usize = 5000;

/* ── Lichess's shapes ──────────────────────────────────────────────────── */

/// `{ id, name, … }`: a player as a team names them.
#[derive(Deserialize)]
struct RawLightUser {
    name: Text<40>,
}

/// `{ id, name }`: a team as a message names it.
#[derive(Deserialize)]
struct RawLightTeam {
    id: Text<60>,
    name: Text<120>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTeam {
    id: Text<60>,
    name: Text<120>,
    #[serde(default)]
    description: Option<String>,
    /// The first leader, as older answers name them.
    #[serde(default)]
    leader: Loose<RawLightUser>,
    #[serde(default)]
    leaders: List<RawLightUser>,
    #[serde(default)]
    nb_members: Option<u64>,
    #[serde(default)]
    open: Option<bool>,
    #[serde(default)]
    joined: Option<bool>,
    #[serde(default)]
    requested: Option<bool>,
}

impl RawTeam {
    /// The team; `signed` when asked with a login, the only answer that says whether the account
    /// is in it.
    fn read(self, signed: bool) -> LichessTeam {
        let mut leaders: Vec<String> = each(&self.leaders)
            .map(|leader| leader.name.0.clone())
            .collect();
        if let Some(first) = self.leader.0
            && !leaders
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&first.name))
        {
            leaders.insert(0, first.name.0);
        }
        LichessTeam {
            id: self.id.0,
            name: self.name.0,
            description: self.description.filter(|text| !text.trim().is_empty()),
            leaders,
            nb_members: self.nb_members.unwrap_or(0),
            open: self.open.unwrap_or(false),
            joined: signed.then(|| self.joined.unwrap_or(false)),
            requested: signed.then(|| self.requested.unwrap_or(false)),
        }
    }
}

/// Lichess's paginator: one page of results, and how many there are.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", bound = "T: serde::de::DeserializeOwned")]
struct RawPager<T> {
    current_page: u32,
    current_page_results: List<T>,
    nb_results: u64,
    nb_pages: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMember {
    name: Text<40>,
    #[serde(default)]
    title: Option<Text<8>>,
    #[serde(default)]
    joined_team_at: Option<Millis>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRequest {
    user_id: Text<40>,
    date: Millis,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize)]
struct RawRequestUser {
    username: Text<40>,
}

#[derive(Deserialize)]
struct RawRequestWithUser {
    request: RawRequest,
    #[serde(default)]
    user: Loose<RawRequestUser>,
}

#[derive(Deserialize)]
struct RawMessage {
    id: Text<20>,
    date: Millis,
    sender: RawLightUser,
    #[serde(default)]
    team: Loose<RawLightTeam>,
    text: String,
}

#[derive(Deserialize)]
struct RawUpdate {
    msg: RawMessage,
    seen: bool,
}

#[derive(Deserialize)]
struct RawUpdates {
    updates: RawPager<RawUpdate>,
}

/* ── The calls ─────────────────────────────────────────────────────────── */

/// The teams `username` is in (`GET /api/team/of/{username}`), counted as `kind` against them.
/// Lichess lists them only to signed-in apps: with the player's own login when it has one, and a
/// rejected login falls back to asking anonymously.
pub async fn teams_of(
    lichess: &Lichess,
    username: &str,
    kind: UsageKind,
) -> CoreResult<Vec<LichessTeam>> {
    let path = format!("/api/team/of/{}", path_segment(username));
    let teams: Loose<Vec<Loose<RawTeam>>> = lichess
        .as_owner(username, kind, |auth| {
            let path = &path;
            async move { lichess.client().get(path, &auth).read_json().await }
        })
        .await?;
    let teams = teams
        .0
        .ok_or_else(|| CoreError::new("Lichess sent an unreadable team list."))?;
    Ok(teams
        .into_iter()
        .filter_map(|team| Some(team.0?.read(false)))
        .collect())
}

/// Teams whose name matches `text` (`GET /api/team/search`), or the most popular ones when it is
/// empty (`GET /api/team/all`): page `page`, from 1.
pub async fn search_teams(lichess: &Lichess, text: &str, page: u32) -> CoreResult<TeamList> {
    let auth = lichess.anonymous(UsageKind::Profile);
    let page = page.max(1).to_string();
    let request = if text.is_empty() {
        lichess
            .client()
            .get("/api/team/all", &auth)
            .query(&[("page", page.as_str())])
    } else {
        lichess
            .client()
            .get("/api/team/search", &auth)
            .query(&[("text", text), ("page", page.as_str())])
    };
    let raw: RawPager<RawTeam> = request.read_json().await?;
    Ok(TeamList {
        teams: raw
            .current_page_results
            .0
            .into_iter()
            .flatten()
            .filter_map(|team| Some(team.0?.read(false)))
            .collect(),
        page: raw.current_page,
        pages: raw.nb_pages,
        total: raw.nb_results,
    })
}

/// One team (`GET /api/team/{id}`). As `account`, with its login when it has one, it also says
/// whether the account is a member or asked to join.
pub async fn team(lichess: &Lichess, id: &str, account: &str) -> CoreResult<LichessTeam> {
    let auth = lichess.optional_login(account, UsageKind::Profile).await;
    let signed = auth.signed();
    let raw: RawTeam = lichess
        .client()
        .get(&format!("/api/team/{}", path_segment(id)), &auth)
        .read_json()
        .await?;
    Ok(raw.read(signed))
}

/// A team's latest arenas and Swiss events, ten of each, the latest to start first.
pub async fn team_tournaments(lichess: &Lichess, id: &str) -> CoreResult<Vec<TournamentSummary>> {
    let mut events = team_arenas(lichess, "", id, None).await?;
    events.extend(team_swiss(lichess, "", id, None).await?);
    events.sort_by_key(|event| std::cmp::Reverse(event.starts_at));
    Ok(events)
}

/// A team's members, the latest to join first (`GET /api/team/{id}/users`, at most 5,000). As
/// `account`, with its login when it has one: Lichess lists a private team's members only to
/// them.
pub async fn team_members(
    lichess: &Lichess,
    id: &str,
    account: &str,
) -> CoreResult<Vec<TeamMember>> {
    let auth = lichess.optional_login(account, UsageKind::Profile).await;
    lichess
        .client()
        .get(&format!("/api/team/{}/users", path_segment(id)), &auth)
        .lane(Lane::Export)
        .records("member", TEAM_MEMBERS, |raw: Loose<RawMember>| {
            let raw = raw.0?;
            Some(TeamMember {
                name: raw.name.0,
                title: raw.title.map(|title| title.0),
                joined_at: raw.joined_team_at.map(|at| at.0),
            })
        })
        .await
}

/// Joins a team as `account` (`POST /team/{id}/join`): `message` for a team whose leaders review
/// who joins, `password` for one that has one, each sent only when given.
pub async fn join_team(
    lichess: &Lichess,
    account: &str,
    id: &str,
    message: Option<&str>,
    password: Option<&str>,
) -> CoreResult<Reply<bool>> {
    let mut form: Vec<(&str, &str)> = Vec::new();
    if let Some(message) = message {
        form.push(("message", message));
    }
    if let Some(password) = password.filter(|password| !password.is_empty()) {
        form.push(("password", password));
    }
    write(
        lichess,
        account,
        format!("/team/{}/join", path_segment(id)),
        &form,
    )
    .await
}

/// Leaves a team as `account` (`POST /team/{id}/quit`).
pub async fn leave_team(lichess: &Lichess, account: &str, id: &str) -> CoreResult<Reply<bool>> {
    write(
        lichess,
        account,
        format!("/team/{}/quit", path_segment(id)),
        &[],
    )
    .await
}

/// The messages leaders sent `account`'s teams (`GET /team/updates`), or the team `team`'s
/// (`GET /team/updates/{team}`): page `page`, from 1.
pub async fn team_updates(
    lichess: &Lichess,
    account: &str,
    team: Option<&str>,
    page: u32,
) -> CoreResult<Reply<TeamUpdatePage>> {
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            updates_page(lichess, &auth, team, page).await
        })
        .await
}

/// `team_updates` with the account's login.
async fn updates_page(
    lichess: &Lichess,
    auth: &Auth,
    team: Option<&str>,
    page: u32,
) -> CoreResult<TeamUpdatePage> {
    let path = match team {
        Some(team) => format!("/team/updates/{}", path_segment(team)),
        None => "/team/updates".to_string(),
    };
    let page = page.max(1).to_string();
    let raw: RawUpdates = lichess
        .client()
        .get(&path, auth)
        .query(&[("page", page.as_str())])
        .read_json()
        .await?;
    Ok(TeamUpdatePage {
        updates: raw
            .updates
            .current_page_results
            .0
            .into_iter()
            .flatten()
            .filter_map(|update| {
                let RawUpdate { msg, seen } = update.0?;
                Some(TeamUpdate {
                    id: msg.id.0,
                    team: msg.team.0.map(|team| TournamentTeam {
                        id: team.id.0,
                        name: team.name.0,
                    }),
                    sender: msg.sender.name.0,
                    text: msg.text,
                    date: msg.date.0,
                    seen,
                })
            })
            .collect(),
        page: raw.updates.current_page,
        pages: raw.updates.nb_pages,
    })
}

/// The requests to join a team `account` leads, waiting for an answer
/// (`GET /api/team/{id}/requests`).
pub async fn team_requests(
    lichess: &Lichess,
    account: &str,
    id: &str,
) -> CoreResult<Reply<Vec<TeamJoinRequest>>> {
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            requests(lichess, &auth, id).await
        })
        .await
}

/// `team_requests` with the account's login.
async fn requests(lichess: &Lichess, auth: &Auth, id: &str) -> CoreResult<Vec<TeamJoinRequest>> {
    let path = format!("/api/team/{}/requests", path_segment(id));
    let raw: Vec<Loose<RawRequestWithUser>> = lichess.client().get(&path, auth).read_json().await?;
    Ok(raw
        .into_iter()
        .filter_map(|entry| {
            let RawRequestWithUser { request, user } = entry.0?;
            Some(TeamJoinRequest {
                name: user.0.map_or(request.user_id.0, |user| user.username.0),
                message: request.message.filter(|text| !text.trim().is_empty()),
                date: request.date.0,
            })
        })
        .collect())
}

/// Lets `username` into a team `account` leads (`POST /api/team/{id}/request/{user}/accept`), or
/// turns them down (`…/decline`). An answer whose outcome is unknown was given once the request
/// no longer waits.
pub async fn answer_team_request(
    lichess: &Lichess,
    account: &str,
    id: &str,
    username: &str,
    accept: bool,
) -> CoreResult<Reply<bool>> {
    let path = format!(
        "/api/team/{}/request/{}/{}",
        path_segment(id),
        path_segment(username),
        if accept { "accept" } else { "decline" }
    );
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            let sent = lichess
                .client()
                .post(&path, &auth)
                .read_json::<IgnoredAny>()
                .await;
            match sent {
                Ok(_) => Ok(true),
                Err(cause) if outcome_unknown(&cause) => {
                    let unsure = "Lichess may have answered this request. Check the requests \
                                  before answering again.";
                    settle(cause, unsure, || async {
                        let waiting = requests(lichess, &auth, id).await?;
                        let answered = !waiting
                            .iter()
                            .any(|request| request.name.eq_ignore_ascii_case(username));
                        Ok(answered.then_some(true))
                    })
                    .await
                }
                Err(cause) => Err(cause),
            }
        })
        .await
}

/// Removes `username` from a team `account` leads (`POST /api/team/{id}/kick/{user}`).
pub async fn kick_team_member(
    lichess: &Lichess,
    account: &str,
    id: &str,
    username: &str,
) -> CoreResult<Reply<bool>> {
    let path = format!(
        "/api/team/{}/kick/{}",
        path_segment(id),
        path_segment(username)
    );
    write(lichess, account, path, &[]).await
}

/// How far apart this machine's clock and Lichess's may be, for the message a lost answer sent.
const CLOCK_SKEW_MS: i64 = 5 * 60_000;

/// Sends every member of a team `account` leads `text` (`POST /team/{id}/pm-all`). One whose
/// outcome is unknown was sent once the team's latest messages hold it, from the account and as
/// recent; reading them marks that page read for the account, as Lichess does.
pub async fn message_team(
    lichess: &Lichess,
    account: &str,
    id: &str,
    text: &str,
) -> CoreResult<Reply<bool>> {
    let path = format!("/team/{}/pm-all", path_segment(id));
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            let sent_at = crate::time::now_ms();
            let sent = lichess
                .client()
                .post(&path, &auth)
                .form(&[("message", text)])
                .read_json::<IgnoredAny>()
                .await;
            match sent {
                Ok(_) => Ok(true),
                Err(cause) if outcome_unknown(&cause) => {
                    // As Lichess keeps it: its line ends `\n`.
                    let kept = text.replace("\r\n", "\n").replace('\r', "\n");
                    let unsure = "Lichess may have sent this message. Check the team's messages \
                                  before sending it again.";
                    settle(cause, unsure, || async {
                        let latest = updates_page(lichess, &auth, Some(id), 1).await?;
                        let found = latest.updates.iter().any(|update| {
                            update.sender.eq_ignore_ascii_case(account)
                                && update.text.trim() == kept.trim()
                                && update.date >= sent_at - CLOCK_SKEW_MS
                        });
                        Ok(found.then_some(true))
                    })
                    .await
                }
                Err(cause) => Err(cause),
            }
        })
        .await
}

/// A form posted to `path` as `account`, once: `true` when Lichess took it.
async fn write(
    lichess: &Lichess,
    account: &str,
    path: String,
    form: &[(&str, &str)],
) -> CoreResult<Reply<bool>> {
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            lichess
                .client()
                .post(&path, &auth)
                .form(form)
                .read_json::<IgnoredAny>()
                .await
                .map(|_| true)
        })
        .await
}
