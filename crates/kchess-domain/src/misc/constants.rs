//! The string unions domain rules read, and the tables the validators check against: the
//! contract types, settings, variants and library documents. The contracts re-export the unions.

crate::wire_enum!(
    /// Which color scheme the app uses.
    Appearance, APPEARANCES {
        System = "system",
        Light = "light",
        Dark = "dark",
    }
);
crate::wire_enum!(
    /// Built-in engine strength, from beginner to max.
    EngineLevel, ENGINE_LEVELS refused crate::said::CHECK_INVALID_ENGINE_LEVEL {
        Beginner = "beginner",
        Novice = "novice",
        Casual = "casual",
        Club = "club",
        StrongClub = "strong-club",
        Expert = "expert",
        Cm = "cm",
        Fm = "fm",
        Im = "im",
        Gm = "gm",
        SuperGm = "super-gm",
        Max = "max",
    }
);
crate::wire_enum!(
    /// The unfinished game or analysis a page keeps to resume, and the played game a board shows.
    SessionKind, SESSION_KINDS refused {
        Analysis = "analysis",
        Local = "local",
        Computer = "computer",
        ArchiveComputer = "archive:computer",
        ArchiveBoard = "archive:board",
        ArchiveClock = "archive:clock",
    }
);
crate::union!(
    /// Where Game history keeps a game played in KChess: against the computer, two people at one
    /// board, or the chess clock.
    HistoryKind {
        Computer = "computer",
        Board = "board",
        Clock = "clock",
    }
);

impl HistoryKind {
    /// The session a place of this kind keeps its game's identity as.
    pub const fn session(self) -> SessionKind {
        match self {
            HistoryKind::Computer => SessionKind::ArchiveComputer,
            HistoryKind::Board => SessionKind::ArchiveBoard,
            HistoryKind::Clock => SessionKind::ArchiveClock,
        }
    }
}

crate::union!(
    /// What a desktop notification is about; each kind (except `test`) has its own switch in
    /// Settings.
    NotificationKind {
        OpponentMove = "opponentMove",
        LowTime = "lowTime",
        GameEvents = "gameEvents",
        ComputerMove = "computerMove",
        Challenge = "challenge",
        /// A broadcast round the player asked to be alerted to started.
        Broadcast = "broadcast",
        /// A player on the Following list started a game.
        Following = "following",
        Test = "test",
    }
);
crate::union!(
    /// What kind of failure an error is, so a frontend offers the action that can help (a retry,
    /// a reconnect, a copy, nothing) without reading its message.
    ErrorKind {
        /// Lichess could not be reached.
        Offline = "offline",
        /// Lichess did not answer in time.
        TimedOut = "timedOut",
        /// Lichess asked for fewer requests for a while.
        RateLimited = "rateLimited",
        /// The account's login no longer works or lacks a permission: reconnect it.
        Login = "login",
        /// Lichess refused the request for a reason it gave; trying again changes nothing.
        Refused = "refused",
        /// What was asked for does not exist (any more).
        NotFound = "notFound",
        /// Lichess failed or answered something unexpected.
        Unavailable = "unavailable",
        /// No engine can run here: choose or install one.
        NoEngine = "noEngine",
        /// Another window changed what this write was based on; reload before writing again.
        Conflict = "conflict",
        /// The game is being played from another device, which Lichess gave its one stream to.
        Elsewhere = "elsewhere",
        /// The puzzle database is not downloaded: download it to train on its puzzles.
        NoPuzzleDatabase = "noPuzzleDatabase",
        /// Engine help is held back: a live game, or Lichess not yet asked for one. Lent again
        /// once the game ends or the check answers, when the call can be made again.
        Withheld = "withheld",
        /// What KChess saved can no longer be read; it is kept as it was, for a backup to
        /// replace.
        Damaged = "damaged",
    }
);
crate::union!(
    /// Tournament pairing system.
    TournamentSystem refused crate::said::CHECK_INVALID_TOURNAMENT {
        Arena = "arena",
        Swiss = "swiss",
    }
);

/// The days per move a correspondence game may give.
pub const CORRESPONDENCE_DAYS: [f64; 7] = [1.0, 2.0, 3.0, 5.0, 7.0, 10.0, 14.0];
pub const ARENA_CLOCK_MINUTES: &[f64] = &[
    0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 10.0, 15.0, 20.0, 25.0,
    30.0, 40.0, 50.0, 60.0,
];
pub const ARENA_INCREMENTS: &[f64] = &[
    0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0, 60.0,
];
pub const ARENA_DURATIONS: &[f64] = &[
    20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 70.0, 80.0, 90.0, 100.0, 110.0, 120.0,
    150.0, 180.0, 210.0, 240.0, 270.0, 300.0, 330.0, 360.0, 420.0, 480.0, 540.0, 600.0, 720.0,
];
pub const ARENA_WAIT_MINUTES: &[f64] = &[1.0, 2.0, 3.0, 5.0, 10.0, 15.0, 20.0, 30.0, 45.0, 60.0];
pub const PERF_TYPES: &[&str] = &crate::perf::PERF_KEYS;
/// The rating groups of the Lichess opening explorer, in order.
pub const EXPLORER_RATINGS: [f64; 9] = [
    400.0, 1000.0, 1200.0, 1400.0, 1600.0, 1800.0, 2000.0, 2200.0, 2500.0,
];
/// The Lichess TV channels: key (as their links and the API name them) and label, in display
/// order.
pub const TV_CHANNELS: [(&str, crate::said::Said); 16] = [
    ("best", crate::said::TV_BEST),
    ("bullet", crate::said::TV_BULLET),
    ("blitz", crate::said::TV_BLITZ),
    ("rapid", crate::said::TV_RAPID),
    ("classical", crate::said::TV_CLASSICAL),
    ("ultraBullet", crate::said::TV_ULTRA_BULLET),
    ("chess960", crate::said::TV_CHESS960),
    ("kingOfTheHill", crate::said::TV_KING_OF_THE_HILL),
    ("threeCheck", crate::said::TV_THREE_CHECK),
    ("antichess", crate::said::TV_ANTICHESS),
    ("atomic", crate::said::TV_ATOMIC),
    ("horde", crate::said::TV_HORDE),
    ("racingKings", crate::said::TV_RACING_KINGS),
    ("crazyhouse", crate::said::TV_CRAZYHOUSE),
    ("bot", crate::said::TV_BOT),
    ("computer", crate::said::TV_COMPUTER),
];

/// Largest serialized document the core stores.
pub const MAX_DOCUMENT: usize = 2_000_000;
pub const MAX_MOVES: usize = 1024;
