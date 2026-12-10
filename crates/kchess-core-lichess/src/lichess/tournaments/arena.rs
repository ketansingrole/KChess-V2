//! Arenas: an entry of a list, one arena with its leaderboard and extras, and organising one
//! (creating and editing it).

use serde_json::{Number, Value};

use super::standings::standing_of;
use super::team_battle::team_battle;
use super::{RawArena, RawArenaDetail, RawExtras, Side, compatibility, first_units, parse_date};
use crate::lichess::accounts::{Lichess, Reply, path_segment};
use crate::lichess::client::Auth;
use crate::lichess::decode::{each, read};
use crate::lichess::online::js_number;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{
    NewArena, TournamentCondition, TournamentDetail, TournamentExtras, TournamentFeatured,
    TournamentGame, TournamentMe, TournamentPodium, TournamentStanding, TournamentStatus,
    TournamentSummary, TournamentSystem, TournamentVerdicts, UsageKind,
};
use kchess_domain::color::Color;
use kchess_domain::named::Named;
use kchess_domain::variant::Variant;

/// The summary of an entry of the arena list.
pub(super) fn arena_summary(arena: RawArena) -> TournamentSummary {
    let (variant_key, variant_name) = arena.variant.into_parts();
    let (playable, problem) = compatibility(&arena.clock, &variant_key);
    TournamentSummary {
        id: arena.id.into(),
        system: TournamentSystem::Arena,
        name: arena.full_name.into(),
        status: arena_status(&arena.status),
        variant: variant_key,
        variant_name,
        rated: arena.rated,
        clock: arena.clock,
        minutes: arena.minutes,
        round: None,
        nb_rounds: None,
        nb_players: arena.nb_players,
        starts_at: arena.starts_at.0,
        finishes_at: arena.finishes_at.map(|at| at.0),
        team: None,
        playable,
        problem,
        perf: arena.perf.map(|perf| Named::from(perf.key.0)),
        freq: arena
            .schedule
            .and_then(|schedule| schedule.freq)
            .map(String::from),
        max_rating: arena.max_rating.map(|max| max.rating),
    }
}

/// `STATUS` of the arena list: Lichess's status numbers (10 created, 20 started, 30 finished).
fn arena_status(status: &Number) -> TournamentStatus {
    match status.as_f64() {
        Some(20.0) => TournamentStatus::Started,
        Some(30.0) => TournamentStatus::Finished,
        _ => TournamentStatus::Created,
    }
}

/// The featured game, the games in progress, the podium and the totals of an
/// arena. The schema is checked as one: when any part is unreadable, none of them is kept.
#[doc(hidden)]
pub fn arena_extras(raw: &Value) -> TournamentExtras {
    let Some(extras) = read::<RawExtras>(raw) else {
        return TournamentExtras::default();
    };
    let featured = extras.featured.map(|f| TournamentFeatured {
        id: f.id.into(),
        // Lichess sends the board and side to move only.
        fen: format!(
            "{} - - 0 1",
            f.fen.split(' ').take(2).collect::<Vec<_>>().join(" ")
        ),
        orientation: match f.orientation {
            Some(Side::Black) => Color::Black,
            Some(Side::White) | None => Color::White,
        },
        last_move: f.last_move.map(String::from),
        white: f.white.into(),
        black: f.black.into(),
        clocks: f.c,
    });
    TournamentExtras {
        featured,
        duels: extras.duels.map(|duels| {
            duels
                .into_iter()
                .take(30)
                .map(|duel| TournamentGame {
                    id: duel.id.into(),
                    white: duel.p.0.into(),
                    black: duel.p.1.into(),
                })
                .collect()
        }),
        podium: extras.podium.map(|entries| {
            entries
                .into_iter()
                .take(3)
                .map(|entry| TournamentPodium {
                    name: entry.name.into(),
                    rank: entry.rank,
                    rating: entry.rating,
                    score: entry.score,
                    performance: entry.performance,
                })
                .collect()
        }),
        stats: extras.stats,
    }
}

pub(super) async fn arena_detail(
    lichess: &Lichess,
    id: &str,
    page: u32,
    auth: &Auth,
) -> CoreResult<TournamentDetail> {
    let path = format!("/api/tournament/{}", path_segment(id));
    let raw: Value = lichess
        .client()
        .get(&path, auth)
        .query(&[("page", page.to_string())])
        .read_json()
        .await?;
    let detail: RawArenaDetail =
        raw.is_object()
            .then(|| read(&raw))
            .flatten()
            .ok_or_else(|| {
                CoreError::new(kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_TOURNAMENT)
            })?;
    let summary = arena_detail_summary(id, &detail).ok_or_else(|| {
        CoreError::new(kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_TOURNAMENT_CLOCK)
    })?;
    let standing: Vec<TournamentStanding> = detail
        .standing
        .0
        .iter()
        .flat_map(|standing| each(&standing.players))
        .map(standing_of)
        .take(50)
        .collect();
    let me = detail.me.0.map(|me| TournamentMe {
        rank: me.rank.0,
        withdraw: me.withdraw.0 == Some(true),
        game_id: me.game_id.0,
    });
    let verdicts = detail.verdicts.0.map(|verdicts| TournamentVerdicts {
        accepted: verdicts.accepted.0 == Some(true),
        list: each(&verdicts.list)
            .take(10)
            .map(|entry| TournamentCondition {
                condition: first_units(entry.condition.0.as_deref().unwrap_or_default(), 200),
                verdict: first_units(entry.verdict.0.as_deref().unwrap_or_default(), 200),
            })
            .collect(),
    });
    Ok(TournamentDetail {
        summary,
        description: detail
            .description
            .0
            .as_deref()
            .map(|text| first_units(text, 2000)),
        seconds_to_start: detail.seconds_to_start.0,
        seconds_to_finish: detail.seconds_to_finish.0,
        berserkable: Some(detail.berserkable.0 == Some(true)),
        standing,
        standing_page: Some(Number::from(page)),
        me,
        verdicts,
        next_round_in: None,
        created_by: detail.created_by.0.map(String::from),
        team_battle: detail.team_battle.0.map(team_battle),
        extras: arena_extras(&raw),
    })
}

/// The summary of one arena as Lichess sends it on its own. None when its clock is unreadable.
fn arena_detail_summary(id: &str, detail: &RawArenaDetail) -> Option<TournamentSummary> {
    let clock = detail.clock.0.clone()?;
    let variant_key: Named<Variant> = detail
        .variant
        .0
        .as_deref()
        .map_or(Named::Known(Variant::Standard), Named::from);
    let status = if detail.is_finished.0 == Some(true) {
        TournamentStatus::Finished
    } else if detail
        .seconds_to_start
        .0
        .as_ref()
        .and_then(Number::as_f64)
        .is_some_and(|seconds| seconds != 0.0)
    {
        TournamentStatus::Created
    } else {
        TournamentStatus::Started
    };
    let (playable, problem) = compatibility(&clock, &variant_key);
    let starts_at = detail.starts_at.0.as_deref().map_or(0, parse_date);
    // Lichess sends an arena's start and length, not its end. Without it, a joined arena was
    // kept a day, and help stayed locked that long once it ended unseen (2026-12-03).
    let finishes_at = detail
        .minutes
        .0
        .as_ref()
        .and_then(Number::as_f64)
        .filter(|minutes| starts_at > 0 && *minutes > 0.0)
        .map(|minutes| starts_at + (minutes * 60_000.0) as i64);
    Some(TournamentSummary {
        id: id.to_string(),
        system: TournamentSystem::Arena,
        name: first_units(detail.full_name.0.as_deref().unwrap_or(id), 120),
        status,
        variant_name: variant_key.as_str().to_string(),
        variant: variant_key,
        // Rated unless Lichess says it is not.
        rated: detail.rated.0 != Some(false),
        clock,
        minutes: detail.minutes.0.clone(),
        round: None,
        nb_rounds: None,
        nb_players: detail
            .nb_players
            .0
            .clone()
            .unwrap_or_else(|| Number::from(0)),
        starts_at,
        finishes_at,
        team: None,
        playable,
        problem,
        perf: None,
        freq: None,
        max_rating: None,
    })
}

/// The form fields of an arena to create. An unset field is left out,
/// and a start date replaces the wait.
#[doc(hidden)]
pub fn arena_form(arena: &NewArena) -> Vec<(&'static str, String)> {
    let mut form: Vec<(&'static str, String)> = Vec::new();
    if let Some(name) = arena.name.as_deref().filter(|name| !name.is_empty()) {
        form.push(("name", name.to_string()));
    }
    form.push(("clockTime", js_number(arena.clock_time)));
    form.push(("clockIncrement", js_number(arena.clock_increment)));
    form.push(("minutes", js_number(arena.minutes)));
    // A start date (other than 0) replaces the wait.
    let has_start = arena.start_date.is_some_and(|date| date != 0);
    if let Some(wait) = arena.wait_minutes.filter(|_| !has_start) {
        form.push(("waitMinutes", js_number(wait)));
    }
    if let Some(date) = arena.start_date {
        form.push(("startDate", date.to_string()));
    }
    form.push(("variant", arena.variant.as_str().to_string()));
    form.push(("rated", arena.rated.to_string()));
    if let Some(password) = arena.password.as_deref().filter(|value| !value.is_empty()) {
        form.push(("password", password.to_string()));
    }
    if let Some(description) = arena
        .description
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        form.push(("description", description.to_string()));
    }
    form
}

/// Creates an arena run by `account`. A login made before tournaments were
/// requested must reconnect (`NeedsReconnect`).
pub async fn create_tournament(
    lichess: &Lichess,
    account: &str,
    arena: &NewArena,
) -> CoreResult<Reply<TournamentSummary>> {
    let form = arena_form(arena);
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: Value = lichess
                .client()
                .post("/api/tournament", &auth)
                .form(&form)
                .read_json()
                .await?;
            arena_answer(&raw).ok_or_else(|| {
                CoreError::new(kchess_contracts::said::LICHESS_CREATED_THE_ARENA_BUT_SENT_DETAILS)
            })
        })
        .await
}

/// The arena Lichess answers a creation or an update with: on its own (as
/// `GET /api/tournament/{id}` sends it), or as an entry of the arena list.
fn arena_answer(raw: &Value) -> Option<TournamentSummary> {
    read::<RawArena>(raw).map(arena_summary).or_else(|| {
        let detail: RawArenaDetail = raw.is_object().then(|| read(raw))??;
        let id = String::from(detail.id.0.clone()?);
        (!id.is_empty())
            .then(|| arena_detail_summary(&id, &detail))
            .flatten()
    })
}

/// Edits an arena `account` made: the same fields as its creation. `NeedsReconnect` when the login
/// is missing or lacks the tournament permission.
pub async fn update_tournament(
    lichess: &Lichess,
    account: &str,
    id: &str,
    arena: &NewArena,
) -> CoreResult<Reply<TournamentSummary>> {
    let form = arena_form(arena);
    let path = format!("/api/tournament/{}", path_segment(id));
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            let raw: Value = lichess
                .client()
                .post(&path, &auth)
                .form(&form)
                .read_json()
                .await?;
            arena_answer(&raw).ok_or_else(|| {
                CoreError::new(kchess_contracts::said::LICHESS_CHANGED_THE_ARENA_BUT_SENT_DETAILS)
            })
        })
        .await
}
