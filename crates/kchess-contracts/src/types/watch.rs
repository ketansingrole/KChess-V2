//! Watching games: Lichess TV, a game followed move by move and broadcasts.

use super::*;

union!(#[doc = "Connection state while watching a game."] WatchPhase { Connecting = "connecting", Connected = "connected", Ended = "ended", Error = "error" });

union!(#[doc = "Whether watching Lichess TV or a specific game."] WatchSource { Tv = "tv", Game = "game" });

union!(#[doc = "Time section of a broadcast list."] BroadcastSection { Active = "active", Upcoming = "upcoming", Past = "past" });

union!(PictureFormat { Png = "png", Jpeg = "jpeg", Gif = "gif", Webp = "webp" });

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessPicture {
    pub format: PictureFormat,
    pub base64: String,
}

/// Connection health of the TV/game feed, scoped to its watch session.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WatchState {
    pub session: u64,
    pub phase: WatchPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<crate::said::Said>,
    /// The kind of failure of an `error` phase, so the viewer is offered a retry only when one
    /// can help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<crate::ErrorKind>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WatchClock {
    pub initial: f64,
    pub increment: f64,
}

/// A game a TV channel showed before the current one, with its result once Lichess has it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TvPastGame {
    pub game_id: String,
    pub white: WatchPlayer,
    pub black: WatchPlayer,
    /// The last position the feed sent.
    pub fen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub orientation: Color,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Named<GameStatus>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kchess_domain::color::option_by_name"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub winner: Option<Color>,
}

/// One position of a game being watched (TV or a game by id).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WatchFrame {
    /// Which `watch` call it belongs to; frames of an earlier one are stale.
    pub session: u64,
    pub source: WatchSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    pub game_id: String,
    pub white: WatchPlayer,
    pub black: WatchPlayer,
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub orientation: Color,
    /// Board placement plus side to move (pockets of Crazyhouse are dropped).
    pub fen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
    /// Clocks in seconds when the frame was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white_clock: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black_clock: Option<f64>,
    /// Lichess's variant key (`fromPosition` for standard chess from another start).
    pub variant: Named<Variant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Named<Speed>>,
    /// Rated on Lichess; unknown until the game's details arrive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated: Option<bool>,
    /// Time control in seconds; absent for correspondence or until the details arrive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<WatchClock>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Named<GameStatus>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kchess_domain::color::option_by_name"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub winner: Option<Color>,
    pub finished: bool,
    /// FEN before the first move, once the move list is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_fen: Option<String>,
    /// UCI moves from `startFen`; absent until Lichess's delayed export of a TV game arrives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves: Option<Vec<String>>,
    /// Plies played after `moves` that Lichess has not named yet: the list stops this far short
    /// of the board until a later move names them. Absent when the list reaches the board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves_behind: Option<u32>,
    /// Why a TV game's moves are missing when they will not simply arrive with the next moves:
    /// Lichess refused its export, or KChess does not play its variant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves_error: Option<crate::said::Said>,
    /// Games this channel showed earlier in this session, newest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Vec<TvPastGame>>,
}

/// One board of a broadcast round, as the live PGN feed last described it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastGame {
    /// The study chapter id.
    pub id: String,
    pub name: String,
    pub white: WatchPlayer,
    pub black: WatchPlayer,
    pub result: GameResult,
    pub start_fen: String,
    /// UCI moves of the main line.
    pub moves: Vec<String>,
    pub fen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
    /// Clocks in seconds, from the last comments of each side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white_clock: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black_clock: Option<f64>,
    pub ongoing: bool,
    /// The game as PGN, for the analysis board.
    pub pgn: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastUpdate {
    pub session: u64,
    pub round_id: String,
    /// Games that changed (all of them at first).
    pub games: Vec<BroadcastGame>,
    /// The feed ended (the round is over or the connection dropped).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<crate::said::Said>,
}

/// A game to watch: a TV channel (`{ channel }`) or any game by its id (`{ gameId }`).
#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[schemars(rename = "WatchTarget")]
pub enum WatchTargetFields {
    #[serde(rename = "channel")]
    Channel(String),
    #[serde(rename = "gameId")]
    Game(String),
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct WatchTarget(pub(crate) WatchTargetFields);

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WatchPlayer {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<f64>,
}

/// A Lichess TV channel and who is on it now.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct TvChannel {
    pub key: String,
    pub label: crate::said::Said,
    /// Sent as `game_id`, unlike every other key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<WatchPlayer>,
}

/// A broadcast in a listing, with its current round.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<String>,
    pub tour_id: String,
    pub tour_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_name: Option<String>,
    pub ongoing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
    pub section: BroadcastSection,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastRoundRef {
    pub id: String,
    pub name: String,
    pub ongoing: bool,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
}

/// A broadcast tournament with its rounds.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastTourDetail {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub rounds: Vec<BroadcastRoundRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_round_id: Option<String>,
    /// What it says of itself beside its name.
    #[serde(default, skip_serializing_if = "BroadcastInfo::is_empty")]
    pub info: BroadcastInfo,
    /// It shows team standings.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub team_table: bool,
    /// The broadcasts it is grouped with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<BroadcastGroup>,
}

/// The tournament a broadcast round is in, as a round's link names only the round.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastRoundPlace {
    pub tour_id: String,
    pub round_id: String,
}
/// A broadcast the player is alerted to: every round of a tournament (`round_id` none) or one
/// round, told when one starts (`broadcast:round-started`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastAlert {
    pub tour_id: String,
    pub tour_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_name: Option<String>,
    /// The rounds already told, or under way when the alert was set: never told (again).
    #[serde(default)]
    pub told: Vec<String>,
}

impl BroadcastAlert {
    /// Ids Lichess could have given, a name, and a bounded list of rounds told.
    pub fn readable(&self) -> bool {
        let id = |id: &str| !id.is_empty() && id.len() <= 12;
        id(&self.tour_id)
            && self.round_id.as_deref().is_none_or(id)
            && self.tour_name.len() <= 200
            && self
                .round_name
                .as_ref()
                .is_none_or(|name| name.len() <= 120)
            && self.told.len() <= 100
            && self.told.iter().all(|told| id(told))
    }

    /// Whether this alert covers `round` of its tournament.
    pub fn covers(&self, tour: &str, round: &str) -> bool {
        self.tour_id == tour && self.round_id.as_deref().is_none_or(|id| id == round)
    }
}

/// `following:game-started`: a player on the Following list started a game, told once.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FollowedGameStarted {
    /// As the Following list spells it.
    pub username: String,
    pub game_id: String,
}

/// `broadcast:round-started`: a round the player was alerted to went live.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BroadcastRoundStarted {
    pub tour_id: String,
    pub tour_name: String,
    pub round_id: String,
    pub round_name: String,
}

/// The TV channel Lichess features on its own TV page (`/api/tv/feed`), watched as a channel
/// of this key.
pub const FEATURED_CHANNEL: &str = "featured";

/// A player's game in progress, or else the last one they played (`currentGame`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayerGame {
    pub game_id: String,
    /// Still being played; false for the last game they finished.
    pub ongoing: bool,
}

/// A game in a list of live games: a TV channel's best, the followed players' or a board of the
/// boards being watched together.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LiveGame {
    pub id: String,
    pub white: WatchPlayer,
    pub black: WatchPlayer,
    /// Lichess's variant key (`standard`, `chess960`, …).
    pub variant: Named<Variant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Named<Speed>>,
    pub finished: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Named<GameStatus>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kchess_domain::color::option_by_name"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub winner: Option<Color>,
    /// The position as far as Lichess has told, once known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_move: Option<String>,
}

/// `watch:games`: the games a games stream (`watchPlayersGames`, `watchGames`) knows now, all of
/// them each time.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GamesUpdate {
    pub session: u64,
    pub games: Vec<LiveGame>,
    /// The stream ended: Lichess closed it or it failed (`error`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<crate::said::Said>,
}

/// Someone streaming chess now (`liveStreamers`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LiveStreamer {
    /// Their Lichess username.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The stream's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headline: Option<String>,
}

/// A simultaneous exhibition on Lichess (`currentSimuls`): one host playing many at once.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Simul {
    pub id: String,
    /// Its name as Lichess shows it ("FM daddystrength simul").
    pub name: String,
    /// The host's Lichess username.
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_rating: Option<i64>,
    /// The host's game in progress, while the simul runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_game: Option<String>,
    /// Its variants' names.
    pub variants: Vec<String>,
    /// Started; otherwise still taking players.
    pub running: bool,
    /// Players waiting to be accepted, before it starts.
    pub applicants: i64,
    /// Games, once it has started.
    pub pairings: i64,
    /// When the host means to start it, in milliseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<i64>,
}
