//! Running broadcasts on Lichess as an account: the rounds it is a member of, its tournaments and
//! rounds created and changed, a round reset or sent games; and a broadcast's games downloaded
//! as PGN. Nothing here is tried again on its own: a write Lichess may already have taken is the
//! organiser's to repeat.

use serde::Deserialize;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::listings::{RoundRaw, TourDetailRaw, tour_detail};
use super::{BroadcastRoundRef, BroadcastTourDetail};
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::client::Lane;
use crate::lichess::decode::{Loose, Object, Text, read};
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{
    BroadcastForm, BroadcastPushed, BroadcastRoundForm, BroadcastScope, BroadcastSourceKind,
    MyBroadcastRound, Reply, UsageKind,
};

/// How many of the account's rounds are listed.
const MY_ROUNDS: usize = 100;

/// A round the account is a member of, with its tournament and whether it may change it.
#[derive(Deserialize)]
struct MyRoundRaw {
    round: RoundRaw,
    tour: TourNameRaw,
    #[serde(default)]
    study: Loose<StudyRaw>,
}

#[derive(Deserialize)]
struct TourNameRaw {
    id: Text<12>,
    name: Text<200>,
}

#[derive(Default, Deserialize)]
struct StudyRaw {
    #[serde(default)]
    writeable: Loose<bool>,
}

/// `myBroadcastRounds(account)`: the broadcast rounds the account is a member of.
pub async fn my_rounds(
    lichess: &Lichess,
    account: &str,
) -> CoreResult<Reply<Vec<MyBroadcastRound>>> {
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            lichess
                .client()
                .get("/api/broadcast/my-rounds", &auth)
                .query(&[("nb", MY_ROUNDS.to_string())])
                .lane(Lane::Export)
                .records("broadcast round", MY_ROUNDS, |raw: MyRoundRaw| {
                    let finished_at = raw.round.finished_at.is_some_and(|at| at > 0.0);
                    let round = raw.round.round_ref();
                    Some(MyBroadcastRound {
                        tour_id: raw.tour.id.into(),
                        tour_name: raw.tour.name.into(),
                        round_id: round.id,
                        round_name: round.name,
                        writeable: raw.study.0.and_then(|study| study.writeable.0) == Some(true),
                        ongoing: round.ongoing,
                        finished: round.finished || finished_at,
                        starts_at: round.starts_at,
                    })
                })
                .await
        })
        .await
}

/// A tournament's form as Lichess's web form names its fields: every one, so an edit empties
/// nothing the form had.
fn tour_fields(form: &BroadcastForm) -> Vec<(&'static str, String)> {
    let info = &form.info;
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    vec![
        ("name", form.name.clone()),
        ("info.format", text(&info.format)),
        ("info.tc", text(&info.time_control)),
        ("info.fideTC", text(&info.fide_time_control)),
        ("info.timeZone", text(&info.time_zone)),
        ("info.location", text(&info.location)),
        ("info.players", text(&info.players)),
        ("info.website", text(&info.website)),
        ("info.standings", text(&info.standings)),
        ("info.regulations", text(&info.regulations)),
        ("markdown", text(&form.description)),
        ("showScores", form.show_scores.to_string()),
        ("showRatingDiffs", form.show_rating_diffs.to_string()),
        ("teamTable", form.team_table.to_string()),
        ("visibility", form.visibility.as_str().to_string()),
    ]
    .into_iter()
    // An empty field the form never had is left out: Lichess refuses an empty address.
    .filter(|(key, value)| !value.is_empty() || !key.starts_with("info."))
    .collect()
}

/// `createBroadcast(account, form)`: a new broadcast tournament run by the account.
pub async fn create(
    lichess: &Lichess,
    account: &str,
    form: &BroadcastForm,
) -> CoreResult<Reply<BroadcastTourDetail>> {
    let fields = tour_fields(form);
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Value = lichess
                .client()
                .post("/broadcast/new", &auth)
                .form(&fields)
                .read_json()
                .await?;
            read::<TourDetailRaw>(&raw)
                .ok_or_else(|| {
                    CoreError::new(
                        "Lichess created the broadcast but sent details KChess could not read.",
                    )
                })
                .and_then(tour_detail)
        })
        .await
}

/// An answer that says whether Lichess did it: `{ "ok": true }`.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Done {
    ok: Loose<bool>,
}

/// `{ "ok": true }`, or a failure saying Lichess did not.
fn ok(raw: &Object<Done>, what: &str) -> CoreResult<bool> {
    if raw.0.as_ref().and_then(|raw| raw.ok.0) == Some(true) {
        Ok(true)
    } else {
        Err(CoreError::new(format!("Lichess did not {what}.")))
    }
}

/// `updateBroadcast(account, tourId, form)`: the whole of a tournament the account runs.
pub async fn update(
    lichess: &Lichess,
    account: &str,
    tour: &str,
    form: &BroadcastForm,
) -> CoreResult<Reply<bool>> {
    let fields = tour_fields(form);
    let path = format!("/broadcast/{}/edit", path_segment(tour));
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Object<Done> = lichess
                .client()
                .post(&path, &auth)
                .form(&fields)
                .read_json()
                .await?;
            ok(&raw, "save the broadcast")
        })
        .await
}

/// A round's form as Lichess's web form names its fields: only those the form has.
fn round_fields(form: &BroadcastRoundForm) -> Vec<(&'static str, String)> {
    let mut fields = vec![("name", form.name.clone())];
    if let Some(source) = &form.source {
        fields.push(("syncSource", source.kind.as_str().to_string()));
        let key = match source.kind {
            BroadcastSourceKind::Push => None,
            BroadcastSourceKind::Url => Some("syncUrl"),
            BroadcastSourceKind::Urls => Some("syncUrls"),
            BroadcastSourceKind::Ids => Some("syncIds"),
            BroadcastSourceKind::Users => Some("syncUsers"),
        };
        if let Some(key) = key {
            fields.push((key, source.value.clone()));
        }
    }
    if let Some(starts) = form.starts_at {
        fields.push(("startsAt", starts.to_string()));
    }
    if let Some(delay) = form.delay {
        fields.push(("delay", delay.to_string()));
    }
    fields
}

/// A round as Lichess answers a round created or changed: `{ round, tour, study, … }`.
#[derive(Deserialize)]
struct RoundAnswerRaw {
    round: RoundRaw,
}

fn round_answer(raw: &Value) -> CoreResult<BroadcastRoundRef> {
    read::<RoundAnswerRaw>(raw)
        .map(|raw| raw.round.round_ref())
        .ok_or_else(|| {
            CoreError::new("Lichess saved the round but sent details KChess could not read.")
        })
}

/// `createBroadcastRound(account, tourId, round)`: a new round of a tournament the account runs.
pub async fn create_round(
    lichess: &Lichess,
    account: &str,
    tour: &str,
    form: &BroadcastRoundForm,
) -> CoreResult<Reply<BroadcastRoundRef>> {
    let fields = round_fields(form);
    let path = format!("/broadcast/{}/new", path_segment(tour));
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Value = lichess
                .client()
                .post(&path, &auth)
                .form(&fields)
                .read_json()
                .await?;
            round_answer(&raw)
        })
        .await
}

/// `updateBroadcastRound(account, roundId, round)`: what the form names of a round the account
/// runs, the rest left as it is (`patch`).
pub async fn update_round(
    lichess: &Lichess,
    account: &str,
    round: &str,
    form: &BroadcastRoundForm,
) -> CoreResult<Reply<BroadcastRoundRef>> {
    let fields = round_fields(form);
    let path = format!("/broadcast/round/{}/edit", path_segment(round));
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Value = lichess
                .client()
                .post(&path, &auth)
                .query(&[("patch", "true")])
                .form(&fields)
                .read_json()
                .await?;
            round_answer(&raw)
        })
        .await
}

/// `resetBroadcastRound(account, roundId)`: every game of the round removed.
pub async fn reset_round(lichess: &Lichess, account: &str, round: &str) -> CoreResult<Reply<bool>> {
    let path = format!("/api/broadcast/round/{}/reset", path_segment(round));
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: Object<Done> = lichess
                .client()
                .post(&path, &auth)
                .accept("application/json")
                .read_json()
                .await?;
            ok(&raw, "reset the round")
        })
        .await
}

/// A game Lichess read from pushed PGN, or why it could not.
#[derive(Deserialize)]
struct PushedGameRaw {
    #[serde(default)]
    error: Loose<Text<400>>,
}

#[derive(Deserialize)]
struct PushedRaw {
    #[serde(default)]
    games: Loose<Vec<Loose<PushedGameRaw>>>,
}

/// `pushBroadcastRound(account, roundId, pgn)`: games sent to a round without a source.
pub async fn push(
    lichess: &Lichess,
    account: &str,
    round: &str,
    pgn: &str,
) -> CoreResult<Reply<BroadcastPushed>> {
    let path = format!("/api/broadcast/round/{}/push", path_segment(round));
    let pgn = pgn.to_string();
    lichess
        .as_account(account, UsageKind::Watch, |auth| async move {
            let raw: PushedRaw = lichess
                .client()
                .post(&path, &auth)
                .accept("application/json")
                .text(pgn)
                .read_json()
                .await?;
            let games: Vec<PushedGameRaw> = raw
                .games
                .0
                .unwrap_or_default()
                .into_iter()
                .filter_map(|game| game.0)
                .collect();
            let errors: Vec<String> = games
                .iter()
                .filter_map(|game| game.error.0.clone().map(String::from))
                .collect();
            Ok(BroadcastPushed {
                games: (games.len() - errors.len()) as u32,
                errors,
            })
        })
        .await
}

/// A broadcast's games as PGN, one round's or every round's, handed to `on_text` as they arrive,
/// with their clocks and comments; as a connected account, whose private rounds it may see.
pub async fn broadcast_games(
    lichess: &Lichess,
    scope: BroadcastScope,
    id: &str,
    cancel: &CancellationToken,
    on_text: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
) -> CoreResult<()> {
    let path = match scope {
        BroadcastScope::Round => format!("/api/broadcast/round/{}.pgn", path_segment(id)),
        BroadcastScope::Tour => format!("/api/broadcast/{}.pgn", path_segment(id)),
    };
    // Read again only when Lichess refuses the login, before any game has come.
    let on_text = std::sync::Mutex::new(on_text);
    let on_text = &on_text;
    lichess
        .as_any_account(None, UsageKind::Games, |auth| {
            let path = path.clone();
            async move {
                lichess
                    .client()
                    .get(&path, &auth)
                    .query(&[("clocks", "true"), ("comments", "true")])
                    .accept("application/x-chess-pgn")
                    .lane(Lane::Export)
                    .cancel(cancel)
                    .chunks(|text| (crate::tasks::lock(on_text))(text))
                    .await
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The reader this replaced, which picked `ok` from the JSON.
    fn by_value(raw: &Value) -> bool {
        raw.get("ok").and_then(Value::as_bool) == Some(true)
    }

    /// Only `ok: true` in an object says Lichess did it; missing or of another shape, it did not.
    #[test]
    fn done_answers_keep_their_fallbacks() {
        let mut cases = vec![
            json!({ "ok": true }),
            json!({ "ok": true, "extra": 1 }),
            json!({}),
            json!(null),
            json!(true),
            json!([true]),
        ];
        for value in [
            json!(false),
            json!(null),
            json!(1),
            json!("true"),
            json!([true]),
            json!({}),
        ] {
            cases.push(json!({ "ok": value }));
        }
        for case in &cases {
            let raw: Object<Done> = serde_json::from_value(case.clone()).unwrap();
            let read = ok(&raw, "reset the round");
            assert_eq!(read.is_ok(), by_value(case), "{case}");
            if let Err(cause) = read {
                assert_eq!(cause.message, "Lichess did not reset the round.");
            }
        }
    }
}
