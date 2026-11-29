//! Broadcast listings and the TV and broadcast requests.

use serde::Deserialize;
use serde_json::Value;

use super::{
    BroadcastRoundPlace, BroadcastRoundRef, BroadcastSummary, BroadcastTourDetail, TV_CHANNELS,
    TvChannel, WatchPlayer,
};
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::decode::{Loose, Millis, Text, read};
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{BroadcastSection, UsageKind};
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
