use super::*;

union!(
    #[serde(expecting = "enum GameResult")]
    GameResultFilter {
        Win = "win",
        Loss = "loss",
        Draw = "draw",
    }
);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessGame {
    pub id: String,
    pub account: String,
    pub created_at: i64,
    pub last_move_at: i64,
    pub rated: bool,
    pub speed: Named<Speed>,
    pub perf: Named<Perf>,
    pub status: Named<GameStatus>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "kchess_domain::color::option_by_name"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub winner: Option<Color>,
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub color: Color,
    pub opponent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opponent_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating_diff: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<String>,
    pub moves: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pgn: Option<String>,
}

impl LichessGame {
    pub fn rated_game(&self) -> Option<kchess_domain::records::ratings::RatedGame<'_>> {
        (self.rated).then_some(())?;
        Some(kchess_domain::records::ratings::RatedGame {
            created_at: self.created_at,
            perf: self.perf.as_str(),
            rating: self.player_rating? + self.rating_diff?,
        })
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(expecting = "an object")]
#[schemars(rename = "GamePageQuery")]
pub struct GamePageQueryFields {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<GameResultFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    pub offset: u64,
    pub limit: u64,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct GamePageQuery(pub(crate) GamePageQueryFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GamePage {
    pub games: Vec<LichessGame>,
    pub total: i64,
}

#[derive(
    Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub struct GameRecord {
    pub total: i64,
    pub win: i64,
    pub loss: i64,
    pub draw: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameLibraryOverview {
    pub by_account: BTreeMap<String, GameRecord>,
    pub versus: BTreeMap<String, GameRecord>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadedGame {
    pub white: String,
    pub black: String,
    pub result: GameResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    pub pgn: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportedGame {
    pub id: String,
    pub url: String,
}
