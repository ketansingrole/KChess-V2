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
    #[serde(default, deserialize_with = "present")]
    rating_diff: Option<Option<Loose<i64>>>,
}

#[derive(Deserialize)]
struct SolveAnswer {
    #[serde(default)]
    rounds: Loose<Vec<Loose<SolveRound>>>,
}

#[derive(Default, Deserialize)]
struct ActivityEntry {
    #[serde(default, deserialize_with = "present")]
    puzzle: Option<Value>,
    #[serde(default)]
    date: Loose<i64>,
    #[serde(default)]
    win: Loose<bool>,
}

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
    #[serde(default)]
    id: Loose<String>,
}

impl RacerRaw {
    fn has_account(&self) -> bool {
        self.id.0.as_deref().is_some_and(|id| !id.is_empty())
    }
}

pub(crate) fn puzzle_from_api(raw: &Value) -> Option<Puzzle> {
    serde_json::from_value(training::puzzle::from_api(raw)?).ok()
}

fn readable_puzzle(raw: &Value) -> CoreResult<Puzzle> {
    puzzle_from_api(raw).ok_or_else(|| {
        CoreError::new(kchess_contracts::said::LICHESS_SENT_A_PUZZLE_KCHESS_COULD_NOT)
    })
}

const DRAW_BATCH: usize = 10;
const RECENT_DRAWS: usize = 50;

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

#[derive(Default, Deserialize)]
#[serde(default)]
struct Batch {
    puzzles: Loose<Vec<Value>>,
    glicko: Loose<PuzzleGlicko>,
}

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

pub async fn puzzle_daily(lichess: &Lichess) -> CoreResult<Puzzle> {
    let raw: Value = lichess
        .client()
        .get("/api/puzzle/daily", &lichess.anonymous(UsageKind::Puzzles))
        .read_json()
        .await?;
    readable_puzzle(&raw)
}

pub async fn puzzle_by_id(lichess: &Lichess, id: &str) -> CoreResult<Puzzle> {
    let path = format!("/api/puzzle/{}", path_segment(id));
    let raw: Value = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Puzzles))
        .read_json()
        .await?;
    readable_puzzle(&raw)
}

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

pub async fn puzzle_race(lichess: &Lichess, id: &str) -> CoreResult<PuzzleRace> {
    let path = format!("/api/racer/{}", path_segment(id));
    let raw: Loose<RaceRaw> = lichess
        .as_any_account(None, UsageKind::Puzzles, |auth| {
            let path = &path;
            async move { lichess.client().get(path, &auth).read_json().await }
        })
        .await
        .map_err(|error| match error.kind {
            Some(ErrorKind::NotFound) => {
                CoreError::new(kchess_contracts::said::LICHESS_NO_LONGER_HAS_THIS_PUZZLE_RACE)
            }
            _ => error,
        })?;
    let race = raw.0.unwrap_or_default();
    let mut players: Vec<RacePlayer> = each(&race.players)
        .map(|player| RacePlayer {
            name: player.name.clone(),
            score: player.score.0.unwrap_or(0),
            user: player.has_account(),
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
