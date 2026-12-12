use super::*;

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "InsightsQuery")]
pub struct InsightsQueryFields {
    pub account: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Speed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct InsightsQuery(pub(crate) InsightsQueryFields);

#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "InsightsFilters")]
pub struct InsightsFiltersFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Speed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct InsightsFilters(pub(crate) InsightsFiltersFields);

impl InsightsFiltersFields {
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
    pub current: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InsightsReport {
    pub account: String,
    pub total: i64,
    pub record: GameRecord,
    pub by_color: ByColor,
    pub by_speed: Vec<SpeedRecord>,
    pub by_opening: Vec<OpeningRecord>,
    pub by_weekday: Vec<GameRecord>,
    pub by_hour: Vec<GameRecord>,
    pub by_opponent: Vec<BandRecord>,
    pub by_length: Vec<BandRecord>,
    pub endings: Vec<EndingRecord>,
    pub streaks: Streaks,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<AccuracyReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_use: Option<TimeUseReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tactics: Option<TacticsReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endgames: Option<EndgameReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structures: Option<StructureReport>,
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
    pub as_white: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndgameReport {
    pub tables: bool,
    pub games: i64,
    pub won: Vec<EndgameRecord>,
    pub drawn: Vec<EndgameRecord>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EndgameRecord {
    pub material: String,
    pub record: GameRecord,
    pub let_go: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
pub struct StructureReport {
    pub games: i64,
    pub yours: Vec<StructureRecord>,
    pub theirs: Vec<StructureRecord>,
}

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
    pub status: Named<GameStatus>,
    pub record: GameRecord,
}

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

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
pub struct TacticsReport {
    pub games: i64,
    pub kinds: Vec<TacticRecord>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct TacticRecord {
    pub tactic: MissedTactic,
    pub moves: i64,
    pub record: GameRecord,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
pub struct MistakeRates {
    pub inaccuracy: f64,
    pub mistake: f64,
    pub blunder: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimeUseReport {
    pub games: i64,
    pub trouble: GameRecord,
    pub spare: GameRecord,
    pub phases: Vec<PhaseTime>,
    pub clock_at: Vec<ClockAt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blunders: Option<BlundersByTime>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct PhaseTime {
    pub phase: kchess_domain::time_use::Phase,
    pub moves: i64,
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub seconds: f64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number::option"
    )]
    #[schemars(with = "Option<f64>")]
    pub share: Option<f64>,
}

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
