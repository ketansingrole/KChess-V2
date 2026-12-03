//! Accounts: Lichess and Chess.com players, what was synced and what Lichess was asked.

use super::*;

union!(#[doc = "Which app area a metered action belongs to."] UsageKind {
    Games = "games",
    Profile = "profile",
    Play = "play",
    Presence = "presence",
    Puzzles = "puzzles",
    Database = "database",
    Watch = "watch",
    Tournament = "tournament",
    Analysis = "analysis",
    Study = "study",
    Other = "other",
});

/// A Lichess account or added player, with what was synced.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub username: String,
    /// Signed in (a Lichess login is kept), rather than a player added to follow.
    pub connected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<i64>,
    /// The player's Lichess play time when their games were last synced, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_play_time: Option<i64>,
    /// An added player's games are announced as they start (`notifyFollowing`); off for one
    /// the player chose not to hear about.
    #[serde(default = "alerted", skip_serializing_if = "is_alerted")]
    pub game_alerts: bool,
}

fn alerted() -> bool {
    true
}

fn is_alerted(on: &bool) -> bool {
    *on
}

/// A connected account whose Lichess login lacks permissions KChess asks for now.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginCheck {
    pub username: String,
    /// The missing permissions (Lichess's scope names); every one when the login no longer
    /// works.
    pub missing: Vec<String>,
}

/// The Lichess server code running now: when it was built and its commit.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessServer {
    /// When it was built (ISO 8601).
    pub date: String,
    pub commit: String,
}

/// The core's settings, the accounts and how many games are synced.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppData {
    pub settings: CoreSettings,
    pub accounts: Vec<Account>,
    pub game_count: i64,
}

/// A Lichess account signed in through the browser, and the data with it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct ConnectedLichess {
    pub data: AppData,
    /// The account Lichess authorised.
    pub username: String,
}

/// A Chess.com player whose games are synced.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChesscomAccount {
    /// As Chess.com spells it.
    pub username: String,
    pub added_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<i64>,
}

union!(#[doc = "A Chess.com rating category: its three live speeds, daily, and daily Chess960."] ChesscomSpeed {
    Bullet = "bullet",
    Blitz = "blitz",
    Rapid = "rapid",
    Daily = "daily",
    Daily960 = "daily960",
});

impl ChesscomSpeed {
    /// The name Chess.com gives it.
    pub fn label(self) -> &'static str {
        match self {
            ChesscomSpeed::Bullet => "Bullet",
            ChesscomSpeed::Blitz => "Blitz",
            ChesscomSpeed::Rapid => "Rapid",
            ChesscomSpeed::Daily => "Daily",
            ChesscomSpeed::Daily960 => "Daily 960",
        }
    }
}

/// A Chess.com player as their public profile and stats show them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChesscomPlayer {
    /// As Chess.com spells it.
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Their own name, when they give it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// When they joined, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined_at: Option<i64>,
    /// When they were last online, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_at: Option<i64>,
    /// The speeds they have a rating in, in `ChesscomSpeed` order.
    pub ratings: Vec<ChesscomRating>,
}

/// A Chess.com player's rating and record in one speed.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChesscomRating {
    pub speed: ChesscomSpeed,
    /// Their rating now, after their last rated game in it.
    pub rating: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deviation: Option<i64>,
    /// When that game ended, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rated_at: Option<i64>,
    /// Their highest rating in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_at: Option<i64>,
    pub win: i64,
    pub draw: i64,
    pub loss: i64,
}

impl ChesscomRating {
    /// The games counted in its record.
    pub fn games(&self) -> i64 {
        self.win + self.draw + self.loss
    }
}

/// A player's profile and rating history as last saved, with no network.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CachedProfile {
    /// Null when never fetched.
    pub profile: Option<LichessUser>,
    /// Null when never fetched.
    pub rating_history: Option<Vec<RatingSeries>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_fetched_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UsageCell {
    pub requests: i64,
    /// Bytes received, after decompression.
    pub bytes_in: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountUsage {
    pub total: UsageCell,
    /// By the kind's wire name (`UsageKind`), in the order counted.
    pub by_kind: Keyed<UsageCell>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountStorage {
    pub games: i64,
    /// Approximate size of the stored games.
    pub bytes: i64,
    /// Profile and rating data cached for the account.
    pub cache_bytes: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    /// Username → downloads from Lichess; the empty key is traffic with no account (login, etc.).
    pub accounts: Keyed<AccountUsage>,
    /// Lower-cased username → what is kept on this computer.
    pub storage: Keyed<AccountStorage>,
    /// When counting started; absent when nothing has been counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<f64>,
    /// Size of the profile's own database (games, studies, accounts) on disk; the puzzles and
    /// game databases report theirs.
    pub db_bytes: u64,
}

/// The Lichess preferences of an account that have a KChess setting of the same meaning
/// (`GET /api/account/preferences`), as Lichess numbers them; each is absent when Lichess
/// did not send it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessPreferences {
    /// Premoves allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub premove: Option<bool>,
    /// Promote to a queen: 1 never, 2 when premoving, 3 always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_queen: Option<u8>,
    /// Piece animation: 0 none, 1 fast, 2 normal, 3 slow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<u8>,
    /// Board coordinates: 0 none, 1 inside the board, 2 outside it, 3 on every square.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coords: Option<u8>,
    /// Dots on the squares a piece can move to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<bool>,
    /// The last move and a check marked on the board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<bool>,
    /// Zen mode: 0 off, 1 on, 2 only in games.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zen: Option<u8>,
    /// Blindfold: 0 off, 1 on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blindfold: Option<u8>,
    /// The piece set's name, as Lichess names it (`cburnett`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece_set: Option<String>,
    /// The board's colours, as Lichess names them (`brown`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board_theme: Option<String>,
}
