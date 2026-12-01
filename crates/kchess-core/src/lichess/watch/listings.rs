//! Broadcast listings and the TV and broadcast requests.

use serde::Deserialize;
use serde_json::Value;

use super::{
    BroadcastRoundPlace, BroadcastRoundRef, BroadcastSummary, BroadcastTourDetail, TV_CHANNELS,
    TvChannel, WatchPlayer,
};
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::client::Lane;
use crate::lichess::decode::{Loose, Millis, Text, read};
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{
    BroadcastSection, ChatLine, ChatRoom, LiveGame, LiveStreamer, PlayerGame, Simul, UsageKind,
};
use kchess_domain::js;

/* ── Broadcast listings (pure) ── */

/// The listing's entries that have a readable tournament;
/// only Lichess's own images are kept. A round's section follows its state.
pub fn broadcast_summaries(entries: &[Value], section: BroadcastSection) -> Vec<BroadcastSummary> {
    entries
        .iter()
        .take(30)
        .filter_map(|entry| {
            let ListingRaw { tour, round } = read(entry)?;
            let ongoing = round.as_ref().is_some_and(|round| round.ongoing);
            let upcoming = round.as_ref().is_some_and(|round| {
                !ongoing && !round.finished && round.finished_at.is_none_or(|at| at == 0.0)
            });
            let section = if ongoing {
                BroadcastSection::Active
            } else if upcoming {
                BroadcastSection::Upcoming
            } else {
                section
            };
            Some(BroadcastSummary {
                players: tour.info.and_then(|info| info.players).map(String::from),
                tour_id: tour.id.into(),
                tour_name: tour.name.into(),
                description: tour.description.map(String::from),
                image: tour
                    .image
                    .map(String::from)
                    .filter(|image| lichess_image(image)),
                round_id: round.as_ref().map(|round| round.id.0.clone()),
                round_name: round.as_ref().map(|round| round.name.0.clone()),
                ongoing: round.as_ref().is_some_and(|round| round.ongoing),
                starts_at: round
                    .as_ref()
                    .and_then(|round| round.starts_at)
                    .map(|at| at.0),
                section,
            })
        })
        .collect()
}

/// The hosts Lichess serves its pictures from: `image.lichess.org`, and the older
/// `image.lichess1.org`, which now sends there. Only these covers are kept; the listing named
/// the first since 2026, so keeping only the second dropped every cover.
const IMAGE_HOSTS: [&str; 2] = ["image.lichess.org", "image.lichess1.org"];

/// Whether `url` is an https address on one of Lichess's picture hosts.
fn lichess_image(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        url.scheme() == "https"
            && url.port().is_none()
            && url
                .host_str()
                .is_some_and(|host| IMAGE_HOSTS.contains(&host))
    })
}

/// An entry of a listing: a tournament and, unless null, its current round.
#[derive(Deserialize)]
struct ListingRaw {
    tour: TourRaw,
    #[serde(default)]
    round: Option<RoundRaw>,
}

#[derive(Deserialize)]
struct InfoRaw {
    #[serde(default)]
    players: Option<Text<500>>,
}

/// A broadcast tournament: absent or null optional fields are fine, other shapes are not.
#[derive(Deserialize)]
struct TourRaw {
    id: Text<12>,
    name: Text<200>,
    #[serde(default)]
    description: Option<Text<4000>>,
    #[serde(default)]
    image: Option<Text<400>>,
    #[serde(default)]
    info: Option<InfoRaw>,
}

/// A broadcast round; absent or null flags are false.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RoundRaw {
    id: Text<12>,
    name: Text<120>,
    #[serde(default, deserialize_with = "flag")]
    ongoing: bool,
    #[serde(default, deserialize_with = "flag")]
    finished: bool,
    #[serde(default)]
    finished_at: Option<f64>,
    #[serde(default)]
    starts_at: Option<Millis>,
}

/// A flag that may be null (false).
fn flag<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Option::<bool>::deserialize(deserializer).map(Option::unwrap_or_default)
}

/// A page of broadcast search results.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageRaw {
    #[serde(default)]
    current_page_results: Loose<Vec<Value>>,
}

/// `/api/broadcast/top`: live, upcoming, then a page of finished broadcasts.
#[derive(Default, Deserialize)]
struct TopRaw {
    #[serde(default)]
    active: Loose<Vec<Value>>,
    #[serde(default)]
    upcoming: Loose<Vec<Value>>,
    #[serde(default)]
    past: Loose<PageRaw>,
}

/// A broadcast round on its own: the tournament it is in.
#[derive(Deserialize)]
struct RoundPlaceRaw {
    #[serde(default)]
    tour: Loose<TourIdRaw>,
}

#[derive(Deserialize)]
struct TourIdRaw {
    #[serde(default)]
    id: Loose<String>,
}

/// A broadcast tournament with its rounds.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TourDetailRaw {
    #[serde(default)]
    tour: Loose<TourRaw>,
    #[serde(default)]
    rounds: Loose<Vec<Loose<RoundRaw>>>,
    #[serde(default)]
    default_round_id: Loose<String>,
}

#[derive(Deserialize)]
struct ChannelUserRaw {
    #[serde(default)]
    name: Loose<String>,
    #[serde(default)]
    title: Loose<String>,
}

/// A TV channel: every field is optional and read when it has the right type.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChannelRaw {
    #[serde(default)]
    user: Loose<ChannelUserRaw>,
    #[serde(default)]
    rating: Loose<f64>,
    #[serde(default)]
    game_id: Loose<String>,
}

/* ── Requests ── */

/// The TV channels with who is playing on each right now.
pub async fn tv_channels(lichess: &Lichess) -> CoreResult<Vec<TvChannel>> {
    let raw: Value = lichess
        .client()
        .get("/api/tv/channels", &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    Ok(TV_CHANNELS
        .iter()
        .map(|(key, label)| {
            let entry: Option<ChannelRaw> = raw.get(*key).and_then(read);
            let (user, rating, game_id) = entry.map_or((None, None, None), |entry| {
                (entry.user.0, entry.rating.0, entry.game_id.0)
            });
            let player = user.and_then(|user| {
                let name = user.name.0.filter(|name| !name.is_empty())?;
                Some(WatchPlayer {
                    name,
                    title: user.title.0,
                    rating,
                })
            });
            TvChannel {
                key: (*key).to_owned(),
                label: (*label).to_owned(),
                game_id,
                player,
            }
        })
        .collect())
}

/// `broadcasts(query)`: the search results for a query, or the broadcasts Lichess features: live,
/// upcoming, then recently finished.
pub async fn broadcasts(
    lichess: &Lichess,
    query: Option<&str>,
) -> CoreResult<Vec<BroadcastSummary>> {
    let query = query.map(js::trim).filter(|q| !q.is_empty());
    if let Some(query) = query {
        let raw: Loose<PageRaw> = lichess
            .client()
            .get(
                "/api/broadcast/search",
                &lichess.anonymous(UsageKind::Watch),
            )
            .query(&[("q", query.to_string()), ("page", "1".to_string())])
            .read_json()
            .await?;
        let entries = raw.0.unwrap_or_default().current_page_results.0;
        return Ok(broadcast_summaries(
            &entries.unwrap_or_default(),
            BroadcastSection::Past,
        ));
    }
    let raw: Loose<TopRaw> = lichess
        .client()
        .get("/api/broadcast/top", &lichess.anonymous(UsageKind::Watch))
        .query(&[("page", "1".to_string())])
        .read_json()
        .await?;
    let TopRaw {
        active,
        upcoming,
        past,
    } = raw.0.unwrap_or_default();
    let past = past.0.unwrap_or_default().current_page_results;
    let mut all = broadcast_summaries(&active.0.unwrap_or_default(), BroadcastSection::Active);
    all.extend(broadcast_summaries(
        &upcoming.0.unwrap_or_default(),
        BroadcastSection::Upcoming,
    ));
    all.extend(broadcast_summaries(
        &past.0.unwrap_or_default(),
        BroadcastSection::Past,
    ));
    Ok(all)
}

/// The tournament a broadcast round is in, as a round's link names only
/// the round.
pub async fn broadcast_round(lichess: &Lichess, id: &str) -> CoreResult<BroadcastRoundPlace> {
    let path = format!("/api/broadcast/-/-/{}", path_segment(id));
    let raw: Loose<RoundPlaceRaw> = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    let tour = raw
        .0
        .and_then(|raw| raw.tour.0)
        .and_then(|tour| tour.id.0)
        .filter(|tour| !tour.is_empty())
        .ok_or_else(|| CoreError::new("Lichess sent an unreadable broadcast."))?;
    Ok(BroadcastRoundPlace {
        tour_id: tour,
        round_id: id.to_owned(),
    })
}

/// A broadcast tournament and its rounds (at most 100).
pub async fn broadcast_tour(lichess: &Lichess, id: &str) -> CoreResult<BroadcastTourDetail> {
    let path = format!("/api/broadcast/{}", path_segment(id));
    let raw: Loose<TourDetailRaw> = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    let unreadable = || CoreError::new("Lichess sent an unreadable broadcast.");
    let TourDetailRaw {
        tour,
        rounds,
        default_round_id,
    } = raw.0.ok_or_else(unreadable)?;
    let tour = tour.0.ok_or_else(unreadable)?;
    let rounds = rounds
        .0
        .map(|rounds| {
            rounds
                .into_iter()
                .take(100)
                .filter_map(|round| round.0)
                .map(|round| BroadcastRoundRef {
                    id: round.id.into(),
                    name: round.name.into(),
                    ongoing: round.ongoing,
                    finished: round.finished,
                    starts_at: round.starts_at.map(|at| at.0),
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(BroadcastTourDetail {
        id: tour.id.into(),
        name: tour.name.into(),
        description: tour.description.map(String::from),
        rounds,
        default_round_id: default_round_id.0,
    })
}

/* ── Players' games, chat and streamers ── */

/// The most a spectator chat keeps: its last lines.
const CHAT_KEPT: usize = 200;
/// How many games a TV channel's list asks for.
const CHANNEL_GAMES: usize = 10;

/// A game as `current-game` answers it: kept only with its id and status.
#[derive(Deserialize)]
struct CurrentRaw {
    id: Text<12>,
    #[serde(default)]
    status: Loose<String>,
}

/// `currentGame(username)`: the player's game in progress, or else the last one they played.
pub async fn current_game(lichess: &Lichess, username: &str) -> CoreResult<PlayerGame> {
    let path = format!("/api/user/{}/current-game", path_segment(username));
    let raw: CurrentRaw = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .query(&[
            ("moves", "false"),
            ("tags", "false"),
            ("clocks", "false"),
            ("evals", "false"),
            ("opening", "false"),
        ])
        .accept("application/json")
        .read_json()
        .await?;
    let status = raw.status.0.unwrap_or_default();
    Ok(PlayerGame {
        game_id: raw.id.into(),
        ongoing: matches!(status.as_str(), "created" | "started"),
    })
}

#[derive(Deserialize)]
struct ChatRaw {
    #[serde(default)]
    lines: Loose<Vec<Loose<ChatLineRaw>>>,
}

#[derive(Deserialize)]
struct ChatLineRaw {
    user: String,
    text: String,
}

/// `gameChat(id)`: the spectators' chat of a game, its last lines.
pub async fn game_chat(lichess: &Lichess, id: &str) -> CoreResult<Vec<ChatLine>> {
    let path = format!("/api/game/{}/chat", path_segment(id));
    let raw: ChatRaw = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    let lines: Vec<ChatLineRaw> = raw
        .lines
        .0
        .unwrap_or_default()
        .into_iter()
        .filter_map(|line| line.0)
        .collect();
    let start = lines.len().saturating_sub(CHAT_KEPT);
    Ok(lines
        .into_iter()
        .skip(start)
        .map(|line| ChatLine {
            user: js::slice_utf16(&line.user, 40).to_string(),
            text: js::slice_utf16(&line.text, 400).to_string(),
            room: ChatRoom::Spectator,
        })
        .collect())
}

/// `tvChannelGames(channel)`: the channel's best games in progress, each where its moves have
/// reached.
pub async fn tv_channel_games(lichess: &Lichess, channel: &str) -> CoreResult<Vec<LiveGame>> {
    let path = format!("/api/tv/{}", path_segment(channel));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .query(&[
            ("nb", CHANNEL_GAMES.to_string()),
            ("moves", "true".to_string()),
            ("tags", "false".to_string()),
            ("clocks", "false".to_string()),
            ("opening", "false".to_string()),
        ])
        .lane(Lane::Export)
        .records("game", CHANNEL_GAMES, |raw: Value| {
            super::feed::live_game(&raw)
        })
        .await
}

#[derive(Default, Deserialize)]
struct StreamRaw {
    #[serde(default)]
    status: Loose<Text<400>>,
}

#[derive(Default, Deserialize)]
struct StreamerRaw {
    #[serde(default)]
    headline: Loose<Text<400>>,
}

/// A live streamer: a Lichess user with their stream.
#[derive(Deserialize)]
struct LiveStreamerRaw {
    name: Text<40>,
    #[serde(default)]
    title: Loose<Text<8>>,
    #[serde(default)]
    stream: Loose<StreamRaw>,
    #[serde(default)]
    streamer: Loose<StreamerRaw>,
}

/// `liveStreamers()`: who is streaming chess now, as Lichess lists them.
pub async fn live_streamers(lichess: &Lichess) -> CoreResult<Vec<LiveStreamer>> {
    let raw: Loose<Vec<Loose<LiveStreamerRaw>>> = lichess
        .client()
        .get("/api/streamer/live", &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    Ok(raw
        .0
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| entry.0)
        .take(100)
        .map(|entry| LiveStreamer {
            name: entry.name.into(),
            title: entry.title.0.map(String::from),
            status: entry
                .stream
                .0
                .and_then(|stream| stream.status.0)
                .map(String::from),
            headline: entry
                .streamer
                .0
                .and_then(|streamer| streamer.headline.0)
                .map(String::from),
        })
        .collect())
}

/* ── Simuls ── */

#[derive(Deserialize)]
struct SimulHostRaw {
    name: Text<40>,
    #[serde(default)]
    title: Loose<Text<8>>,
    #[serde(default)]
    rating: Loose<i64>,
    #[serde(default, rename = "gameId")]
    game_id: Loose<Text<12>>,
}

#[derive(Deserialize)]
struct SimulVariantRaw {
    name: Text<40>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SimulRaw {
    id: Text<12>,
    host: SimulHostRaw,
    full_name: Text<200>,
    #[serde(default)]
    variants: Loose<Vec<Loose<SimulVariantRaw>>>,
    #[serde(default)]
    nb_applicants: Loose<i64>,
    #[serde(default)]
    nb_pairings: Loose<i64>,
    #[serde(default)]
    estimated_start_at: Loose<Millis>,
}

#[derive(Default, Deserialize)]
struct SimulsRaw {
    #[serde(default)]
    started: Loose<Vec<Loose<SimulRaw>>>,
    #[serde(default)]
    created: Loose<Vec<Loose<SimulRaw>>>,
}

fn simuls_of(list: Loose<Vec<Loose<SimulRaw>>>, running: bool) -> impl Iterator<Item = Simul> {
    list.0
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| entry.0)
        .map(move |raw| Simul {
            id: raw.id.into(),
            name: raw.full_name.into(),
            host: raw.host.name.into(),
            host_title: raw.host.title.0.map(String::from),
            host_rating: raw.host.rating.0,
            host_game: raw.host.game_id.0.map(String::from).filter(|_| running),
            variants: raw
                .variants
                .0
                .unwrap_or_default()
                .into_iter()
                .filter_map(|variant| variant.0.map(|variant| variant.name.into()))
                .collect(),
            running,
            applicants: raw.nb_applicants.0.unwrap_or_default(),
            pairings: raw.nb_pairings.0.unwrap_or_default(),
            starts_at: raw.estimated_start_at.0.map(|at| at.0),
        })
}

/// `currentSimuls()`: the simuls running now, then those still taking players. Lichess lists
/// only those with a strong enough host, as its own simul page does.
pub async fn current_simuls(lichess: &Lichess) -> CoreResult<Vec<Simul>> {
    let raw: Loose<SimulsRaw> = lichess
        .client()
        .get("/api/simul", &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    let raw = raw.0.unwrap_or_default();
    Ok(simuls_of(raw.started, true)
        .chain(simuls_of(raw.created, false))
        .take(100)
        .collect())
}
