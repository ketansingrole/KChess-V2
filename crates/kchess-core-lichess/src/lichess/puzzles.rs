//! Lichess puzzles: the next puzzle, a
//! solved puzzle reported back, the daily puzzle, the account's dashboard, activity and failed
//! puzzles to replay, the public Storm dashboard and a puzzle race's results.
//!
//! Puzzles are read with `kchess_domain`. Requests that need a login run through
//! `Lichess::as_account`, so a refused login answers `Reply::NeedsReconnect`.

use std::collections::VecDeque;

use kchess_contracts::types::{
    Puzzle, PuzzleActivityEntry, PuzzleDashboard, PuzzleDraw, PuzzleGlicko, PuzzleRace,
    PuzzleReplay, PuzzleRequest, PuzzleSolveRequest, PuzzleSolveResult, RacePlayer, StormDashboard,
    UsageKind,
};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Value, json};

use super::accounts::{Lichess, Reply, no_such_user, path_segment};
use super::client::Lane;
use super::decode::{List, Loose, Object, each, present, read};
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_domain::training;

#[derive(Deserialize)]
struct PuzzleId {
    #[serde(default)]
    id: Loose<String>,
}

/// An entry of a puzzle batch; only the puzzle's id is read here.
#[derive(Deserialize)]
struct BatchItem {
    #[serde(default)]
    puzzle: Loose<PuzzleId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SolveRound {
    #[serde(default)]
    id: Loose<String>,
    /// Passed on as Lichess sent it, null included.
    #[serde(default, deserialize_with = "present")]
    rating_diff: Option<Option<Loose<i64>>>,
}

/// Lichess's answer to solved puzzles.
#[derive(Deserialize)]
struct SolveAnswer {
    #[serde(default)]
    rounds: Loose<Vec<Loose<SolveRound>>>,
}

/// A line of the puzzle activity; the puzzle is read by `puzzle_from_api`.
#[derive(Default, Deserialize)]
struct ActivityEntry {
    #[serde(default, deserialize_with = "present")]
    puzzle: Option<Value>,
    #[serde(default)]
    date: Loose<i64>,
    #[serde(default)]
    win: Loose<bool>,
}

/// `/api/puzzle/replay`'s answer: the failed puzzles left, and the theme's name.
#[derive(Default, Deserialize)]
struct ReplayAnswer {
    #[serde(default)]
    replay: Loose<ReplayRaw>,
    #[serde(default)]
    angle: Loose<AngleRaw>,
}

#[derive(Default, Deserialize)]
struct ReplayRaw {
    #[serde(default)]
    remaining: List<String>,
}

#[derive(Default, Deserialize)]
struct AngleRaw {
    #[serde(default)]
    name: Loose<String>,
}

/// `/api/racer/{id}`'s answer.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RaceRaw {
    #[serde(default)]
    id: Loose<String>,
    #[serde(default)]
    owner: Loose<String>,
    #[serde(default)]
    players: List<RacerRaw>,
    #[serde(default)]
    puzzles: List<IgnoredAny>,
    #[serde(default)]
    starts_at: Loose<i64>,
    #[serde(default)]
    finishes_at: Loose<i64>,
}

#[derive(Deserialize)]
struct RacerRaw {
    name: String,
    #[serde(default)]
    score: Loose<i64>,
    /// Absent for an anonymous racer.
    #[serde(default)]
    id: Loose<String>,
}

/// A Lichess puzzle as KChess reads it.
pub(crate) fn puzzle_from_api(raw: &Value) -> Option<Puzzle> {
    serde_json::from_value(training::puzzle::from_api(raw)?).ok()
}

fn readable_puzzle(raw: &Value) -> CoreResult<Puzzle> {
    puzzle_from_api(raw)
        .ok_or_else(|| CoreError::new("Lichess sent a puzzle KChess could not read."))
}

/// Puzzles asked for per draw. Lichess serves its next unplayed puzzles until a result reaches it,
/// so a puzzle left with Next (or drawn again before its result arrived) would come back first.
const DRAW_BATCH: usize = 10;
/// Puzzle ids remembered per account as recently drawn.
const RECENT_DRAWS: usize = 50;

/// The index in `ids` to show: the first not drawn recently, else the one drawn longest ago.
/// Records it in `recent` (oldest first).
fn pick_unseen(recent: &mut VecDeque<String>, ids: &[&str]) -> usize {
    let age = |id: &str| recent.iter().position(|seen| seen == id);
    let chosen = ids
        .iter()
        .position(|id| age(id).is_none())
        .or_else(|| (0..ids.len()).min_by_key(|&index| age(ids[index])))
        .unwrap_or(0);
    if let Some(id) = ids.get(chosen).filter(|id| !id.is_empty()) {
        recent.retain(|seen| seen != id);
        recent.push_back((*id).to_string());
        while recent.len() > RECENT_DRAWS {
            recent.pop_front();
        }
    }
    chosen
}

/// With an account, a puzzle chosen for its rating and one it has not seen;
/// without, a random puzzle.
///
/// Lichess picks an account's puzzles near its rating plus the difficulty's offset (Harder is +300)
/// and skips puzzles it has played, so a narrow theme such as one opening can run out at one
/// difficulty while others still have puzzles. That is an empty draw, not a failure: an empty
/// batch, or a 404 for the anonymous `/api/puzzle/next`.
pub async fn puzzle_next(
    lichess: &Lichess,
    request: &PuzzleRequest,
) -> CoreResult<Reply<PuzzleDraw>> {
    let mut query: Vec<(&str, String)> = Vec::new();
    query.push(("angle", request.angle.clone()));
    query.push(("difficulty", request.difficulty.as_str().to_string()));
    if let Some(color) = request.color {
        query.push(("color", kchess_domain::color::name(color).to_string()));
    }
    if request.account.is_empty() {
        let raw: CoreResult<Value> = lichess
            .client()
            .get("/api/puzzle/next", &lichess.anonymous(UsageKind::Puzzles))
            .query(&query)
            .read_json()
            .await;
        let puzzle = match raw {
            Err(error) if error.kind == Some(ErrorKind::NotFound) => None,
            raw => Some(readable_puzzle(&raw?)?),
        };
        return Ok(Reply::Done(PuzzleDraw {
            puzzle,
            glicko: None,
        }));
    }
    let batch_query: Vec<(&str, String)> = {
        let mut list = vec![("nb", DRAW_BATCH.to_string())];
        list.extend(query.iter().skip(1).cloned());
        list
    };
    lichess
        .as_account(&request.account, UsageKind::Puzzles, |auth| async move {
            let path = format!("/api/puzzle/batch/{}", path_segment(&request.angle));
            let batch: Object<Batch> = lichess
                .client()
                .get(&path, &auth)
                .query(&batch_query)
                .read_json()
                .await?;
            let Batch { puzzles, glicko } = batch.0.unwrap_or_default();
            let Some(items) = puzzles.0.filter(|items| !items.is_empty()) else {
                return Ok(PuzzleDraw {
                    puzzle: None,
                    glicko: glicko.0,
                });
            };
            let ids: Vec<String> = items
                .iter()
                .map(|item| {
                    read::<BatchItem>(item)
                        .and_then(|item| item.puzzle.0)
                        .and_then(|puzzle| puzzle.id.0)
                        .unwrap_or_default()
                })
                .collect();
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            let chosen = {
                let mut drawn = lichess.drawn_puzzles();
                let recent = drawn.entry(request.account.to_lowercase()).or_default();
                pick_unseen(recent, &ids)
            };
            Ok(PuzzleDraw {
                puzzle: Some(readable_puzzle(items.get(chosen).unwrap_or(&Value::Null))?),
                glicko: glicko.0,
            })
        })
        .await
}

/// `GET /api/puzzle/batch/{angle}`: puzzles to play, each kept as Lichess sent it for
/// `puzzle_from_api`, and the account's puzzle rating, when Lichess sent one KChess can read.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Batch {
    puzzles: Loose<Vec<Value>>,
    glicko: Loose<PuzzleGlicko>,
}

/// Tells Lichess how a puzzle went. A rated result moves the account's
/// Lichess puzzle rating; the rating change comes back.
pub async fn puzzle_solve(
    lichess: &Lichess,
    request: &PuzzleSolveRequest,
) -> CoreResult<Reply<PuzzleSolveResult>> {
    lichess
        .as_account(&request.account, UsageKind::Puzzles, |auth| async move {
            let path = format!("/api/puzzle/batch/{}", path_segment(&request.angle));
            let body = json!({
                "solutions": [{ "id": request.id, "win": request.win, "rated": request.rated }]
            });
            let result: Value = lichess
                .client()
                .post(&path, &auth)
                .json(&body)
                .read_json()
                .await?;
            let rounds = read::<SolveAnswer>(&result)
                .and_then(|answer| answer.rounds.0)
                .unwrap_or_default();
            let round = rounds
                .into_iter()
                .filter_map(|round| round.0)
                .find(|round| round.id.0.as_deref() == Some(request.id.as_str()));
            Ok(PuzzleSolveResult {
                rating_diff: if request.rated {
                    round
                        .and_then(|round| round.rating_diff)
                        .map(|diff| diff.and_then(|diff| diff.0))
                } else {
                    None
                },
            })
        })
        .await
}

/// Today's puzzle, with no login needed.
pub async fn puzzle_daily(lichess: &Lichess) -> CoreResult<Puzzle> {
    let raw: Value = lichess
        .client()
        .get("/api/puzzle/daily", &lichess.anonymous(UsageKind::Puzzles))
        .read_json()
        .await?;
    readable_puzzle(&raw)
}

/// One puzzle, as a lichess.org/training link names it; no login needed.
pub async fn puzzle_by_id(lichess: &Lichess, id: &str) -> CoreResult<Puzzle> {
    let path = format!("/api/puzzle/{}", path_segment(id));
    let raw: Value = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Puzzles))
        .read_json()
        .await?;
    readable_puzzle(&raw)
}

/// The account's results over the last `days` days, as Lichess
/// reports them.
pub async fn puzzle_dashboard(
    lichess: &Lichess,
    account: &str,
    days: u32,
) -> CoreResult<Reply<PuzzleDashboard>> {
    lichess
        .as_account(account, UsageKind::Puzzles, |auth| async move {
            let path = format!("/api/puzzle/dashboard/{days}");
            lichess.client().get(&path, &auth).read_json().await
        })
        .await
}

/// The account's most recent puzzle results, newest first.
/// Entries whose puzzle KChess cannot read are left out.
pub async fn puzzle_activity(
    lichess: &Lichess,
    account: &str,
    max: u32,
) -> CoreResult<Reply<Vec<PuzzleActivityEntry>>> {
    lichess
        .as_account(account, UsageKind::Puzzles, |auth| async move {
            let lines = lichess
                .client()
                .get("/api/puzzle/activity", &auth)
                .query(&[("max", max.to_string())])
                .lane(Lane::Feed)
                .records("puzzle", usize::MAX, Some::<Value>)
                .await?;
            let mut entries = Vec::new();
            for raw in &lines {
                let activity: ActivityEntry = read(raw).unwrap_or_default();
                let mut puzzle = activity.puzzle.unwrap_or_else(|| json!({}));
                if let Some(object) = puzzle.as_object_mut() {
                    object.insert("initialPly".into(), json!(0));
                }
                let read = puzzle_from_api(&json!({ "game": {}, "puzzle": puzzle }));
                if let Some(read) = read {
                    entries.push(PuzzleActivityEntry {
                        date: activity.date.0,
                        win: activity.win.0.unwrap_or(false),
                        puzzle: read,
                    });
                }
            }
            Ok(entries)
        })
        .await
}

/// The puzzles of `theme` the account failed in the last `days` days and has not solved since,
/// the next to play first. None left is an empty list: Lichess answers that with a 404.
pub async fn puzzle_replay(
    lichess: &Lichess,
    account: &str,
    days: u32,
    theme: &str,
) -> CoreResult<Reply<PuzzleReplay>> {
    lichess
        .as_account(account, UsageKind::Puzzles, |auth| async move {
            let path = format!("/api/puzzle/replay/{days}/{}", path_segment(theme));
            let answer: CoreResult<Loose<ReplayAnswer>> =
                lichess.client().get(&path, &auth).read_json().await;
            let answer = match answer {
                Err(error) if error.kind == Some(ErrorKind::NotFound) => ReplayAnswer::default(),
                answer => answer?.0.unwrap_or_default(),
            };
            let remaining = answer
                .replay
                .0
                .map(|replay| each(&replay.remaining).cloned().collect())
                .unwrap_or_default();
            Ok(PuzzleReplay {
                days,
                theme: theme.to_string(),
                name: answer
                    .angle
                    .0
                    .and_then(|angle| angle.name.0)
                    .unwrap_or_else(|| theme.to_string()),
                remaining,
            })
        })
        .await
}

/// A puzzle race's results, best score first. Lichess keeps a race for half an hour; after
/// that it is not found.
pub async fn puzzle_race(lichess: &Lichess, id: &str) -> CoreResult<PuzzleRace> {
    let path = format!("/api/racer/{}", path_segment(id));
    let raw: Loose<RaceRaw> = lichess
        .as_any_account(None, UsageKind::Puzzles, |auth| {
            let path = &path;
            async move { lichess.client().get(path, &auth).read_json().await }
        })
        .await
        .map_err(|error| match error.kind {
            Some(ErrorKind::NotFound) => CoreError::new(
                "Lichess no longer has this puzzle race: it keeps them for 30 minutes.",
            ),
            _ => error,
        })?;
    let race = raw.0.unwrap_or_default();
    let mut players: Vec<RacePlayer> = each(&race.players)
        .map(|player| RacePlayer {
            name: player.name.clone(),
            score: player.score.0.unwrap_or(0),
            user: player.id.0.as_deref().is_some_and(|id| !id.is_empty()),
        })
        .collect();
    players.sort_by_key(|player| std::cmp::Reverse(player.score));
    Ok(PuzzleRace {
        id: race.id.0.unwrap_or_else(|| id.to_string()),
        owner: race.owner.0.unwrap_or_default(),
        players,
        puzzles: u32::try_from(each(&race.puzzles).count()).unwrap_or(u32::MAX),
        starts_at: race.starts_at.0.unwrap_or(0),
        finishes_at: race.finishes_at.0.unwrap_or(0),
    })
}

/// Anyone's public Storm results; needs no login.
pub async fn storm_dashboard(
    lichess: &Lichess,
    username: &str,
    days: u32,
) -> CoreResult<StormDashboard> {
    let path = format!("/api/storm/dashboard/{}", path_segment(username));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Puzzles))
        .query(&[("days", days.to_string())])
        .read_json()
        .await
        .map_err(|error| no_such_user(username, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reader this replaced, which picked the puzzles and rating from the JSON.
    fn by_value(batch: &Value) -> (Option<Vec<Value>>, Option<PuzzleGlicko>) {
        let items = batch
            .get("puzzles")
            .and_then(Value::as_array)
            .filter(|items| !items.is_empty())
            .cloned();
        let glicko = batch.get("glicko").and_then(read);
        (items, glicko)
    }

    fn typed(batch: &Value) -> (Option<Vec<Value>>, Option<PuzzleGlicko>) {
        let batch: Object<Batch> = serde_json::from_value(batch.clone()).unwrap();
        let Batch { puzzles, glicko } = batch.0.unwrap_or_default();
        (puzzles.0.filter(|items| !items.is_empty()), glicko.0)
    }

    /// A batch missing its puzzles or rating, or with either of another shape, draws as when
    /// each was picked from the JSON.
    #[test]
    fn puzzle_batches_keep_their_fallbacks() {
        // `GET /api/puzzle/batch/{angle}` as Lichess answers it.
        let recorded = json!({
            "puzzles": [{
                "game": { "id": "yyznGmXs", "pgn": "e4 e5 Nf3 Nc6" },
                "puzzle": { "id": "K69di", "rating": 1500, "solution": ["f2f4"],
                            "themes": ["fork"], "initialPly": 3 }
            }],
            "glicko": { "rating": 1789.4, "deviation": 61.2, "provisional": false }
        });
        let odd = [
            json!(null),
            json!(7),
            json!("x"),
            json!(true),
            json!([]),
            json!([1500, 60, false]),
            json!({}),
            json!({ "rating": "1500" }),
            json!({ "rating": 1500, "provisional": "no" }),
        ];
        let mut cases = vec![recorded.clone(), json!({}), json!(null), json!([[], {}])];
        for key in ["puzzles", "glicko"] {
            let mut missing = recorded.clone();
            missing.as_object_mut().unwrap().remove(key);
            cases.push(missing);
            for value in &odd {
                let mut changed = recorded.clone();
                changed[key] = value.clone();
                cases.push(changed);
            }
        }
        for case in &cases {
            assert_eq!(typed(case), by_value(case), "{case}");
        }
        let (items, glicko) = typed(&recorded);
        assert_eq!(items.map(|items| items.len()), Some(1));
        assert_eq!(glicko.and_then(|glicko| glicko.rating), Some(1789.4));
    }
}
