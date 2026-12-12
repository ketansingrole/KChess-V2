//! Insights: the report over a player's synced games.

use super::*;

/// The insights filter: one account's finished games.
#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "InsightsQuery")]
pub struct InsightsQueryFields {
    pub account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Speed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated: Option<bool>,
    /// Only games from the last this-many days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u64>,
    /// Standard chess when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct InsightsQuery(pub(crate) InsightsQueryFields);

/// The insights filter of a game database's player (`gameDbInsights`): `InsightsQuery`'s, with
/// no account, since the database names its player.
#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "InsightsFilters")]
pub struct InsightsFiltersFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Speed>,
    /// Games whose rating the database cannot tell are left out when this is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated: Option<bool>,
    /// Only games from the last this-many days; a game without a date is left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u64>,
    /// Standard chess when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct InsightsFilters(pub(crate) InsightsFiltersFields);

impl InsightsFiltersFields {
    /// The same filters over `account`'s games.
    pub fn of(&self, account: &str) -> InsightsQueryFields {
        InsightsQueryFields {
            account: account.to_string(),
            speed: self.speed,
            rated: self.rated,
            days: self.days,
            variant: self.variant,
        }
    }
}

#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct Streaks {
    pub longest_win: i64,
    pub longest_loss: i64,
    /// Positive for wins in a row, negative for losses.
    pub current: i64,
}

/// One account's finished games as insights: results overall and broken down, streaks, and
/// accuracy and time use where reviews and clocks allow.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InsightsReport {
    pub account: String,
    pub total: i64,
    pub record: GameRecord,
    pub by_color: ByColor,
    /// Most games first.
    pub by_speed: Vec<SpeedRecord>,
    /// Opening families with two games or more, most games first.
    pub by_opening: Vec<OpeningRecord>,
    /// Sunday first, in local time.
    pub by_weekday: Vec<GameRecord>,
    /// Hours 0 to 23, in local time.
    pub by_hour: Vec<GameRecord>,
    /// By the opponent's rating against the player's.
    pub by_opponent: Vec<BandRecord>,
    /// By the game's length in moves.
    pub by_length: Vec<BandRecord>,
    /// By how the game ended, most games first.
    pub endings: Vec<EndingRecord>,
    pub streaks: Streaks,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<AccuracyReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_use: Option<TimeUseReport>,
    /// The tactics behind the player's mistakes and blunders in the reviewed games; none without
    /// a reviewed game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tactics: Option<TacticsReport>,
    /// How the endgames the tablebases decide went; none for a variant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endgames: Option<EndgameReport>,
    /// How games went with each pawn structure, the player's and the opponent's; none for a
    /// variant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structures: Option<StructureReport>,
    /// The variants other than standard the account has finished games in.
    pub variants: Vec<Variant>,
}

#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, schemars::JsonSchema,
)]
pub struct ByColor {
    pub white: GameRecord,
    pub black: GameRecord,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct SpeedRecord {
    pub speed: Named<Speed>,
    pub record: GameRecord,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpeningRecord {
    pub name: String,
    pub record: GameRecord,
    /// Of those games, the ones played as White.
    pub as_white: i64,
}

/// The endgames of the games, by the first position at the player's move that the endgame
/// tablebases decide: won ones, and drawn ones.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndgameReport {
    /// Whether the tablebases are on this computer; without them nothing is decided.
    pub tables: bool,
    /// The games read, the newest first.
    pub games: i64,
    /// Won positions by their pieces, most games first.
    pub won: Vec<EndgameRecord>,
    /// Drawn positions by their pieces, most games first.
    pub drawn: Vec<EndgameRecord>,
}

/// One kind of endgame, "KR vs K" (the player's pieces first), and how its games ended.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndgameRecord {
    pub material: String,
    pub record: GameRecord,
    /// The positions (FEN) where a move of the player's then let the win or the draw go, as
    /// Your endgames lists them.
    pub let_go: Vec<String>,
}

/// The pawn structures the games reached and kept, as a Database search finds them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
pub struct StructureReport {
    /// The games read, the newest first.
    pub games: i64,
    /// Each structure the player had, most games first.
    pub yours: Vec<StructureRecord>,
    /// Each structure the player played against, most games first.
    pub theirs: Vec<StructureRecord>,
}

/// One pawn structure and how its games ended for the player.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct StructureRecord {
    pub structure: GameDbStructure,
    pub record: GameRecord,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct BandRecord {
    pub label: crate::said::Said,
    pub record: GameRecord,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct EndingRecord {
    /// The game's Lichess status (`mate`, `resign`, ...).
    pub status: Named<GameStatus>,
    pub record: GameRecord,
}

/// The reviewed games' accuracy and mistakes.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccuracyReport {
    pub games: i64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number::option"
    )]
    #[schemars(with = "Option<f64>")]
    pub average: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number::option"
    )]
    #[schemars(with = "Option<f64>")]
    pub acpl: Option<f64>,
    pub per_game: MistakeRates,
}

/// The tactics behind the player's mistakes and blunders, from the reviewed games.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
pub struct TacticsReport {
    /// The reviewed games read, the newest first.
    pub games: i64,
    /// Each kind found, most often first.
    pub kinds: Vec<TacticRecord>,
}

/// One kind of tactic: how often it was behind a mistake, and how its games ended.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct TacticRecord {
    pub tactic: MissedTactic,
    pub moves: i64,
    pub record: GameRecord,
}

/// Inaccuracies, mistakes and blunders per reviewed game.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
pub struct MistakeRates {
    pub inaccuracy: f64,
    pub mistake: f64,
    pub blunder: f64,
}

/// How the clock was used in the clocked games.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimeUseReport {
    pub games: i64,
    /// Results when the player's clock fell under a tenth of its start.
    pub trouble: GameRecord,
    /// Results of the rest.
    pub spare: GameRecord,
    /// The phases the player moved in, in game order.
    pub phases: Vec<PhaseTime>,
    pub clock_at: Vec<ClockAt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blunders: Option<BlundersByTime>,
}

/// The player's average time per move in one phase of the game.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct PhaseTime {
    pub phase: kchess_domain::time_use::Phase,
    pub moves: i64,
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub seconds: f64,
    /// Percent of all the time the player spent.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number::option"
    )]
    #[schemars(with = "Option<f64>")]
    pub share: Option<f64>,
}

/// The clocks at a move, as percentages of the start, averaged over the games that reached it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct ClockAt {
    #[serde(rename = "move")]
    pub at_move: i64,
    pub games: i64,
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub player: f64,
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub opponent: f64,
}

/// Blunders when short of time against with time to spare, in the reviewed clocked games.
#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, schemars::JsonSchema,
)]
pub struct BlundersByTime {
    pub games: i64,
    pub short: Blunders,
    pub spare: Blunders,
}

#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, schemars::JsonSchema,
)]
pub struct Blunders {
    pub moves: i64,
    pub blunders: i64,
}
