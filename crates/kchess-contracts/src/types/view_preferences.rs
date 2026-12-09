//! View preferences: how each page was last left (tabs, filters, sort orders, toggles), kept by
//! the core under one `kchess:` name each, so every frontend on the profile opens a page as it
//! was left.
//!
//! `view_preferences!` declares each preference once: its field, its change's variant, its type
//! and its stored name. That makes [`ViewPreferences`], every preference read (an unset one is
//! `None`), and [`ViewPreference`], one preference set or forgotten. A stored value is decoded on
//! its own: one this release cannot read (damaged, or written by another release) reads as unset,
//! and the others still load.

use super::*;

macro_rules! view_preferences {
    ($(
        $(#[doc = $doc:literal])*
        $field:ident $variant:ident: $ty:ty = $key:literal;
    )*) => {
        /// Every view preference, `None` where none is kept (the page's default applies).
        #[derive(Serialize, Debug, Clone, Default, PartialEq, schemars::JsonSchema)]
        pub struct ViewPreferences {
            $(
                $(#[doc = $doc])*
                #[serde(rename = $key, skip_serializing_if = "Option::is_none")]
                pub $field: Option<$ty>,
            )*
            /// Whether the profile keeps any preference at all, including ones this release does
            /// not know or cannot read: a profile in use before.
            #[serde(rename = "anyKept", skip_serializing_if = "std::ops::Not::not")]
            pub any_kept: bool,
        }

        /// One view preference set (`Some`) or forgotten (`None`), as `{ key, value }`.
        #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
        #[serde(tag = "key", content = "value")]
        pub enum ViewPreference {
            $(
                $(#[doc = $doc])*
                #[serde(rename = $key)]
                $variant(Option<$ty>),
            )*
        }

        /// Every preference's stored name.
        pub const VIEW_PREFERENCE_KEYS: &[&str] = &[$($key),*];

        impl ViewPreferences {
            /// The preferences in `stored`, by stored name: a value that does not read as its
            /// preference's type is left unset, and a name this release does not know is skipped.
            pub fn from_stored(stored: &serde_json::Map<String, Value>) -> ViewPreferences {
                ViewPreferences {
                    $($field: stored
                        .get($key)
                        .filter(|value| !value.is_null())
                        .and_then(|value| <$ty>::deserialize(value).ok()),)*
                    any_kept: !stored.is_empty(),
                }
            }

            /// Each preference as a change that sets it as it is here (`None` where unset).
            pub fn each(&self) -> Vec<ViewPreference> {
                vec![$(ViewPreference::$variant(self.$field.clone())),*]
            }
        }

        impl ViewPreference {
            /// Its stored name.
            pub fn key(&self) -> &'static str {
                match self {
                    $(ViewPreference::$variant(_) => $key,)*
                }
            }

            /// Whether it forgets the preference.
            pub fn is_forget(&self) -> bool {
                match self {
                    $(ViewPreference::$variant(value) => value.is_none(),)*
                }
            }

            /// The same preference as `preferences` hold it.
            pub fn current(&self, preferences: &ViewPreferences) -> ViewPreference {
                match self {
                    $(ViewPreference::$variant(_) => {
                        ViewPreference::$variant(preferences.$field.clone())
                    })*
                }
            }

            /// Set (or forget) it in `preferences`.
            pub fn apply(self, preferences: &mut ViewPreferences) {
                match self {
                    $(ViewPreference::$variant(value) => preferences.$field = value,)*
                }
            }

            /// Its stored name and its value, `None` when it forgets the preference.
            pub fn stored(&self) -> (&'static str, Option<Value>) {
                match self {
                    $(ViewPreference::$variant(value) => (
                        $key,
                        value.as_ref().and_then(|value| serde_json::to_value(value).ok()),
                    ),)*
                }
            }
        }
    };
}

view_preferences! {
    // The shell.
    sidebar_open SidebarOpen: bool = "kchess:sidebar-open";
    /// Whether KChess told the player it keeps running in the background once.
    background_told BackgroundTold: bool = "kchess:background-told";
    /// Quick Pick's latest commands, by id, newest first.
    palette_recent PaletteRecent: Vec<String> = "kchess:palette-recent";
    /// The interface size chosen, a percent; Auto when unset (an earlier release kept `"auto"`).
    interface_zoom InterfaceZoom: u16 = "kchess:interface-zoom";
    /// The release whose notes were last shown.
    whats_new_seen WhatsNewSeen: String = "kchess:whats-new-seen";
    window_state WindowState: WindowState = "kchess:window-state";
    /// The page last open, by name (`Analysis`): the next start opens on it.
    last_page LastPage: String = "kchess:last-page";
    online_account OnlineAccount: String = "kchess:online-account";

    // The opening explorer.
    explorer Explorer: ExplorerPreferences = "kchess:explorer";

    // Books.
    /// The book open, empty for the list.
    book_path BookPath: String = "kchess:book-path";
    book_page BookPage: usize = "kchess:book-page";
    books Books: Vec<OpenedBook> = "kchess:books";
    /// The panes' shares, side by side and stacked.
    book_split BookSplit: Vec<f32> = "kchess:book-split";
    book_stack BookStack: Vec<f32> = "kchess:book-stack";
    book_engine BookEngine: bool = "kchess:book-engine";

    // Players and online play.
    leaderboard_perf LeaderboardPerf: String = "kchess:leaderboard-perf";
    leaderboard_title LeaderboardTitle: String = "kchess:leaderboard-title";
    players_recent PlayersRecent: Vec<String> = "kchess:players-recent";
    /// Players searches FIDE's rating lists rather than Lichess's players.
    players_fide PlayersFide: bool = "kchess:players-fide";
    chesscom_players_recent ChesscomPlayersRecent: Vec<String> = "kchess:chesscom-players-recent";
    chat_open ChatOpen: bool = "kchess:chat-open";
    chat_spectators ChatSpectators: bool = "kchess:chat-spectators";

    // Openings.
    openings_group OpeningsGroup: String = "kchess:openings-group";
    recent_openings RecentOpenings: Vec<OpeningChoice> = "kchess:recent-openings";

    // Analysis.
    analysis_engine AnalysisEngine: bool = "kchess:analysis-engine";
    analysis_lines AnalysisLines: usize = "kchess:analysis-lines";
    analysis_infinite AnalysisInfinite: bool = "kchess:analysis-infinite";
    analysis_arrows AnalysisArrows: bool = "kchess:analysis-arrows";
    analysis_tool AnalysisTool: String = "kchess:analysis-tool";
    /// The engine registered on Lichess the board analyses with; this computer's when unset.
    analysis_lichess_engine AnalysisLichessEngine: LichessEngineChoice =
        "kchess:analysis-lichess-engine";
    /// The board's side in points; fitted to the page when unset.
    board_size BoardSize: f32 = "kchess:board-size";

    // Database.
    database Database: DatabasePreferences = "kchess:database";

    // Puzzles.
    puzzle_tab PuzzleTab: String = "kchess:puzzle-tab";
    puzzle_mode PuzzleMode: PuzzleTrainMode = "kchess:puzzle-mode";
    puzzle_angle PuzzleAngle: String = "kchess:puzzle-angle";
    puzzle_difficulty PuzzleDifficulty: PuzzleDifficulty = "kchess:puzzle-difficulty";
    puzzle_color PuzzleColor: PuzzleColor = "kchess:puzzle-color";
    puzzle_account PuzzleAccount: String = "kchess:puzzle-account";
    /// The opening an opening page asked for puzzles of.
    puzzle_opening PuzzleOpening: PuzzleOpening = "kchess:puzzle-opening";
    puzzle_history_filter PuzzleHistoryFilter: String = "kchess:puzzle-history-filter";
    /// Your games' tab (`Computer`, `Lichess`…) and its filter (`Win`…), by name.
    history_source HistorySource: String = "kchess:history-source";
    history_filter HistoryFilter: String = "kchess:history-filter";
    /// Settings' category last shown, by its label (`Sound`).
    settings_section SettingsSection: String = "kchess:settings-section";
    puzzle_history_unsolved PuzzleHistoryUnsolved: bool = "kchess:puzzle-history-unsolved";
    puzzle_dashboard_days PuzzleDashboardDays: u32 = "kchess:puzzle-dashboard-days";

    // Watch and broadcasts.
    watch_tab WatchTab: String = "kchess:watch-tab";
    watch_channel WatchChannel: String = "kchess:watch-channel";
    broadcast_engine BroadcastEngine: bool = "kchess:broadcast-engine";
    broadcast_engine_lines BroadcastEngineLines: u32 = "kchess:broadcast-engine-lines";
    broadcast_engine_infinite BroadcastEngineInfinite: bool = "kchess:broadcast-engine-infinite";
    broadcast_engine_arrows BroadcastEngineArrows: bool = "kchess:broadcast-engine-arrows";
    broadcast_engine_bar BroadcastEngineBar: bool = "kchess:broadcast-engine-bar";
    broadcast_grid_evaluations BroadcastGridEvaluations: bool =
        "kchess:broadcast-grid-evaluations";

    // Over the board.
    clock_layout ClockLayout: ClockLayout = "kchess:clock-layout";
    local_mode LocalMode: LocalMode = "kchess:local-mode";
    local_autoflip LocalAutoflip: bool = "kchess:local-autoflip";
    clock_rotation ClockRotation: ClockRotation = "kchess:clock-rotation";

    // Studies.
    studies_tab StudiesTab: String = "kchess:studies-tab";
    studies_sort StudiesSort: String = "kchess:studies-sort";

    // Practice.
    practice_tab PracticeTab: String = "kchess:practice-tab";
    guess_side GuessSide: String = "kchess:guess-side";
    endgame_view EndgameView: String = "kchess:endgame-view";
    /// The course open on Practice → Lessons; its courses when unset.
    lesson_view LessonView: String = "kchess:lesson-view";
    /// The drills' lengths, in seconds.
    knight_length KnightLength: u32 = "kchess:knight-length";
    visualise_length VisualiseLength: u32 = "kchess:visualise-length";
    coordinates_length CoordinatesLength: u32 = "kchess:coordinates-length";
    coordinates_show CoordinatesShow: bool = "kchess:coordinates-show";
    coordinates_on_squares CoordinatesOnSquares: bool = "kchess:coordinates-on-squares";
    coordinates_pieces CoordinatesPieces: bool = "kchess:coordinates-pieces";
    coordinates_limited CoordinatesLimited: bool = "kchess:coordinates-limited";
    coordinates_files CoordinatesFiles: Vec<String> = "kchess:coordinates-files";
    coordinates_ranks CoordinatesRanks: Vec<String> = "kchess:coordinates-ranks";
    /// The study drilled as a repertoire, `opening` for `repertoire_opening`.
    repertoire_study RepertoireStudy: String = "kchess:repertoire-study";
    repertoire_opening RepertoireOpening: OpeningChoice = "kchess:repertoire-opening";
    repertoire_color RepertoireColor: String = "kchess:repertoire-color";
    repertoire_chapter RepertoireChapter: String = "kchess:repertoire-chapter";
}

impl<'de> Deserialize<'de> for ViewPreferences {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let sent = serde_json::Map::<String, Value>::deserialize(deserializer)?;
        Ok(ViewPreferences {
            any_kept: sent.get("anyKept").and_then(Value::as_bool) == Some(true),
            ..ViewPreferences::from_stored(&sent)
        })
    }
}

/// How the window was left: its normal bounds and its mode.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub full_screen: bool,
}

/// An opening chosen to drill or opened lately: its name and moves, kept by the Openings page and
/// Practice's repertoire.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct OpeningChoice {
    pub name: String,
    pub moves: Vec<String>,
}

/// An opening chosen for puzzles: its theme key and name.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PuzzleOpening {
    pub key: String,
    pub name: String,
}

/// A book opened before, and where it was left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpenedBook {
    pub path: String,
    /// The page read, and how many it has.
    pub page: usize,
    #[serde(default)]
    pub pages: usize,
    /// When it was last opened, in milliseconds since 1970.
    #[serde(default)]
    pub opened: f64,
    /// The diagram last set up on the board: its page and its place there. Left out when there
    /// is none: the core keeps no null in a preference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagram: Option<(usize, usize)>,
}

/// The Database page's choices; each is left out until chosen.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct DatabasePreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<usize>,
    /// The search's filters as last set, by field (`player`, `side`, `speed`…): what is typed,
    /// or the choice's value.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub filters: std::collections::BTreeMap<String, String>,
}

union!(#[doc = "Whether the over-the-board page shows the board or the clock alone."] LocalMode { Board = "board", Clock = "clock" });
union!(#[doc = "How the clock alone is laid out."] ClockLayout { Horizontal = "horizontal", Vertical = "vertical" });

/// How far each clock face is turned, in degrees, so a player across the table reads it the
/// right way up.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
#[serde(default)]
pub struct ClockRotation {
    pub top: f64,
    pub bottom: f64,
}

/// The opening explorer's settings. A value no release writes reads as the default, so an old or
/// damaged preference still loads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct ExplorerPreferences {
    #[serde(deserialize_with = "lenient_kind")]
    pub kind: PositionLookupKind,
    #[serde(deserialize_with = "known_speeds")]
    pub speeds: Vec<Speed>,
    pub ratings: Vec<f64>,
    pub player: String,
    #[serde(
        serialize_with = "kchess_domain::color::by_name::serialize",
        deserialize_with = "lenient_color"
    )]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub color: Color,
    pub since: String,
    pub follow: bool,
    /// The game database looked up (its id), and whose games in it: a name, the side they had
    /// (either when None), and the rating both players had at least (any when 0).
    pub database: String,
    pub db_player: String,
    // Either side is left out: a view preference holds no nulls.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "kchess_domain::color::option_by_name::serialize",
        deserialize_with = "lenient_side"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub db_color: Option<Color>,
    pub min_elo: u32,
}

impl Default for ExplorerPreferences {
    fn default() -> ExplorerPreferences {
        ExplorerPreferences {
            kind: PositionLookupKind::Opening,
            speeds: vec![Speed::Blitz, Speed::Rapid, Speed::Classical],
            ratings: Vec::new(),
            player: String::new(),
            color: Color::White,
            since: String::new(),
            follow: false,
            database: String::new(),
            db_player: String::new(),
            db_color: None,
            min_elo: 0,
        }
    }
}

/// The stored database, or Lichess's games for a name this release does not know.
fn lenient_kind<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<PositionLookupKind, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(PositionLookupKind::deserialize(value).unwrap_or(PositionLookupKind::Opening))
}

/// The stored speeds this release knows.
fn known_speeds<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Speed>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|speed| Speed::deserialize(speed).ok())
        .collect())
}

fn lenient_color<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .and_then(kchess_domain::color::from_name)
        .unwrap_or(Color::White))
}

/// The stored side, or either side for a value this release does not know.
fn lenient_side<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Color>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value.as_str().and_then(kchess_domain::color::from_name))
}

impl ExplorerPreferences {
    /// The filters the chosen database takes; an unset one is left out.
    pub fn options(&self) -> LookupOptions {
        let since = (!self.since.is_empty()).then(|| self.since.clone());
        let kind = self.kind;
        let options = match kind {
            PositionLookupKind::Opening => LookupOptions {
                speeds: Some(self.speeds.clone()),
                ratings: Some(self.ratings.iter().map(|rating| *rating as u32).collect()),
                ..LookupOptions::default()
            },
            PositionLookupKind::Player => LookupOptions {
                player: Some(self.player.trim().to_string()),
                color: Some(self.color),
                speeds: Some(self.speeds.clone()),
                ..LookupOptions::default()
            },
            PositionLookupKind::Database => {
                let player = self.db_player.trim();
                LookupOptions {
                    database: (!self.database.is_empty()).then(|| self.database.clone()),
                    player: (!player.is_empty()).then(|| player.to_string()),
                    color: self.db_color.filter(|_| !player.is_empty()),
                    min_elo: (self.min_elo > 0).then_some(self.min_elo),
                    ..LookupOptions::default()
                }
            }
            _ => LookupOptions::default(),
        };
        let since = match kind {
            PositionLookupKind::Masters | PositionLookupKind::Database => {
                since.map(|since| since.chars().take(4).collect::<String>())
            }
            PositionLookupKind::Tablebase => None,
            _ => since,
        };
        LookupOptions { since, ..options }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Preferences as a profile keeps them today: every name the app writes, with the values it
    /// writes, beside one this release does not know and ones it cannot read.
    const STORED: &str = r#"{
        "kchess:sidebar-open": false,
        "kchess:palette-recent": ["page:analysis", "page:puzzles"],
        "kchess:interface-zoom": 125,
        "kchess:whats-new-seen": "2026.11.3",
        "kchess:window-state": {"x": 10, "y": 20, "width": 1320, "height": 880, "maximized": true, "fullScreen": false},
        "kchess:explorer": {"kind": "masters", "speeds": ["blitz", "hyperbullet"], "ratings": [2000, 2200], "player": "", "color": "black", "since": "2020-01", "follow": true, "database": "", "dbPlayer": "", "minElo": 0},
        "kchess:books": [{"path": "/books/a.pdf", "page": 3, "pages": 120, "opened": 1764000000000.0, "diagram": [3, 1]}],
        "kchess:book-split": [0.4, 0.6],
        "kchess:recent-openings": [{"name": "Italian Game", "moves": ["e2e4", "e7e5", "g1f3"]}],
        "kchess:analysis-lines": 3,
        "kchess:analysis-tool": "review",
        "kchess:board-size": 612.5,
        "kchess:database": {"database": "db-1", "pageSize": 50},
        "kchess:puzzle-opening": {"key": "Italian_Game", "name": "Italian Game"},
        "kchess:puzzle-dashboard-days": 90,
        "kchess:clock-layout": "vertical",
        "kchess:local-mode": "clock",
        "kchess:clock-rotation": {"top": 180, "bottom": 0},
        "kchess:repertoire-opening": {"name": "London System", "moves": ["d2d4"]},
        "kchess:coordinates-files": ["a", "h"],
        "kchess:from-a-later-release": {"anything": 1},
        "kchess:knight-length": "a minute",
        "kchess:watch-tab": 7
    }"#;

    /// Preferences saved by earlier releases still load, each by its own type; one this release
    /// cannot read is left unset without losing the others.
    #[test]
    fn preferences_kept_today_load_by_their_types() {
        let read: ViewPreferences = serde_json::from_str(STORED).expect("the preferences");
        assert_eq!(read.sidebar_open, Some(false));
        assert_eq!(read.palette_recent.as_deref().map(<[String]>::len), Some(2));
        assert_eq!(read.interface_zoom, Some(125));
        assert_eq!(read.whats_new_seen.as_deref(), Some("2026.11.3"));
        let window = read.window_state.expect("the window");
        assert_eq!((window.width, window.maximized), (1320., true));
        let explorer = read.explorer.clone().expect("the explorer");
        assert_eq!(explorer.kind, PositionLookupKind::Masters);
        // A speed this release does not know is dropped; the rest stay.
        assert_eq!(explorer.speeds, vec![Speed::Blitz]);
        assert_eq!(explorer.color, Color::Black);
        assert_eq!(
            read.books.clone().expect("the books")[0].diagram,
            Some((3, 1))
        );
        assert_eq!(read.book_split, Some(vec![0.4, 0.6]));
        assert_eq!(
            read.recent_openings.clone().expect("the openings")[0]
                .moves
                .len(),
            3
        );
        assert_eq!(read.analysis_lines, Some(3));
        assert_eq!(read.board_size, Some(612.5));
        assert_eq!(
            read.database.clone().expect("the database").page_size,
            Some(50)
        );
        assert_eq!(
            read.puzzle_opening.clone().expect("the opening").key,
            "Italian_Game"
        );
        assert_eq!(read.puzzle_dashboard_days, Some(90));
        assert_eq!(read.clock_layout, Some(ClockLayout::Vertical));
        assert_eq!(read.local_mode, Some(LocalMode::Clock));
        assert_eq!(read.clock_rotation.map(|turned| turned.top), Some(180.));
        assert_eq!(
            read.repertoire_opening.clone().expect("the opening").name,
            "London System"
        );
        assert_eq!(read.coordinates_files, Some(vec!["a".into(), "h".into()]));
        // Unreadable values read as unset.
        assert_eq!(read.knight_length, None);
        assert_eq!(read.watch_tab, None);
        // Read again, nothing changes: what is kept is what was read.
        let again: ViewPreferences =
            serde_json::from_value(serde_json::to_value(&read).unwrap()).unwrap();
        assert_eq!(again, read);
    }

    /// A profile keeping only preferences this release cannot read still counts as kept, as it
    /// is sent and read back; an empty one does not.
    #[test]
    fn any_kept_preference_counts_even_unread() {
        let stored = json!({ "kchess:from-a-later-release": 1, "kchess:knight-length": "long" });
        let read = ViewPreferences::from_stored(stored.as_object().unwrap());
        assert!(read.any_kept);
        assert_eq!(
            read,
            ViewPreferences {
                any_kept: true,
                ..ViewPreferences::default()
            }
        );
        let sent = serde_json::to_value(&read).unwrap();
        assert_eq!(sent, json!({ "anyKept": true }));
        assert!(
            serde_json::from_value::<ViewPreferences>(sent)
                .unwrap()
                .any_kept
        );
        let none: ViewPreferences = serde_json::from_value(json!({})).unwrap();
        assert!(!none.any_kept);
        assert_eq!(serde_json::to_value(&none).unwrap(), json!({}));
    }

    /// The puzzle trainer's choice reads from the strings earlier releases kept; one it does not
    /// know (an empty colour, a mode by another name) reads as unset, the page's default, and the
    /// others still load.
    #[test]
    fn the_puzzle_choice_reads_from_its_old_strings() {
        let read: ViewPreferences = serde_json::from_value(json!({
            "kchess:puzzle-mode": "offline",
            "kchess:puzzle-difficulty": "easier",
            "kchess:puzzle-color": "white",
        }))
        .unwrap();
        assert_eq!(read.puzzle_mode, Some(PuzzleTrainMode::Offline));
        assert_eq!(read.puzzle_difficulty, Some(PuzzleDifficulty::Easier));
        assert_eq!(read.puzzle_color, Some(PuzzleColor::White));
        let change = ViewPreference::PuzzleColor(Some(PuzzleColor::Random));
        assert_eq!(
            change.stored(),
            ("kchess:puzzle-color", Some(json!("random")))
        );
        let unknown: ViewPreferences = serde_json::from_value(json!({
            "kchess:puzzle-mode": "lichess",
            "kchess:puzzle-difficulty": "tough",
            "kchess:puzzle-color": "",
            "kchess:puzzle-angle": "fork",
        }))
        .unwrap();
        assert_eq!(
            (
                unknown.puzzle_mode,
                unknown.puzzle_difficulty,
                unknown.puzzle_color
            ),
            (None, None, None)
        );
        assert_eq!(unknown.puzzle_angle.as_deref(), Some("fork"));
    }

    /// The interface size an earlier release kept as `"auto"` reads as unset, which is Auto.
    #[test]
    fn an_earlier_auto_zoom_reads_as_unset() {
        let read: ViewPreferences =
            serde_json::from_value(json!({ "kchess:interface-zoom": "auto" })).unwrap();
        assert_eq!(read.interface_zoom, None);
    }

    /// A change goes as `{ key, value }`, a forget with a null value, and names what it changes.
    #[test]
    fn a_change_names_its_preference() {
        let change = ViewPreference::AnalysisLines(Some(2));
        assert_eq!(
            serde_json::to_value(&change).unwrap(),
            json!({ "key": "kchess:analysis-lines", "value": 2 })
        );
        assert_eq!(change.stored(), ("kchess:analysis-lines", Some(json!(2))));
        let forget: ViewPreference =
            serde_json::from_value(json!({ "key": "kchess:watch-tab", "value": null })).unwrap();
        assert_eq!(forget, ViewPreference::WatchTab(None));
        assert!(forget.is_forget());
        let mut preferences = ViewPreferences::default();
        change.clone().apply(&mut preferences);
        assert_eq!(preferences.analysis_lines, Some(2));
        assert_eq!(change.current(&preferences), change);
        assert_eq!(preferences.each().len(), VIEW_PREFERENCE_KEYS.len());
    }

    /// Every name is unique and one the core accepts.
    #[test]
    fn every_name_is_unique_and_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for key in VIEW_PREFERENCE_KEYS {
            assert!(seen.insert(key), "{key} twice");
            let rest = key.strip_prefix("kchess:").expect("kchess:");
            assert!(
                !rest.is_empty()
                    && key.len() <= 100
                    && rest.bytes().all(|b| b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || b == b'-'
                        || b == b':'),
                "{key}"
            );
        }
    }
}
