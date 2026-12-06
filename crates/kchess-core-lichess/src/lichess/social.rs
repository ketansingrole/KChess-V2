//! Players beyond one profile: following and blocking, many profiles at once, leaderboards, name
//! search, a player's activity, the Following list's timeline, private notes, uploading a game,
//! the games an account imported, and bookmarked games.
//! Activity and timeline lines are written here, so every frontend shows the same text.

use std::collections::HashMap;

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use super::accounts::{
    GameJson, Lichess, Reply, no_such_user, normalize_game, path_segment, profile_key,
};
use super::client::Lane;
use super::decode::{Entries, List, Loose, each, read};
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{
    ActivityDay, ActivityItem, ActivityKind, ImportedGame, LeaderboardEntry, LichessGame,
    LichessRelation, LichessUser, PerfType, PlayerNote, PlayerSuggestion, RatingChange,
    RelationAction, TimelineEntry, TopList, UploadedGame, UsageKind,
};
use kchess_domain::records::RATING_DISPLAY_NAMES;
use kchess_domain::result::GameResult;

/// `/api/users` takes at most this many names a request.
const USERS_PER_REQUEST: usize = 300;
/// How many players a leaderboard shows (Lichess's most).
const LEADERBOARD_SIZE: usize = 100;
/// Lichess searches names from this many characters.
const SEARCH_MIN: usize = 3;
const TIMELINE_SIZE: usize = 30;
/// How many players of the Following list the timeline reads, at most.
const TIMELINE_PLAYERS: usize = 15;
const BOOKMARKS_MAX: usize = 100;
/// The most imported games read; Lichess sends them newest first.
const IMPORTS_MAX: usize = 100;

/* ── What Lichess sends ──
 *
 * Every field is `Loose`: one of another shape reads as absent rather than failing the whole
 * answer, and an entry of a list that does not read is left out. */

/// A count, 0 when absent.
fn count(value: &Loose<u64>) -> u64 {
    value.0.unwrap_or(0)
}

/// A string, unless absent or empty.
fn text(value: &Loose<String>) -> Option<String> {
    value.0.clone().filter(|text| !text.is_empty())
}

/// A profile as the account reading it sees it.
#[derive(Default, Deserialize)]
struct RelationRaw {
    #[serde(default)]
    following: Loose<bool>,
    #[serde(default)]
    blocking: Loose<bool>,
}

#[derive(Deserialize)]
struct ImportRaw {
    id: String,
    url: String,
}

#[derive(Default, Deserialize)]
struct LeaderboardRaw {
    #[serde(default)]
    users: List<LeaderRaw>,
}

#[derive(Deserialize)]
struct LeaderRaw {
    #[serde(default)]
    username: Loose<String>,
    #[serde(default)]
    title: Loose<String>,
    #[serde(default)]
    online: Loose<bool>,
    #[serde(default)]
    perfs: Loose<HashMap<String, Loose<PerfRaw>>>,
}

#[derive(Deserialize)]
struct PerfRaw {
    #[serde(default)]
    rating: Loose<f64>,
    #[serde(default)]
    progress: Loose<f64>,
}

/// A private note as Lichess sends it; who wrote it and whom it is about are known already.
#[derive(Deserialize)]
struct NoteRaw {
    #[serde(default)]
    text: Loose<String>,
    #[serde(default)]
    date: Loose<i64>,
}

#[derive(Default, Deserialize)]
struct SuggestionsRaw {
    #[serde(default)]
    result: List<SuggestionRaw>,
}

#[derive(Deserialize)]
struct SuggestionRaw {
    #[serde(default)]
    name: Loose<String>,
    #[serde(default)]
    id: Loose<String>,
    #[serde(default)]
    title: Loose<String>,
    #[serde(default)]
    online: Loose<bool>,
}

/// One day of `/api/user/{u}/activity`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DayRaw {
    #[serde(default)]
    interval: Loose<IntervalRaw>,
    /// Games played, by speed.
    #[serde(default)]
    games: Loose<Entries<Loose<ScoreRaw>>>,
    #[serde(default)]
    puzzles: Loose<PuzzlesRaw>,
    #[serde(default)]
    storm: Loose<RunsRaw>,
    #[serde(default)]
    racer: Loose<RunsRaw>,
    #[serde(default)]
    streak: Loose<RunsRaw>,
    #[serde(default)]
    tournaments: Loose<TournamentsRaw>,
    #[serde(default)]
    correspondence_moves: Loose<MovesRaw>,
    #[serde(default)]
    correspondence_ends: Loose<Entries<Loose<EndedRaw>>>,
    #[serde(default)]
    follows: Loose<FollowsRaw>,
    #[serde(default)]
    studies: List<NamedRaw>,
    #[serde(default)]
    teams: List<NamedRaw>,
    #[serde(default)]
    posts: List<TopicRaw>,
    #[serde(default)]
    simuls: List<NamedRaw>,
    #[serde(default)]
    practice: List<NamedRaw>,
    #[serde(default)]
    patron: Loose<PatronRaw>,
    #[serde(default)]
    stream: Loose<bool>,
}

#[derive(Deserialize)]
struct IntervalRaw {
    #[serde(default)]
    start: Loose<f64>,
}

/// `{ win, loss, draw, rp: { before, after } }`.
#[derive(Deserialize)]
struct ScoreRaw {
    #[serde(default)]
    win: Loose<u64>,
    #[serde(default)]
    loss: Loose<u64>,
    #[serde(default)]
    draw: Loose<u64>,
    #[serde(default)]
    rp: Loose<RatingRaw>,
}

#[derive(Deserialize)]
struct RatingRaw {
    before: f64,
    after: f64,
}

#[derive(Deserialize)]
struct PuzzlesRaw {
    #[serde(default)]
    score: Loose<ScoreRaw>,
}

/// Puzzle Storm, Racer or Streak.
#[derive(Deserialize)]
struct RunsRaw {
    #[serde(default)]
    runs: Loose<u64>,
    #[serde(default)]
    score: Loose<u64>,
}

#[derive(Deserialize)]
struct TournamentsRaw {
    #[serde(default)]
    best: List<BestRaw>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BestRaw {
    #[serde(default)]
    tournament: Loose<NamedRaw>,
    #[serde(default)]
    rank: Loose<u64>,
    #[serde(default)]
    rank_percent: Loose<u64>,
    #[serde(default)]
    nb_games: Loose<u64>,
}

#[derive(Deserialize)]
struct MovesRaw {
    #[serde(default)]
    nb: Loose<u64>,
    #[serde(default)]
    games: Loose<Vec<IgnoredAny>>,
}

#[derive(Deserialize)]
struct EndedRaw {
    #[serde(default)]
    score: Loose<ScoreRaw>,
}

#[derive(Deserialize)]
struct FollowsRaw {
    #[serde(default, rename = "in")]
    followers: Loose<FollowedRaw>,
    #[serde(default, rename = "out")]
    followed: Loose<FollowedRaw>,
}

#[derive(Deserialize)]
struct FollowedRaw {
    #[serde(default)]
    nb: Loose<u64>,
    #[serde(default)]
    ids: List<String>,
}

#[derive(Deserialize)]
struct NamedRaw {
    #[serde(default)]
    name: Loose<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TopicRaw {
    #[serde(default)]
    topic_name: Loose<String>,
}

#[derive(Deserialize)]
struct PatronRaw {
    #[serde(default)]
    months: Loose<u64>,
}

/* ── Requests ── */

impl Lichess {
    /// Whether `account` follows or blocks `username` (the profile as `account` sees
    /// it carries both).
    pub async fn relation(
        &self,
        account: &str,
        username: &str,
    ) -> CoreResult<Reply<LichessRelation>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            let user: Loose<RelationRaw> = self
                .client()
                .get(&format!("/api/user/{}", path_segment(username)), &auth)
                .read_json()
                .await
                .map_err(|failure| no_such_user(username, failure))?;
            let user = user.0.unwrap_or_default();
            Ok(LichessRelation {
                following: user.following.0.unwrap_or(false),
                blocking: user.blocking.0.unwrap_or(false),
            })
        })
        .await
    }

    /// Follow, unfollow, block or unblock `username` as `account`. Needs
    /// `follow:write`; a login made before it was requested answers "reconnect".
    pub async fn set_relation(
        &self,
        account: &str,
        username: &str,
        action: RelationAction,
    ) -> CoreResult<Reply<()>> {
        let action = action.as_str();
        self.as_account(account, UsageKind::Profile, |auth| async move {
            self.client()
                .post(
                    &format!("/api/rel/{action}/{}", path_segment(username)),
                    &auth,
                )
                .form::<&str, &str>(&[])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
    }

    /// Many players at once (`POST /api/users`), in requests of 300; Lichess leaves
    /// out names it does not know.
    pub async fn profiles(&self, usernames: &[String]) -> CoreResult<Vec<LichessUser>> {
        let mut users = Vec::new();
        for chunk in usernames.chunks(USERS_PER_REQUEST) {
            let page: Vec<LichessUser> = self
                .client()
                .post("/api/users", &self.anonymous(UsageKind::Profile))
                .text(chunk.join(","))
                .read_json()
                .await?;
            users.extend(page);
        }
        Ok(users)
    }

    /// The top players of `perf`.
    pub async fn leaderboard(&self, perf: PerfType) -> CoreResult<Vec<LeaderboardEntry>> {
        let perf = perf.as_str();
        if perf == "correspondence" {
            return Err(CoreError::new("Lichess has no correspondence leaderboard."));
        }
        let text = self
            .client()
            .get(
                &format!("/api/player/top/{LEADERBOARD_SIZE}/{}", path_segment(perf)),
                &self.anonymous(UsageKind::Profile),
            )
            .accept("application/vnd.lichess.v3+json")
            .read_text(None)
            .await?;
        let body: Loose<LeaderboardRaw> = serde_json::from_str(&text)
            .map_err(|_| CoreError::new("Lichess returned an invalid leaderboard."))?;
        Ok(read_leaderboard(&body.0.unwrap_or_default(), perf))
    }

    /// Every rating category's top ten (`GET /api/player`), in Lichess's order; a category
    /// Lichess leaves out, or whose list does not read, is left out.
    pub async fn top_players(&self) -> CoreResult<Vec<TopList>> {
        let body: Loose<Entries<List<LeaderRaw>>> = self
            .client()
            .get("/api/player", &self.anonymous(UsageKind::Profile))
            .read_json()
            .await?;
        Ok(body
            .0
            .unwrap_or_default()
            .0
            .into_iter()
            .filter_map(|(key, users)| {
                let perf = PerfType::ALL
                    .iter()
                    .copied()
                    .find(|perf| perf.as_str() == key)?;
                let users = LeaderboardRaw { users };
                Some(TopList {
                    perf,
                    players: read_leaderboard(&users, &key),
                })
            })
            .filter(|list| !list.players.is_empty())
            .collect())
    }

    /// Players whose names start with `term`.
    pub async fn search_players(&self, term: &str) -> CoreResult<Vec<PlayerSuggestion>> {
        if term.chars().count() < SEARCH_MIN {
            return Ok(Vec::new());
        }
        let body: Loose<SuggestionsRaw> = self
            .client()
            .get(
                "/api/player/autocomplete",
                &self.anonymous(UsageKind::Profile),
            )
            .query(&[("term", term), ("object", "true")])
            .read_json()
            .await?;
        Ok(read_suggestions(&body.0.unwrap_or_default()))
    }

    /// What `username` did lately, by day. Cached for a few minutes like a profile,
    /// so the timeline and the player's page share one read.
    pub async fn activity(&self, username: &str) -> CoreResult<Vec<ActivityDay>> {
        let body = self
            .cached_fetch(&profile_key(username, "activity"), username, || async {
                self.client()
                    .get(
                        &format!("/api/user/{}/activity", path_segment(username)),
                        &self.anonymous(UsageKind::Profile),
                    )
                    .read_json()
                    .await
                    .map_err(|failure| no_such_user(username, failure))
            })
            .await?;
        Ok(read_activity(&body))
    }

    /// What the players on the Following list did lately, newest first. Lichess's
    /// own timeline answers only its mobile app's login, so this reads each player's public
    /// activity. A player whose activity cannot be read is left out; when none can be, the first
    /// failure is the answer.
    pub async fn timeline(&self) -> CoreResult<Vec<TimelineEntry>> {
        let players: Vec<String> = self
            .store()
            .accounts()
            .await?
            .into_iter()
            .filter(|row| !row.connected)
            .map(|row| row.username)
            .take(TIMELINE_PLAYERS)
            .collect();
        let mut entries = Vec::new();
        let mut failure = None;
        let mut answered = players.is_empty();
        // One at a time: Lichess asks for that, and answers a burst with a minute's lockout.
        for name in &players {
            match self.activity(name).await {
                Ok(days) => {
                    answered = true;
                    entries.extend(player_timeline(name, days));
                }
                Err(cause) => {
                    self.host().log(
                        crate::host::Level::Warn,
                        "lichess",
                        &format!("Could not read {name}'s activity: {}", cause.message),
                    );
                    failure.get_or_insert(cause);
                }
            }
        }
        if !answered && let Some(cause) = failure {
            return Err(cause);
        }
        // Newest day first; a day keeps each player's lines together, in the list's order.
        entries.sort_by(|a, b| b.date.total_cmp(&a.date));
        entries.truncate(TIMELINE_SIZE);
        Ok(entries)
    }

    /// Upload `pgn` to Lichess as `account`, or anonymously when it is empty or its
    /// login is unavailable.
    pub async fn import_game(&self, account: &str, pgn: &str) -> CoreResult<ImportedGame> {
        let auth = self.optional_login(account, UsageKind::Profile).await;
        let answer: Loose<ImportRaw> = self
            .client()
            .post("/api/import", &auth)
            .form(&[("pgn", pgn)])
            .read_json()
            .await
            .map_err(|failure| match failure.kind {
                Some(ErrorKind::Refused) => CoreError::new("Lichess could not read that game."),
                _ => failure,
            })?;
        match answer.0 {
            Some(ImportRaw { id, url }) if url.starts_with("https://") => {
                Ok(ImportedGame { id, url })
            }
            _ => Err(CoreError::new(
                "Lichess returned an invalid import response.",
            )),
        }
    }

    /// The private notes `account` wrote about `username`, newest first.
    pub async fn player_notes(
        &self,
        account: &str,
        username: &str,
    ) -> CoreResult<Reply<Vec<PlayerNote>>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            let notes: List<NoteRaw> = self
                .client()
                .get(&format!("/api/user/{}/note", path_segment(username)), &auth)
                .read_json()
                .await
                .map_err(|failure| no_such_user(username, failure))?;
            let mut notes: Vec<PlayerNote> = each(&notes)
                .filter_map(|note| {
                    Some(PlayerNote {
                        text: text(&note.text)?,
                        date: note.date.0.unwrap_or(0),
                    })
                })
                .collect();
            notes.sort_by_key(|note| std::cmp::Reverse(note.date));
            Ok(notes)
        })
        .await
    }

    /// Adds a private note about `username` as `account`. Sent once: a note sent twice would be
    /// kept twice.
    pub async fn add_player_note(
        &self,
        account: &str,
        username: &str,
        note: &str,
    ) -> CoreResult<Reply<()>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            self.client()
                .post(&format!("/api/user/{}/note", path_segment(username)), &auth)
                .form(&[("text", note)])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
                .map_err(|failure| no_such_user(username, failure))
        })
        .await
    }

    /// Bookmarks game `id` as `account` (`on`), or removes the bookmark. Lichess toggles unless
    /// told which (`v`), so the state is always sent: the request means the same however often
    /// it arrives.
    pub async fn set_bookmark(&self, account: &str, id: &str, on: bool) -> CoreResult<Reply<()>> {
        self.as_account(account, UsageKind::Games, |auth| async move {
            self.client()
                .post(&format!("/bookmark/{}", path_segment(id)), &auth)
                .query(&[("v", if on { "true" } else { "false" })])
                .send()
                .await
        })
        .await
    }

    /// The games `account` imported to Lichess, newest first, at most `IMPORTS_MAX`. Lichess
    /// sends each as it was imported, so a game whose PGN does not read is left out.
    pub async fn imported_games(&self, account: &str) -> CoreResult<Reply<Vec<UploadedGame>>> {
        self.as_account(account, UsageKind::Games, |auth| async move {
            let mut text = String::new();
            let mut full = false;
            let read = self
                .client()
                .get("/api/games/export/imports", &auth)
                .accept("application/x-chess-pgn")
                .lane(Lane::Export)
                .chunks(|chunk| {
                    text.push_str(chunk);
                    // Enough games: the rest of the download is not needed. A game's tags start
                    // with its event, so one more than the most kept means the last kept is whole.
                    full = text.matches("[Event ").count() > IMPORTS_MAX;
                    if full {
                        return Err(CoreError::new("enough imported games"));
                    }
                    Ok(())
                })
                .await;
            if !full {
                read?;
            }
            Ok(read_imports(&text))
        })
        .await
    }

    /// The games `account` bookmarked, newest first, from its side.
    pub async fn bookmarked_games(&self, account: &str) -> CoreResult<Reply<Vec<LichessGame>>> {
        let reply = self
            .as_account(account, UsageKind::Profile, |auth| async move {
                self.client()
                    .get("/api/games/export/bookmarks", &auth)
                    .query(&[
                        ("max", BOOKMARKS_MAX.to_string()),
                        ("moves", "false".to_string()),
                        ("opening", "true".to_string()),
                    ])
                    .lane(Lane::Export)
                    .records("game", BOOKMARKS_MAX, |raw: GameJson| {
                        Some(normalize_game(&raw, account))
                    })
                    .await
            })
            .await?;
        Ok(reply)
    }
}

/* ── Lines ── */

fn label(perf: &str) -> String {
    RATING_DISPLAY_NAMES
        .iter()
        .find(|(key, _)| *key == perf)
        .map_or_else(|| perf.to_string(), |(_, name)| (*name).to_string())
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn item(kind: ActivityKind, text: String) -> ActivityItem {
    ActivityItem {
        kind,
        text,
        username: None,
        game_id: None,
        rating: None,
    }
}

/// A score as "7 wins, 3 losses, 2 draws", leaving out the noughts.
fn score_text(score: &ScoreRaw) -> String {
    let parts: Vec<String> = [
        (&score.win, "win", "wins"),
        (&score.loss, "loss", "losses"),
        (&score.draw, "draw", "draws"),
    ]
    .into_iter()
    .filter_map(|(n, one, many)| {
        let n = count(n);
        (n > 0).then(|| plural(n, one, many))
    })
    .collect();
    parts.join(", ")
}

/// `rp: { before, after }`, rounded.
fn rating_change(rp: &Loose<RatingRaw>) -> Option<RatingChange> {
    rp.0.as_ref().map(|rp| RatingChange {
        before: rp.before.round(),
        after: rp.after.round(),
    })
}

fn read_leaderboard(body: &LeaderboardRaw, perf: &str) -> Vec<LeaderboardEntry> {
    each(&body.users)
        .filter_map(|user| {
            let stats = user.perfs.0.as_ref()?.get(perf)?.0.as_ref()?;
            Some(LeaderboardEntry {
                username: text(&user.username)?,
                title: text(&user.title),
                rating: stats.rating.0?,
                progress: stats.progress.0.unwrap_or(0.0),
                online: user.online.0,
            })
        })
        .collect()
}

/// The imported games in a PGN download, at most `IMPORTS_MAX`: each with moves or a position
/// set up (an empty FEN tag sets none up).
fn read_imports(text: &str) -> Vec<UploadedGame> {
    kchess_domain::pgn::parse_pgn(text)
        .iter()
        .filter(|game| {
            game.main_line().next().is_some() || kchess_domain::position::setup_fen(game).is_some()
        })
        .take(IMPORTS_MAX)
        .map(|game| {
            let tag = |name: &str| {
                game.header(name)
                    .map(str::trim)
                    .filter(|value| !value.is_empty() && *value != "?")
                    .map(str::to_string)
            };
            UploadedGame {
                white: tag("White").unwrap_or_else(|| "?".into()),
                black: tag("Black").unwrap_or_else(|| "?".into()),
                result: game
                    .header("Result")
                    .map_or(GameResult::Unknown, GameResult::parse),
                event: tag("Event"),
                date: tag("Date").filter(|date| date != "????.??.??"),
                pgn: kchess_domain::pgn::make_pgn(game),
            }
        })
        .collect()
}

fn read_suggestions(body: &SuggestionsRaw) -> Vec<PlayerSuggestion> {
    each(&body.result)
        .filter_map(|user| {
            Some(PlayerSuggestion {
                username: text(&user.name).or_else(|| text(&user.id))?,
                title: text(&user.title),
                online: user.online.0,
            })
        })
        .collect()
}

/// One day of activity as lines.
fn activity_items(day: &DayRaw) -> Vec<ActivityItem> {
    let mut items = Vec::new();
    game_items(day, &mut items);
    puzzle_items(day, &mut items);
    event_items(day, &mut items);
    follow_items(day, &mut items);
    community_items(day, &mut items);
    items
}

/// Games played, by speed.
fn game_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    let games = day.games.0.iter().flat_map(|games| &games.0);
    for (perf, score) in games {
        let Some(score) = &score.0 else { continue };
        let n = count(&score.win) + count(&score.loss) + count(&score.draw);
        if n == 0 {
            continue;
        }
        let name = label(perf);
        items.push(ActivityItem {
            rating: rating_change(&score.rp),
            ..item(
                ActivityKind::Games,
                format!(
                    "Played {}: {}",
                    plural(n, &format!("{name} game"), &format!("{name} games")),
                    score_text(score),
                ),
            )
        });
    }
}

/// Puzzles solved and puzzle runs.
fn puzzle_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    if let Some(puzzles) = day
        .puzzles
        .0
        .as_ref()
        .and_then(|puzzles| puzzles.score.0.as_ref())
    {
        let solved = count(&puzzles.win);
        let failed = count(&puzzles.loss);
        if solved + failed > 0 {
            let mut text = if solved == 0 {
                format!("Failed {}", plural(failed, "puzzle", "puzzles"))
            } else {
                format!("Solved {}", plural(solved, "puzzle", "puzzles"))
            };
            if solved > 0 && failed > 0 {
                text.push_str(&format!(", failed {failed}"));
            }
            items.push(ActivityItem {
                rating: rating_change(&puzzles.rp),
                ..item(ActivityKind::Puzzles, text)
            });
        }
    }
    for (runs, name) in [
        (&day.storm, "Puzzle Storm"),
        (&day.racer, "Puzzle Racer"),
        (&day.streak, "Puzzle Streak"),
    ] {
        let Some(runs) = &runs.0 else { continue };
        let n = count(&runs.runs);
        if n > 0 {
            items.push(item(
                ActivityKind::Puzzles,
                format!(
                    "Played {name}: {}, best {}",
                    plural(n, "run", "runs"),
                    count(&runs.score)
                ),
            ));
        }
    }
}

/// Tournament results and correspondence play.
fn event_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    let best = day
        .tournaments
        .0
        .iter()
        .flat_map(|tournaments| each(&tournaments.best));
    for best in best {
        let Some(name) = best.tournament.0.as_ref().and_then(|t| text(&t.name)) else {
            continue;
        };
        let mut text = format!("Ranked #{} in {name}", count(&best.rank));
        if let Some(percent) = best.rank_percent.0 {
            text.push_str(&format!(" (top {percent}%)"));
        }
        text.push_str(&format!(
            " · {}",
            plural(count(&best.nb_games), "game", "games")
        ));
        items.push(item(ActivityKind::Tournament, text));
    }
    if let Some(moves) = &day.correspondence_moves.0
        && count(&moves.nb) > 0
    {
        let games = moves.games.0.as_ref().map_or(0, Vec::len) as u64;
        items.push(item(
            ActivityKind::Correspondence,
            format!(
                "Played {} in {}",
                plural(count(&moves.nb), "move", "moves"),
                plural(games, "correspondence game", "correspondence games")
            ),
        ));
    }
    let ends = day.correspondence_ends.0.iter().flat_map(|ends| &ends.0);
    for (_, ended) in ends {
        let score = ended
            .0
            .as_ref()
            .and_then(|ended| ended.score.0.as_ref())
            .map(score_text)
            .unwrap_or_default();
        if !score.is_empty() {
            items.push(item(
                ActivityKind::Correspondence,
                format!("Finished correspondence games: {score}"),
            ));
        }
    }
}

/// Followers gained and players followed.
fn follow_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    let Some(follows) = &day.follows.0 else {
        return;
    };
    if let Some(followers) = &follows.followers.0 {
        let listed = followers.ids.0.as_ref().map_or(0, Vec::len) as u64;
        let gained = count(&followers.nb).max(listed);
        if gained > 0 {
            items.push(item(
                ActivityKind::Follow,
                format!("Gained {}", plural(gained, "follower", "followers")),
            ));
        }
    }
    let followed = follows
        .followed
        .0
        .iter()
        .flat_map(|followed| each(&followed.ids));
    for name in followed.filter(|name| !name.is_empty()) {
        items.push(ActivityItem {
            username: Some(name.clone()),
            ..item(ActivityKind::Follow, format!("Started following {name}"))
        });
    }
}

/// Studies, teams, forum posts, simuls, practice, patronage and streams.
fn community_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    let named = |list: &List<NamedRaw>| -> Vec<String> {
        each(list).filter_map(|entry| text(&entry.name)).collect()
    };
    for name in named(&day.studies) {
        items.push(item(
            ActivityKind::Study,
            format!("Created the study {name}"),
        ));
    }
    for name in named(&day.teams) {
        items.push(item(ActivityKind::Team, format!("Joined the team {name}")));
    }
    for name in each(&day.posts).filter_map(|topic| text(&topic.topic_name)) {
        items.push(item(ActivityKind::Post, format!("Posted in {name}")));
    }
    for name in named(&day.simuls) {
        items.push(item(
            ActivityKind::Simul,
            format!("Took part in the simul {name}"),
        ));
    }
    for name in named(&day.practice) {
        items.push(item(ActivityKind::Puzzles, format!("Practised {name}")));
    }
    if let Some(months) = day.patron.0.as_ref().and_then(|patron| patron.months.0) {
        items.push(item(
            ActivityKind::Patron,
            format!(
                "Supported Lichess for {}",
                plural(months, "month", "months")
            ),
        ));
    }
    if day.stream.0 == Some(true) {
        items.push(item(
            ActivityKind::Stream,
            "Streamed on Lichess".to_string(),
        ));
    }
}

/// `/api/user/{u}/activity` (kept in the cache as Lichess sent it) as days of lines; a day with
/// nothing to show, or without its start, is left out.
pub(crate) fn read_activity(body: &Value) -> Vec<ActivityDay> {
    let days: Vec<Loose<DayRaw>> = read(body).unwrap_or_default();
    days.iter()
        .filter_map(|day| {
            let day = day.0.as_ref()?;
            let items = activity_items(day);
            let start = day.interval.0.as_ref()?.start.0?;
            (!items.is_empty()).then_some(ActivityDay { start, items })
        })
        .collect()
}

/// `name`'s activity as timeline entries.
fn player_timeline(name: &str, days: Vec<ActivityDay>) -> Vec<TimelineEntry> {
    days.into_iter()
        .flat_map(|day| {
            day.items.into_iter().map(move |item| TimelineEntry {
                date: day.start,
                player: name.to_string(),
                item,
            })
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_leaderboard_of_one_category() {
        let body = json!({ "users": [
            { "id": "a", "username": "Alice", "title": "GM", "online": true,
              "perfs": { "blitz": { "rating": 3100, "progress": 12 } } },
            { "id": "b", "username": "Bob", "perfs": { "bullet": { "rating": 3000 } } },
        ] });
        let board = read_leaderboard(&read(&body).unwrap(), "blitz");
        assert_eq!(board.len(), 1);
        assert_eq!(board[0].username, "Alice");
        assert_eq!(board[0].title.as_deref(), Some("GM"));
        assert_eq!(board[0].progress, 12.0);
    }

    #[test]
    fn writes_a_day_of_activity_as_lines() {
        let body = json!([{
            "interval": { "start": 1000, "end": 2000 },
            "games": { "blitz": { "win": 7, "loss": 3, "draw": 0, "rp": { "before": 1650, "after": 1672 } } },
            "puzzles": { "score": { "win": 15, "loss": 3, "draw": 0 } },
            "tournaments": { "nb": 1, "best": [{ "tournament": { "id": "x", "name": "Hourly Blitz Arena" },
                "nbGames": 8, "rank": 3, "rankPercent": 5 }] },
            "follows": { "in": { "ids": ["c", "d"] }, "out": { "ids": ["Erin"] } },
        }, { "interval": { "start": 0, "end": 1000 } }]);
        let days = read_activity(&body);
        assert_eq!(days.len(), 1, "a day with nothing to show is left out");
        let lines: Vec<&str> = days[0]
            .items
            .iter()
            .map(|item| item.text.as_str())
            .collect();
        assert_eq!(
            lines,
            [
                "Played 10 Blitz games: 7 wins, 3 losses",
                "Solved 15 puzzles, failed 3",
                "Ranked #3 in Hourly Blitz Arena (top 5%) · 8 games",
                "Gained 2 followers",
                "Started following Erin",
            ]
        );
        assert_eq!(days[0].items[4].username.as_deref(), Some("Erin"));
        // The rating is its own field, so it lines up beside the text.
        assert_eq!(
            days[0].items[0].rating,
            Some(RatingChange {
                before: 1650.,
                after: 1672.
            })
        );
        assert_eq!(days[0].items[1].rating, None);
    }

    #[test]
    fn writes_every_kind_of_activity() {
        let body = json!([{
            "interval": { "start": 5000 },
            "games": { "chess960": { "win": 1 }, "bullet": { "draw": 1, "rp": { "before": 1500.4 } } },
            "puzzles": { "score": { "win": 1, "loss": 0, "rp": { "before": 1500, "after": 1510 } } },
            "storm": { "runs": 2, "score": 31 },
            "racer": { "runs": 1, "score": 20 },
            "streak": { "runs": 0, "score": 9 },
            "tournaments": { "best": [{ "tournament": {}, "rank": 1 }, { "tournament": { "name": "Swiss" }, "rank": 2, "nbGames": 1 }] },
            "correspondenceMoves": { "nb": 1, "games": [{ "id": "a" }] },
            "correspondenceEnds": { "correspondence": { "score": { "win": 1, "loss": 2 } }, "empty": { "score": {} } },
            "follows": { "in": { "nb": 1 }, "out": { "ids": ["", 3] } },
            "studies": [{ "name": "Openings" }, { "id": "unnamed" }],
            "teams": [{ "name": "Club" }],
            "posts": [{ "topicName": "Hello" }],
            "simuls": [{ "name": "Simul" }],
            "practice": [{ "name": "Checkmates" }],
            "patron": { "months": 1 },
            "stream": true,
        }, { "games": { "blitz": { "win": 1 } } }]);
        let days = read_activity(&body);
        // A day without its start is left out.
        assert_eq!(days.len(), 1);
        let lines: Vec<(&str, &str)> = days[0]
            .items
            .iter()
            .map(|item| (item.kind.as_str(), item.text.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                // In the order Lichess lists them.
                ("games", "Played 1 Chess960 game: 1 win"),
                ("games", "Played 1 Bullet game: 1 draw"),
                ("puzzles", "Solved 1 puzzle"),
                ("puzzles", "Played Puzzle Storm: 2 runs, best 31"),
                ("puzzles", "Played Puzzle Racer: 1 run, best 20"),
                ("tournament", "Ranked #2 in Swiss · 1 game"),
                ("correspondence", "Played 1 move in 1 correspondence game"),
                (
                    "correspondence",
                    "Finished correspondence games: 1 win, 2 losses"
                ),
                ("follow", "Gained 1 follower"),
                ("study", "Created the study Openings"),
                ("team", "Joined the team Club"),
                ("post", "Posted in Hello"),
                ("simul", "Took part in the simul Simul"),
                ("puzzles", "Practised Checkmates"),
                ("patron", "Supported Lichess for 1 month"),
                ("stream", "Streamed on Lichess"),
            ]
        );
    }

    #[test]
    fn a_field_of_another_shape_leaves_the_rest_of_the_day() {
        let body = json!([{
            "interval": { "start": 7000 },
            "games": "blitz",
            "puzzles": 5,
            "storm": { "runs": "two" },
            "tournaments": { "best": { "rank": 1 } },
            "follows": { "in": [], "out": { "ids": "Erin" } },
            "teams": [{ "name": "Club" }, "Club 2", { "name": 3 }],
            "stream": "yes",
        }, "not a day"]);
        let days = read_activity(&body);
        assert_eq!(days.len(), 1);
        let lines: Vec<&str> = days[0]
            .items
            .iter()
            .map(|item| item.text.as_str())
            .collect();
        assert_eq!(lines, ["Joined the team Club"]);
    }

    #[test]
    fn a_day_of_only_failed_puzzles_says_so() {
        let body = json!([{ "interval": { "start": 0, "end": 1000 },
                            "puzzles": { "score": { "win": 0, "loss": 1, "draw": 0 } } }]);
        assert_eq!(read_activity(&body)[0].items[0].text, "Failed 1 puzzle");
    }

    #[test]
    fn a_players_activity_reads_as_timeline_lines() {
        let body = json!([{
            "interval": { "start": 2000, "end": 3000 },
            "puzzles": { "score": { "win": 2, "loss": 0, "draw": 0 } },
            "follows": { "out": { "ids": ["Erin"] } },
        }]);
        let entries = player_timeline("Dana", read_activity(&body));
        let lines: Vec<(f64, &str, &str, Option<&str>)> = entries
            .iter()
            .map(|entry| {
                (
                    entry.date,
                    entry.player.as_str(),
                    entry.item.text.as_str(),
                    entry.item.username.as_deref(),
                )
            })
            .collect();
        // The player is the entry's; a name in the line stays the line's own link.
        assert_eq!(
            lines,
            [
                (2000., "Dana", "Solved 2 puzzles", None),
                (2000., "Dana", "Started following Erin", Some("Erin")),
            ]
        );
    }

    #[test]
    fn suggests_players_by_name_or_id() {
        let body = json!({ "result": [
            { "name": "Alice", "title": "IM", "online": true },
            { "id": "bob" },
            { "title": "GM" },
        ] });
        let names: Vec<(String, Option<String>)> = read_suggestions(&read(&body).unwrap())
            .into_iter()
            .map(|user| (user.username, user.title))
            .collect();
        assert_eq!(
            names,
            [
                ("Alice".to_string(), Some("IM".to_string())),
                ("bob".to_string(), None)
            ]
        );
    }
}
