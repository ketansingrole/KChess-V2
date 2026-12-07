//! What an opening page shows beside the explorer: the line's Wikibooks description (“Chess
//! Opening Theory”, CC BY-SA 4.0, fetched when asked and never bundled) and its popularity over
//! time from the Lichess explorer's history. Both are saved like the other lookups, so a page seen
//! once still shows them offline.

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::lichess::decode::{Loose, Object, object, present};

use super::{PositionLookups, explorer_error};
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{DescriptionBlock, OpeningDescription, PopularityMonth};
use kchess_domain::training::openings::{line_fens, wikibooks_title};

/// Saved descriptions (and pages that do not exist) are fresh for a week; so is popularity.
const FRESH_MS: i64 = 7 * 86_400_000;
const MAX_BYTES: usize = 400_000;
/// Months with fewer games at the earlier position give no honest share, so they are left out.
const MIN_MONTH_GAMES: i64 = 100;
const MAX_BLOCKS: usize = 40;
const MAX_BLOCK_UNITS: usize = 3_000;
/// Sections after which a Wikibooks opening page holds no more description.
const STOP_HEADINGS: &[&str] = &[
    "References",
    "Theory table",
    "Statistics",
    "External links",
    "See also",
    "Further reading",
    "Sources",
    "Notes",
    "Footnotes",
];
/// Wikibooks' editing notes, which are not about the opening.
const BOILERPLATE: &[&str] = &["When contributing to this Wikibook", "This page is a stub"];

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedDescription {
    fetched_at: i64,
    page: Option<OpeningDescription>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedPopularity {
    fetched_at: i64,
    months: Vec<PopularityMonth>,
}

/// One position's explorer history, saved apart from the lines it is part of: a line's parent is
/// its sibling lines' parent too, and the child of the line before it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedHistory {
    fetched_at: i64,
    history: Value,
}

/// A line the opening pages know: at most 200 moves, legal from the start.
fn legal_line(moves: &[String]) -> CoreResult<&[String]> {
    if moves.len() > 200 || line_fens(moves).is_none() {
        return Err(CoreError::new("That line is not legal."));
    }
    Ok(moves)
}

/// The blocks of a Wikibooks plain-text extract: paragraphs, and the section headings between
/// them (a short line after a blank gap), until the reference sections.
pub(crate) fn description_blocks(extract: &str) -> Vec<DescriptionBlock> {
    let mut blocks = Vec::new();
    for (index, section) in extract.split("\n\n\n").enumerate() {
        let mut lines = section
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty());
        let Some(first) = lines.clone().next() else {
            continue;
        };
        // The page's own title line (“2. f4 · King's gambit”) repeats the opening page's title.
        let heading = !first.ends_with(['.', '!', '?', ':', ')']) && first.chars().count() <= 80;
        if index == 0 && first.contains(" · ") {
            lines.next();
        } else if index > 0 && heading {
            if STOP_HEADINGS
                .iter()
                .any(|stop| first.eq_ignore_ascii_case(stop))
            {
                break;
            }
            lines.next();
            blocks.push(DescriptionBlock {
                heading: true,
                text: first.to_string(),
            });
        }
        for line in lines {
            if BOILERPLATE.iter().any(|note| line.starts_with(note)) {
                continue;
            }
            blocks.push(DescriptionBlock {
                heading: false,
                text: line.chars().take(MAX_BLOCK_UNITS).collect(),
            });
        }
        if blocks.len() >= MAX_BLOCKS {
            blocks.truncate(MAX_BLOCKS);
            break;
        }
    }
    // A heading with nothing below it says nothing.
    while blocks.last().is_some_and(|block| block.heading) {
        blocks.pop();
    }
    blocks
}

/// An explorer history answer (`GET /lichess/history`), as far as popularity reads it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct History {
    history: Loose<Vec<Object<HistoryMonth>>>,
}

/// A month of a history: its games by result. One without a month of text is skipped.
#[derive(Deserialize)]
struct HistoryMonth {
    month: String,
    #[serde(default)]
    white: Loose<i64>,
    #[serde(default)]
    draws: Loose<i64>,
    #[serde(default)]
    black: Loose<i64>,
}

/// The history an explorer answer holds, kept for the cache as Lichess sent it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct HistoryKept {
    /// Present, null included, it is kept; absent, the cache keeps no months.
    #[serde(deserialize_with = "present")]
    history: Option<Value>,
}

/// Monthly shares of a line's last move: its games over the games at the position before it.
/// Months with fewer than `MIN_MONTH_GAMES` games at the earlier position are left out.
pub(crate) fn popularity(parent: &Value, child: &Value) -> Vec<PopularityMonth> {
    let months = |raw: &Value| -> Vec<(String, i64)> {
        let history: History = object(raw).unwrap_or_default();
        history
            .history
            .0
            .unwrap_or_default()
            .into_iter()
            .filter_map(|entry| {
                let entry = entry.0?;
                let count = |count: Loose<i64>| count.0.unwrap_or(0);
                let valid = entry.month.len() == 7 && entry.month.as_bytes()[4] == b'-';
                valid.then(|| {
                    // Saturating: a count near `i64::MAX` panicked a debug build and wrapped in release.
                    let games = count(entry.white)
                        .saturating_add(count(entry.draws))
                        .saturating_add(count(entry.black));
                    (entry.month, games)
                })
            })
            .collect()
    };
    let child: std::collections::HashMap<String, i64> = months(child).into_iter().collect();
    months(parent)
        .into_iter()
        .filter(|(_, total)| *total >= MIN_MONTH_GAMES)
        .map(|(month, total)| {
            let games = child.get(&month).copied().unwrap_or(0).clamp(0, total);
            PopularityMonth {
                share: games as f64 / total as f64,
                games,
                month,
            }
        })
        .collect()
}

/// A Wikibooks `action=query` answer (`formatversion=2`): its first page.
#[derive(Default, Deserialize)]
#[serde(default)]
struct WikiAnswer {
    query: Object<WikiQuery>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct WikiQuery {
    pages: Loose<WikiPages>,
}

/// The pages of a query: a list, or (as a JSON pointer reads `/pages/0`) an object keyed `"0"`.
#[derive(Deserialize)]
#[serde(untagged)]
enum WikiPages {
    List(Vec<Object<WikiPage>>),
    Keyed {
        #[serde(rename = "0")]
        first: Object<WikiPage>,
    },
}

impl WikiPages {
    /// The first page, when it is an object.
    fn first(self) -> Option<WikiPage> {
        match self {
            WikiPages::List(pages) => pages.into_iter().next()?.0,
            WikiPages::Keyed { first } => first.0,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct WikiPage {
    /// Present with any value, the page does not exist.
    #[serde(deserialize_with = "present")]
    missing: Option<IgnoredAny>,
    extract: Loose<String>,
    title: Loose<String>,
}

/// The page a Wikibooks answer describes the line with, or None when it has none: no first page,
/// a missing one, or one with nothing but headings.
fn described(raw: Object<WikiAnswer>, title: &str, now: i64) -> Option<OpeningDescription> {
    let page = raw
        .0
        .and_then(|raw| raw.query.0)
        .and_then(|query| query.pages.0)
        .and_then(WikiPages::first)
        .filter(|page| page.missing.is_none())?;
    let blocks = description_blocks(page.extract.0.as_deref().unwrap_or(""));
    if blocks.iter().all(|block| block.heading) {
        return None;
    }
    let shown = page.title.0.as_deref().unwrap_or(title);
    let path = shown.replace(' ', "_");
    Some(OpeningDescription {
        title: shown.to_string(),
        url: format!("{}{path}", crate::sources::WIKIBOOKS_PAGES),
        blocks,
        fetched_at: now,
    })
}

impl PositionLookups {
    /// The line's Wikibooks page, or None when it has none.
    pub async fn opening_description(
        &self,
        moves: &[String],
    ) -> CoreResult<Option<OpeningDescription>> {
        self.until_closed(self.opening_description_inner(moves))
            .await
    }

    async fn opening_description_inner(
        &self,
        moves: &[String],
    ) -> CoreResult<Option<OpeningDescription>> {
        let moves = legal_line(moves)?;
        let Some(title) = wikibooks_title(moves) else {
            return Ok(None);
        };
        let key = format!("wikibooks:{title}");
        let saved: Option<SavedDescription> = self
            .cache
            .read(&key)
            .await?
            .and_then(|value| serde_json::from_value(value).ok());
        let now = (self.now)();
        if let Some(saved) = &saved
            && now - saved.fetched_at < FRESH_MS
        {
            return Ok(saved.page.clone());
        }
        match self.fetch_description(&title, now).await {
            Ok(page) => {
                let value = json!(SavedDescription {
                    fetched_at: now,
                    page: page.clone(),
                });
                self.cache.write(&key, &value).await?;
                Ok(page)
            }
            // An older copy beats nothing; with none, the page simply shows no description.
            Err(cause) => match saved {
                Some(saved) => Ok(saved.page),
                None => Err(cause),
            },
        }
    }

    async fn fetch_description(
        &self,
        title: &str,
        now: i64,
    ) -> CoreResult<Option<OpeningDescription>> {
        let mut url = reqwest::Url::parse(&self.wikibooks)
            .map_err(|cause| CoreError::caused_by("Invalid Wikibooks URL.", cause))?;
        url.query_pairs_mut()
            .append_pair("action", "query")
            .append_pair("prop", "extracts")
            .append_pair("explaintext", "1")
            .append_pair("exsectionformat", "plain")
            .append_pair("redirects", "1")
            .append_pair("format", "json")
            .append_pair("formatversion", "2")
            .append_pair("titles", title);
        let text = self.wikibooks(url).await?;
        let raw: Object<WikiAnswer> = serde_json::from_str(&text)
            .map_err(|_| CoreError::new("The opening description could not be read."))?;
        Ok(described(raw, title, now))
    }

    /// The monthly share of the Lichess games (blitz, rapid and
    /// classical) at the position before the line's last move that went on with it.
    pub async fn opening_popularity(&self, moves: &[String]) -> CoreResult<Vec<PopularityMonth>> {
        self.until_closed(self.opening_popularity_inner(moves))
            .await
    }

    async fn opening_popularity_inner(&self, moves: &[String]) -> CoreResult<Vec<PopularityMonth>> {
        let moves = legal_line(moves)?;
        let fens = line_fens(moves).unwrap_or_default();
        let (Some(parent), Some(child)) = (fens.iter().rev().nth(1), fens.last()) else {
            return Ok(Vec::new());
        };
        let key = format!("popularity:{parent}:{child}");
        let saved: Option<SavedPopularity> = self
            .cache
            .read(&key)
            .await?
            .and_then(|value| serde_json::from_value(value).ok());
        let now = (self.now)();
        if let Some(saved) = &saved
            && now - saved.fetched_at < FRESH_MS
        {
            return Ok(saved.months.clone());
        }
        let attempt = async {
            let parent = self.history(parent, now).await?;
            let child = self.history(child, now).await?;
            Ok::<_, CoreError>(popularity(&parent, &child))
        };
        match attempt.await {
            Ok(months) => {
                let value = json!(SavedPopularity {
                    fetched_at: now,
                    months: months.clone(),
                });
                self.cache.write(&key, &value).await?;
                Ok(months)
            }
            Err(cause) => match saved {
                Some(saved) => Ok(saved.months),
                None => Err(cause),
            },
        }
    }

    /// A position's history, the saved one while it is fresh (or when asking again fails).
    async fn history(&self, fen: &str, now: i64) -> CoreResult<Value> {
        let key = format!("history:{fen}");
        let saved: Option<SavedHistory> = self
            .cache
            .read(&key)
            .await?
            .and_then(|value| serde_json::from_value(value).ok());
        if let Some(saved) = &saved
            && now - saved.fetched_at < FRESH_MS
        {
            return Ok(json!({ "history": saved.history }));
        }
        match self.fetch_history(fen).await {
            Ok(raw) => {
                let kept: HistoryKept = object(&raw).unwrap_or_default();
                let history = kept.history.unwrap_or_else(|| json!([]));
                let value = json!(SavedHistory {
                    fetched_at: now,
                    history,
                });
                self.cache.write(&key, &value).await?;
                Ok(raw)
            }
            Err(cause) => match saved {
                Some(saved) => Ok(json!({ "history": saved.history })),
                None => Err(cause),
            },
        }
    }

    async fn fetch_history(&self, fen: &str) -> CoreResult<Value> {
        let text = self
            .explorer_get("/lichess/history")
            .await?
            .query(&[
                ("variant", "standard"),
                ("fen", fen),
                ("speeds", "blitz,rapid,classical"),
            ])
            .max_bytes(MAX_BYTES, "Opening popularity returned too much data.")
            .read_text(None)
            .await
            .map_err(|cause| {
                explorer_error(
                    cause,
                    "Opening popularity could not be loaded. Check your connection.",
                )
            })?;
        serde_json::from_str(&text)
            .map_err(|_| CoreError::new("Opening popularity could not be read."))
    }

    /// A Wikibooks page, answered within the lookup deadline and `MAX_BYTES`. Wikibooks has
    /// nothing to do with Lichess, so no failure asks for a Lichess login.
    async fn wikibooks(&self, url: reqwest::Url) -> CoreResult<String> {
        const WHAT: &str = "The opening description";
        let unreachable = || {
            CoreError::new(format!(
                "{WHAT} could not be loaded. Check your connection."
            ))
            .with_kind(ErrorKind::Offline)
        };
        let attempt = async {
            let response = self.http.get(url).send().await.map_err(|_| unreachable())?;
            if !response.status().is_success() {
                return Err(CoreError::new(format!(
                    "{WHAT} could not be loaded. Try again shortly."
                ))
                .with_kind(ErrorKind::Unavailable));
            }
            crate::lichess::client::read_body(
                response,
                &self.lifetime,
                (MAX_BYTES, "The opening description returned too much data."),
                None,
            )
            .await
        };
        tokio::time::timeout(self.timeout, attempt)
            .await
            .map_err(|_| {
                CoreError::new(format!("{WHAT} took too long to load."))
                    .with_kind(ErrorKind::TimedOut)
            })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_wikibooks_extract_as_paragraphs_and_headings() {
        let extract = "\n2. f4 · King's gambit\nWhite attacks the pawn.\nIt is aggressive.\n\n\nAccept the gambit\n2...exf4 is the main move.\n\n\nWhen contributing to this Wikibook, please follow the Conventions.\n\n\nReferences\nSome book.";
        let blocks = description_blocks(extract);
        let texts: Vec<(&str, bool)> = blocks
            .iter()
            .map(|b| (b.text.as_str(), b.heading))
            .collect();
        assert_eq!(
            texts,
            [
                ("White attacks the pawn.", false),
                ("It is aggressive.", false),
                ("Accept the gambit", true),
                ("2...exf4 is the main move.", false),
            ]
        );
        assert!(description_blocks("").is_empty());
        assert!(description_blocks("\n\n\nReferences\nA book.").is_empty());
    }

    /// A month whose counts add past `i64::MAX` once panicked a debug build (and wrapped to a
    /// negative total in release, dropping the month): its total now stops at the largest count.
    #[test]
    fn a_month_counted_past_the_largest_number_is_kept() {
        let parent = json!({"history": [
            {"month": "2024-01", "white": i64::MAX, "draws": i64::MAX, "black": 1}
        ]});
        let child = json!({"history": [{"month": "2024-01", "white": 5}]});
        let months = popularity(&parent, &child);
        assert_eq!(months.len(), 1);
        assert_eq!(months[0].games, 5);
    }

    #[test]
    fn popularity_is_the_share_of_the_earlier_positions_games() {
        let parent = json!({ "history": [
            { "month": "2024-01", "white": 50, "draws": 10, "black": 40 },
            { "month": "2024-02", "white": 0, "draws": 0, "black": 0 },
            { "month": "2024-03", "white": 100, "draws": 0, "black": 100 },
            { "month": "bad", "white": 1 }
        ] });
        let child = json!({ "history": [
            { "month": "2024-01", "white": 10, "draws": 5, "black": 10 },
            { "month": "2024-03", "white": 30, "draws": 0, "black": 20 }
        ] });
        let months = popularity(&parent, &child);
        assert_eq!(
            months,
            [
                PopularityMonth {
                    month: "2024-01".into(),
                    share: 0.25,
                    games: 25
                },
                PopularityMonth {
                    month: "2024-03".into(),
                    share: 0.25,
                    games: 50
                },
            ]
        );
        assert!(popularity(&json!({}), &child).is_empty());
    }

    /// A line is at most 200 legal moves: the 200th is kept, a 201st or an illegal move refused.
    #[test]
    fn a_line_is_at_most_two_hundred_legal_moves() {
        let shuffle = |count: usize| -> Vec<String> {
            ["g1f3", "g8f6", "f3g1", "f6g8"]
                .iter()
                .cycle()
                .take(count)
                .map(|step| step.to_string())
                .collect()
        };
        let longest = shuffle(200);
        assert_eq!(legal_line(&longest).ok(), Some(longest.as_slice()));
        let refused = |moves: &[String]| legal_line(moves).err().map(|cause| cause.message);
        let not_legal = Some("That line is not legal.".to_string());
        assert_eq!(refused(&shuffle(201)), not_legal);
        assert_eq!(refused(&["e2e5".to_string()]), not_legal);
        assert_eq!(refused(&[]), None);
    }

    /// Odd shapes a field of an answer may take.
    fn odd_values() -> Vec<Value> {
        vec![
            json!(null),
            json!(true),
            json!(0),
            json!(-3),
            json!(2.5),
            json!(1e19),
            json!(u64::MAX),
            json!(i64::MAX),
            json!(""),
            json!("2024-01"),
            json!("bad"),
            json!([]),
            json!([{ "month": "2024-01", "white": 200 }]),
            json!({}),
            json!({ "0": { "title": "Keyed" } }),
        ]
    }

    /// `value` with the field at `path` (a key in an object or an index in a list) removed, and
    /// given each odd value.
    fn variants(value: &Value, path: &[&str]) -> Vec<Value> {
        fn at<'a>(value: &'a mut Value, path: &[&str]) -> &'a mut Value {
            path.iter().fold(value, |value, key| match value {
                Value::Array(items) => &mut items[key.parse::<usize>().unwrap()],
                other => &mut other[*key],
            })
        }
        let (last, parent) = path.split_last().unwrap();
        let mut cases = Vec::new();
        let mut removed = value.clone();
        match at(&mut removed, parent) {
            Value::Object(map) => {
                map.remove(*last);
            }
            Value::Array(items) => {
                items.remove(last.parse::<usize>().unwrap());
            }
            _ => unreachable!(),
        }
        cases.push(removed);
        for odd in odd_values() {
            let mut changed = value.clone();
            *at(&mut changed, path) = odd;
            cases.push(changed);
        }
        cases
    }

    /// The popularity reader this replaced, which picked each field from the JSON.
    fn popularity_by_value(parent: &Value, child: &Value) -> Vec<PopularityMonth> {
        let months = |raw: &Value| -> Vec<(String, i64)> {
            raw.get("history")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .filter_map(|entry| {
                            let month = entry.get("month")?.as_str()?;
                            let count =
                                |key: &str| entry.get(key).and_then(Value::as_i64).unwrap_or(0);
                            let valid = month.len() == 7 && month.as_bytes()[4] == b'-';
                            valid.then(|| {
                                (
                                    month.to_string(),
                                    count("white")
                                        .saturating_add(count("draws"))
                                        .saturating_add(count("black")),
                                )
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let child: std::collections::HashMap<String, i64> = months(child).into_iter().collect();
        months(parent)
            .into_iter()
            .filter(|(_, total)| *total >= MIN_MONTH_GAMES)
            .map(|(month, total)| {
                let games = child.get(&month).copied().unwrap_or(0).clamp(0, total);
                PopularityMonth {
                    share: games as f64 / total as f64,
                    games,
                    month,
                }
            })
            .collect()
    }

    /// A history answer missing a field, or with one of another shape, reads as it did when each
    /// was picked from the JSON; the cache keeps what it kept.
    #[test]
    fn histories_keep_their_fallbacks() {
        // `GET /lichess/history` as the explorer answers it.
        let recorded = json!({
            "history": [
                { "month": "2024-01", "white": 500, "draws": 100, "black": 400 },
                { "month": "2024-02", "white": 70, "draws": 10, "black": 60 }
            ],
            "opening": { "eco": "C20", "name": "King's Pawn Game" }
        });
        let child = json!({ "history": [
            { "month": "2024-01", "white": 100, "draws": 20, "black": 80 },
            { "month": "2024-02", "white": 7, "draws": 1, "black": 6 }
        ] });
        let mut cases = vec![
            recorded.clone(),
            json!({}),
            json!(null),
            json!([[{ "month": "2024-01", "white": 500 }]]),
        ];
        cases.extend(variants(&recorded, &["history"]));
        cases.extend(variants(&recorded, &["history", "0"]));
        for key in ["month", "white", "draws", "black"] {
            cases.extend(variants(&recorded, &["history", "0", key]));
        }
        // A month as a list in field order is not a month.
        cases.push(json!({ "history": [["2024-01", 500, 100, 400]] }));
        for case in &cases {
            assert_eq!(
                popularity(case, &child),
                popularity_by_value(case, &child),
                "{case}"
            );
            assert_eq!(
                popularity(&recorded, case),
                popularity_by_value(&recorded, case),
                "{case}"
            );
            let kept: HistoryKept = object(case).unwrap_or_default();
            assert_eq!(
                kept.history.unwrap_or_else(|| json!([])),
                case.get("history").cloned().unwrap_or_else(|| json!([])),
                "{case}"
            );
        }
        assert_eq!(popularity(&recorded, &child).len(), 2);
    }

    /// The description reader this replaced, which picked each field from the JSON.
    fn described_by_value(raw: &Value, title: &str, now: i64) -> Option<OpeningDescription> {
        let page = raw.pointer("/query/pages/0")?;
        if page.get("missing").is_some() {
            return None;
        }
        let extract = page.get("extract").and_then(Value::as_str).unwrap_or("");
        let blocks = description_blocks(extract);
        if blocks.iter().all(|block| block.heading) {
            return None;
        }
        let shown = page.get("title").and_then(Value::as_str).unwrap_or(title);
        let path = shown.replace(' ', "_");
        Some(OpeningDescription {
            title: shown.to_string(),
            url: format!("{}{path}", crate::sources::WIKIBOOKS_PAGES),
            blocks,
            fetched_at: now,
        })
    }

    /// A Wikibooks answer missing a field, or with one of another shape, describes the line as
    /// it did when each was picked from the JSON.
    #[test]
    fn descriptions_keep_their_fallbacks() {
        // `action=query&prop=extracts&formatversion=2` as Wikibooks answers it.
        let recorded = json!({
            "batchcomplete": true,
            "query": {
                "normalized": [{ "fromencoded": false, "from": "a", "to": "A" }],
                "pages": [{
                    "pageid": 12345,
                    "ns": 0,
                    "title": "Chess Opening Theory/1. e4",
                    "extract": "1. e4 · King's pawn\nThe most popular first move.\n\n\nReferences\nA book."
                }]
            }
        });
        let missing = json!({ "query": { "pages": [
            { "ns": 0, "title": "Chess Opening Theory/1. a3", "missing": true }
        ] } });
        let keyed = json!({ "query": { "pages": {
            "0": { "title": "Keyed page", "extract": "Text." },
            "1": { "title": "Second" }
        } } });
        let mut cases = vec![
            recorded.clone(),
            missing.clone(),
            keyed.clone(),
            json!({}),
            json!(null),
            json!([]),
            json!({ "query": { "pages": [] } }),
            json!({ "query": { "pages": { "1": { "extract": "Text." } } } }),
            json!({ "query": [{ "pages": [{ "extract": "Text." }] }] }),
            json!({ "query": { "pages": [["missing", "Text.", "Title"]] } }),
        ];
        for path in [
            &["query"][..],
            &["query", "pages"],
            &["query", "pages", "0"],
            &["query", "pages", "0", "title"],
            &["query", "pages", "0", "extract"],
        ] {
            cases.extend(variants(&recorded, path));
        }
        cases.extend(variants(&missing, &["query", "pages", "0", "missing"]));
        for key in ["0", "title", "extract"] {
            let path: Vec<&str> =
                ["query", "pages", "0", key][..if key == "0" { 3 } else { 4 }].to_vec();
            cases.extend(variants(&keyed, &path));
        }
        for case in &cases {
            let raw: Object<WikiAnswer> = serde_json::from_value(case.clone()).unwrap();
            assert_eq!(
                described(raw, "Fallback", 9),
                described_by_value(case, "Fallback", 9),
                "{case}"
            );
        }
        let read =
            |case: &Value| described(serde_json::from_value(case.clone()).unwrap(), "Fallback", 9);
        assert_eq!(
            read(&recorded).map(|page| page.title),
            Some("Chess Opening Theory/1. e4".into())
        );
        assert_eq!(read(&missing), None);
        assert_eq!(
            read(&keyed).map(|page| page.title),
            Some("Keyed page".into())
        );
    }
}
