//! Swiss events: an entry of a team's list, one event with its standings, and organising one
//! (creating, editing, starting its next round), and its Tournament Report File.

use super::standings::standing_of;
use super::{
    RawDate, RawNextRound, RawStanding, RawSwiss, RawVerdicts, SwissStatus, compatibility,
    parse_date,
};
use crate::lichess::accounts::{Lichess, Reply, path_segment};
use crate::lichess::client::{Auth, TextLimit};
use crate::lichess::decode::Loose;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{
    NewSwiss, TournamentDetail, TournamentExtras, TournamentStatus, TournamentSummary,
    TournamentSystem, TournamentTeam, TournamentVerdicts, UsageKind,
};

/// The Swiss parts a summary does not keep, for a detail.
pub(super) struct SwissExtras {
    verdicts: Option<RawVerdicts>,
    next_round: Option<RawNextRound>,
    created_by: Option<String>,
}

/// The summary and the Swiss extras of an entry.
pub(super) fn swiss_read(
    raw: RawSwiss,
    team: Option<TournamentTeam>,
) -> (TournamentSummary, SwissExtras) {
    let RawSwiss {
        id,
        name,
        status,
        variant,
        rated,
        clock,
        round,
        nb_rounds,
        nb_players,
        starts_at,
        next_round,
        verdicts,
        created_by,
    } = raw;
    let (variant_key, variant_name) = variant.into_parts();
    let (playable, problem) = compatibility(&clock, &variant_key);
    let summary = TournamentSummary {
        id: id.into(),
        system: TournamentSystem::Swiss,
        name: name.into(),
        status: match status {
            SwissStatus::Created => TournamentStatus::Created,
            SwissStatus::Started => TournamentStatus::Started,
            SwissStatus::Finished => TournamentStatus::Finished,
        },
        variant: variant_key,
        variant_name,
        rated,
        clock,
        minutes: None,
        round,
        nb_rounds,
        nb_players,
        starts_at: match starts_at {
            RawDate::Iso(date) => parse_date(&date),
            RawDate::Millis(at) => at.0,
        },
        finishes_at: None,
        team,
        playable,
        problem,
        perf: None,
        freq: None,
        max_rating: None,
    };
    (
        summary,
        SwissExtras {
            verdicts,
            next_round,
            created_by: created_by.map(String::from),
        },
    )
}

pub(super) async fn swiss_detail(
    lichess: &Lichess,
    id: &str,
    auth: &Auth,
) -> CoreResult<TournamentDetail> {
    let path = format!("/api/swiss/{}", path_segment(id));
    let raw: Loose<RawSwiss> = lichess.client().get(&path, auth).read_json().await?;
    let raw = raw
        .0
        .ok_or_else(|| CoreError::new("Lichess sent details KChess could not read."))?;
    let (summary, swiss) = swiss_read(raw, None);
    let results = format!("/api/swiss/{}/results", path_segment(id));
    let standing = lichess
        .client()
        .get(&results, auth)
        .query(&[("nb", "50")])
        .records("standing", usize::MAX, |raw: Loose<RawStanding>| {
            raw.0.as_ref().map(standing_of)
        })
        .await?;
    Ok(TournamentDetail {
        summary,
        description: None,
        seconds_to_start: None,
        seconds_to_finish: None,
        berserkable: None,
        standing,
        standing_page: None,
        me: None,
        verdicts: swiss.verdicts.map(TournamentVerdicts::from),
        next_round_in: swiss.next_round.and_then(|next| next.in_seconds),
        created_by: swiss.created_by,
        team_battle: None,
        extras: TournamentExtras::default(),
    })
}

/// The form fields of a Swiss event to create or edit. An unset field is left out.
pub(crate) fn swiss_form(swiss: &NewSwiss) -> Vec<(&'static str, String)> {
    let mut form: Vec<(&'static str, String)> = Vec::new();
    if let Some(name) = swiss.name.as_deref().filter(|name| !name.is_empty()) {
        form.push(("name", name.to_string()));
    }
    form.push(("clock.limit", swiss.clock_limit.to_string()));
    form.push(("clock.increment", swiss.clock_increment.to_string()));
    form.push(("nbRounds", swiss.nb_rounds.to_string()));
    if let Some(at) = swiss.starts_at {
        form.push(("startsAt", at.to_string()));
    }
    if let Some(interval) = swiss.round_interval {
        form.push(("roundInterval", interval.to_string()));
    }
    form.push(("variant", swiss.variant.as_str().to_string()));
    form.push(("rated", swiss.rated.to_string()));
    if let Some(password) = swiss.password.as_deref().filter(|value| !value.is_empty()) {
        form.push(("password", password.to_string()));
    }
    if let Some(description) = swiss
        .description
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        form.push(("description", description.to_string()));
    }
    form
}

/// Posts a Swiss event's form to `path` as `account`, read back as a summary.
async fn post_swiss(
    lichess: &Lichess,
    account: &str,
    path: String,
    swiss: &NewSwiss,
    team: Option<TournamentTeam>,
) -> CoreResult<Reply<TournamentSummary>> {
    let form = swiss_form(swiss);
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: Loose<RawSwiss> = lichess
                .client()
                .post(&path, &auth)
                .form(&form)
                .read_json()
                .await?;
            let raw = raw.0.ok_or_else(|| {
                CoreError::new(
                    "Lichess saved the Swiss event but sent details KChess could not read.",
                )
            })?;
            Ok(swiss_read(raw, team).0)
        })
        .await
}

/// Creates a Swiss event for `team`, a team `account` leads.
pub async fn create_swiss(
    lichess: &Lichess,
    account: &str,
    team: &str,
    swiss: &NewSwiss,
) -> CoreResult<Reply<TournamentSummary>> {
    let path = format!("/api/swiss/new/{}", path_segment(team));
    let team = TournamentTeam {
        id: team.to_string(),
        name: team.to_string(),
    };
    post_swiss(lichess, account, path, swiss, Some(team)).await
}

/// Edits a Swiss event `account` made.
pub async fn update_swiss(
    lichess: &Lichess,
    account: &str,
    id: &str,
    swiss: &NewSwiss,
) -> CoreResult<Reply<TournamentSummary>> {
    let path = format!("/api/swiss/{}/edit", path_segment(id));
    post_swiss(lichess, account, path, swiss, None).await
}

/// Starts the next round of a Swiss event `account` made at `date` (milliseconds since the
/// epoch). Lichess answers 204.
pub async fn schedule_swiss_round(
    lichess: &Lichess,
    account: &str,
    id: &str,
    date: u64,
) -> CoreResult<Reply<()>> {
    let path = format!("/api/swiss/{}/schedule-next-round", path_segment(id));
    let form = [("date", date.to_string())];
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            lichess.client().post(&path, &auth).form(&form).send().await
        })
        .await
}

/// A Swiss event's Tournament Report File (FIDE's format) is a few lines a player and round.
const TRF_LIMIT: TextLimit<'static> = TextLimit {
    utf16_units: 4 * 1024 * 1024,
    message: "The tournament report is too large.",
};

/// A Swiss event in FIDE's Tournament Report File format.
pub async fn swiss_trf(lichess: &Lichess, id: &str) -> CoreResult<String> {
    let path = format!("/swiss/{}.trf", path_segment(id));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .accept("text/plain")
        .read_text(Some(TRF_LIMIT))
        .await
}
