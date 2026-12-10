//! The core's methods: one declaration each, from which `core_api!` (`api.rs`) makes the typed
//! call a frontend sends (`calls`), the method table (`METHODS`), the argument check
//! (`check_arguments`), the trait the core implements (`CoreApi`, one part per area) and the
//! dispatch that runs a call by name on it (`dispatch`).
//!
//! Each argument's type is its check (`check::Validate`): the method receives the argument decoded,
//! checked and normalized; an optional one (after `;`) is `None` when absent or `null`.

use serde_json::Value;

pub use crate::api::{Assist, BoxFuture, Method, Param};
use crate::api::{answer, core_api, count_error};
use crate::check::*;
use crate::error::CoreError;
use crate::types::*;

/// The method `name`, as `METHODS` declares it.
pub fn method(name: &str) -> Option<&'static Method> {
    METHODS.iter().find(|method| method.name == name)
}

core_api! {
    /// Lichess studies, positions and the opening explorer.
    trait StudiesApi {
        #[assist(Lookups)]
        #[check(crate::check::position_lookup)]
        PositionLookup = "positionLookup" fn position_lookup(
            kind: PositionLookupKind,
            fen: Fen;
            options: Option<LookupOptions>
        ) -> crate::types::PositionLookup;
        /// The offline endgame tablebases, which answer `positionLookup`'s tablebase on this
        /// computer for the positions they cover.
        #[reads(Tablebases)]
        TablebaseStatus = "tablebaseStatus" fn tablebase_status() -> crate::types::TablebaseStatus;
        /// Downloads and verifies the tables not yet on disk, reporting `tablebase:progress`.
        #[writes(Tablebases)]
        TablebaseInstall = "tablebaseInstall" fn tablebase_install(
        ) -> crate::types::TablebaseStatus;
        TablebaseCancel = "tablebaseCancel" fn tablebase_cancel() -> ();
        /// Refused while they download.
        #[writes(Tablebases)]
        TablebaseDelete = "tablebaseDelete" fn tablebase_delete() -> crate::types::TablebaseStatus;
        /// Studies an account owns or belongs to on Lichess.
        LichessStudies = "lichessStudies" fn lichess_studies(
            account: Username
        ) -> Reply<Vec<LichessStudy>>;
        /// Every chapter of a study the account can read, and when Lichess says it last changed.
        LichessStudyChapters = "lichessStudyChapters" fn lichess_study_chapters(
            account: Username,
            id: LichessId
        ) -> Reply<crate::types::LichessStudyDownload>;
        /// Every study of the account's with its chapters, in one download: at most 300.
        LichessStudiesExport = "lichessStudiesExport" fn lichess_studies_export(
            account: Username
        ) -> Reply<Vec<crate::types::LichessStudyCopy>>;
        /// When a study last changed on Lichess, in milliseconds, asked without downloading it;
        /// none when Lichess does not say.
        LichessStudyModified = "lichessStudyModified" fn lichess_study_modified(
            account: Username,
            id: LichessId
        ) -> Reply<Option<f64>>;
        /// One chapter of a public study, its first when chapter is empty.
        LichessStudyChapter = "lichessStudyChapter" fn lichess_study_chapter(
            id: LichessId,
            chapter: StudyId
        ) -> crate::types::ChapterInput;
        /// Upload a linked study's edits to Lichess; answers its chapters as Lichess holds them.
        SyncLichessStudy = "syncLichessStudy" fn sync_lichess_study(
            request: StudySyncRequest
        ) -> Reply<Vec<crate::types::ChapterInput>>;
        /// Add a PGN as a chapter of a Lichess study (a new private one when `studyId` is empty).
        ExportToLichessStudy = "exportToLichessStudy" fn export_to_lichess_study(
            account: Username,
            study_id: StudyId,
            name: ChapterName,
            pgn: PgnText
        ) -> Reply<StudyExport>;
        /// A finished Lichess game's PGN, for the analysis board.
        ExportGame = "exportGame" fn export_game(id: GameId) -> String;
        /// A master game's PGN from the masters database, for the analysis board.
        #[assist(Lookups)]
        MastersGame = "mastersGame" fn masters_game(id: GameId) -> String;
        /// The Wikibooks description of a line of UCI moves from the starting position, or none
        /// when it has no page.
        #[assist(Lookups)]
        OpeningDescription = "openingDescription" fn opening_description(
            moves: Moves
        ) -> Option<crate::types::OpeningDescription>;
        /// Month by month, the share of the Lichess games at the position before the line's last
        /// move that went on with it.
        #[assist(Lookups)]
        OpeningPopularity = "openingPopularity" fn opening_popularity(
            moves: Moves
        ) -> Vec<PopularityMonth>;
        /// Lichess's cached cloud evaluation of a position, or none when it has none.
        #[assist(Analysis)]
        CloudEval = "cloudEval" fn cloud_eval(
            fen: Position,
            lines: Bounded<1, 5>
        ) -> Option<crate::types::CloudEval>;
    }

    /// The settings and the stored data.
    trait SettingsApi {
        LoadData = "loadData" fn load_data() -> AppData;
        /// The core settings as stored.
        StoredSettings = "settings" fn stored_settings() -> CoreSettings;
        /// Every setting as stored: the core's preferences and the desktop's.
        DesktopSettings = "desktopSettings" fn desktop_settings() -> Settings;
        SaveSettings = "saveSettings" fn save_settings(settings: CoreSettings) -> CoreSettings;
        /// Store `settings`, edited from `base`: only what changed since `base` is written, so
        /// another window's changes stay. Answers the settings as stored.
        #[writes(DesktopSettings)]
        SaveDesktopSettings = "saveDesktopSettings" fn save_desktop_settings(
            settings: Settings;
            base: Option<Settings>
        ) -> Settings;
        SettingsExport = "settingsExport" fn settings_export(path: SettingsFilePath) -> ();
        #[writes(DesktopSettings)]
        SettingsImport = "settingsImport" fn settings_import(path: SettingsFilePath) -> Settings;
    }

    /// Lichess accounts.
    trait AccountsApi {
        #[writes(Accounts)]
        AddAccount = "addAccount" fn add_account(username: Username) -> AppData;
        #[writes(Accounts)]
        Logout = "logout" fn logout(username: Username) -> AppData;
        #[writes(Accounts)]
        LogoutAll = "logoutAll" fn logout_all() -> AppData;
        #[writes(Accounts)]
        RemoveAccount = "removeAccount" fn remove_account(username: Username) -> AppData;
        /// The connected accounts whose login lacks a permission KChess asks for now, so they
        /// can be connected again before a feature needs it; accounts with every one are left out.
        LoginChecks = "loginChecks" fn login_checks() -> Vec<crate::types::LoginCheck>;
        /// The Lichess server code running now (`GET /api/version`).
        LichessServer = "lichessServer" fn lichess_server() -> crate::types::LichessServer;
        /// A connected account's Lichess preferences that KChess has settings for.
        AccountPreferences = "accountPreferences" fn account_preferences(
            account: Username
        ) -> Reply<crate::types::LichessPreferences>;
        /// Whether a connected account is in Lichess's kid mode.
        AccountKid = "accountKid" fn account_kid(account: Username) -> Reply<bool>;
        /// Turn a connected account's kid mode on or off on Lichess. Answers `true` once done.
        SetAccountKid = "setAccountKid" fn set_account_kid(
            account: Username,
            on: bool
        ) -> Reply<bool>;
    }

    /// Chess.com players, whose games sync like Lichess games.
    trait ChesscomApi {
        /// The Chess.com players whose games are synced, with when each last synced.
        ChesscomAccounts = "chesscomAccounts" fn chesscom_accounts() -> Vec<ChesscomAccount>;
        /// Sync a Chess.com player's games (by username; Chess.com needs no login).
        #[writes(LichessGames, Accounts)]
        AddChesscomAccount = "addChesscomAccount" fn add_chesscom_account(
            username: ChesscomUsername
        ) -> Vec<ChesscomAccount>;
        /// Stop syncing a Chess.com player and delete their games.
        #[writes(LichessGames, Accounts)]
        RemoveChesscomAccount = "removeChesscomAccount" fn remove_chesscom_account(
            username: ChesscomUsername
        ) -> Vec<ChesscomAccount>;
        /// Download new games of one Chess.com player, or of every one.
        #[writes(LichessGames, Accounts)]
        SyncChesscomGames = "syncChesscomGames" fn sync_chesscom_games(;
            username: Option<ChesscomUsername>
        ) -> Vec<ChesscomAccount>;
        /// A Chess.com player's public profile, with their rating, best rating and record in
        /// each speed.
        ChesscomPlayer = "chesscomPlayer" fn chesscom_player(
            username: ChesscomUsername
        ) -> crate::types::ChesscomPlayer;
    }

    /// Synced games, profiles and friends.
    trait GamesApi {
        #[writes(LichessGames, Accounts)]
        SyncGames = "syncGames" fn sync_games(; username: Option<Username>) -> AppData;
        /// Filtered, bounded library rows; full PGN is fetched separately.
        GamePage = "gamePage" fn game_page(
            query: crate::types::GamePageQuery
        ) -> crate::types::GamePage;
        GameLibraryOverview = "gameLibraryOverview" fn game_library_overview(
        ) -> crate::types::GameLibraryOverview;
        /// Patterns in an account's synced games, worked out on this computer.
        Insights = "insights" fn insights(query: InsightsQuery) -> InsightsReport;
        GameRatingHistory = "gameRatingHistory" fn game_rating_history(
            account: GameAccount
        ) -> Vec<RatingSeries>;
        /// Full PGN of one game; list rows omit it to keep the payload small.
        GamePgn = "gamePgn" fn game_pgn(account: GameAccount, id: GameId) -> Option<String>;
        /// A synced game by its id, from any account, with its PGN; for a pasted link.
        SyncedGame = "syncedGame" fn synced_game(id: GameId) -> Option<LichessGame>;
        /// Last profile data saved locally (no network); null fields when never fetched.
        CachedProfile = "cachedProfile" fn cached_profile(
            username: Username
        ) -> crate::types::CachedProfile;
        Profile = "profile" fn profile(username: Username) -> LichessUser;
        RatingHistory = "ratingHistory" fn rating_history(username: Username) -> Vec<RatingSeries>;
        /// Sign in through the browser. `username` is the account Lichess authorised.
        #[writes(Accounts)]
        ConnectLichess = "connectLichess" fn connect_lichess() -> ConnectedLichess;
        /// Keep this connected account's Lichess event stream open while no game is being
        /// played, so challenges and tournament pairings arrive; empty closes it.
        StayConnected = "stayConnected" fn stay_connected(account: OptionalAccount) -> ();
        /// Delete the games and cached profile downloaded for one account, keeping the account.
        #[writes(LichessGames, Accounts, Usage)]
        ClearAccountData = "clearAccountData" fn clear_account_data(
            username: Username
        ) -> AppData;
        /// Players the connected accounts follow on Lichess (needs the follow permission).
        Following = "following" fn following() -> FollowingReport;
        /// Add players as friends without downloading their games.
        #[writes(Accounts)]
        AddFriends = "addFriends" fn add_friends(usernames: FriendList) -> AppData;
        /// Announce (`on`) or not the games an added player starts.
        #[writes(Accounts)]
        SetGameAlerts = "setGameAlerts" fn set_game_alerts(username: Username, on: bool) -> AppData;
    }

    /// ChatGPT explanations.
    trait AiApi {
        /// The ChatGPT connection, and the model and effort every AI feature uses.
        AiStatus = "aiStatus" fn ai_status() -> AiConnection;
        /// Sign a ChatGPT account in through the browser.
        AiConnect = "aiConnect" fn ai_connect() -> AiConnection;
        /// Forget the ChatGPT sign-in on this profile.
        AiDisconnect = "aiDisconnect" fn ai_disconnect() -> AiConnection;
        /// The models the connected account may use.
        AiModels = "aiModels" fn ai_models() -> AiModelList;
        /// Choose the model (null: the account's first) and effort every AI feature uses.
        AiSetOptions = "aiSetOptions" fn ai_set_options(
            model: Option<AiModelName>,
            effort: AiEffort
        ) -> AiConnection;
        /// Explain a move or puzzle from checked facts; refused during a live game.
        #[assist(Explain)]
        AiExplain = "aiExplain" fn ai_explain(request: AiRequest) -> AiExplanation;
    }

    /// The computer's engine, analysis and game review.
    trait EngineApi {
        /// The engine that plays `variant` (standard chess when omitted): Stockfish, or for the
        /// variants it cannot play, the bundled Fairy-Stockfish.
        EngineStatus = "engineStatus" fn engine_status(;
            variant: Option<crate::Variant>
        ) -> crate::types::EngineStatus;
        /// Download and verify the latest official Stockfish build into KChess's own folder.
        /// `updated` is false when the installed copy was already the latest and nothing was
        /// downloaded.
        #[writes(Engine)]
        InstallEngine = "installEngine" fn install_engine() -> EngineInstalled;
        /// Delete the downloaded engine; the bundled and chosen ones are never touched.
        #[writes(Engine)]
        DeleteEngine = "deleteEngine" fn delete_engine() -> ();
        StopEngine = "stopEngine" fn stop_engine() -> ();
        #[assist(Engine)]
        BestMove = "bestMove" fn best_move(
            moves: Moves,
            level: EngineLevel;
            options: Option<BestMoveOptions>
        ) -> String;
        /// The engine's best move at full strength from the position the moves reach, with its
        /// score for the side to move: practising with the computer rates each move by it. In
        /// line, superseded and stopped (`stopEngine`) as `bestMove` is.
        #[assist(Engine)]
        BestLine = "bestLine" fn best_line(
            moves: Moves;
            options: Option<BestMoveOptions>
        ) -> crate::types::BestLine;
        /// The move people rated `rating` would play: one search of a few lines, one of which is
        /// played as often as they would choose it (`kchess_domain::games::human`). `options` as
        /// `bestMove`'s, its `movetime` in place of the rating's.
        #[assist(Engine)]
        HumanMove = "humanMove" fn human_move(
            moves: Moves,
            rating: Rating;
            options: Option<BestMoveOptions>
        ) -> String;
        /// Start analysing a position (replacing any running analysis); updates arrive on
        /// `engine:analysis`.
        #[assist(Analysis)]
        StartAnalysis = "startAnalysis" fn start_analysis(
            request: AnalysisRequest
        ) -> u64;
        /// Stop the running analysis; with `kill`, also closes the engine. With `client`, only
        /// that client's search stops: a stop that arrives after a newer search started (the
        /// core runs calls in any order) leaves it running.
        StopAnalysis = "stopAnalysis" fn stop_analysis(;
            kill: Option<bool>,
            client: Option<AnalysisClient>
        ) -> ();
        /// The stored review of these moves from this position, if any; `variant` is a variant
        /// game's variant.
        #[assist(Review)]
        #[check(crate::check::review_get)]
        ReviewGet = "reviewGet" fn review_get(
            fen: Fen,
            moves: Moves;
            variant: Option<crate::Variant>
        ) -> Option<StoredReview>;
        /// Review a game now, ahead of automatic reviews (a Lichess game is looked up on Lichess
        /// first). Returns what is stored so far; the rest arrives on `review:update`.
        #[assist(Review)]
        ReviewRequest = "reviewRequest" fn review_request(
            request: crate::types::ReviewRequest
        ) -> Option<StoredReview>;
        ReviewCancel = "reviewCancel" fn review_cancel(key: ReviewKey) -> ();
        ReviewStatus = "reviewStatus" fn review_status() -> crate::types::ReviewStatus;
        /// Review summaries of up to one history page of games, by game id.
        ReviewSummaries = "reviewSummaries" fn review_summaries(ids: GameIds) -> Keyed<ReviewSummary>;
        /// Trusts the Stockfish executable at `path`, chosen with the file picker.
        TrustEnginePath = "trustEnginePath" fn trust_engine_path(path: String) -> ();
        /// The engines registered on a connected account's Lichess (`engine:read`).
        LichessEngines = "lichessEngines" fn lichess_engines(
            account: Username
        ) -> Reply<Vec<crate::types::LichessEngine>>;
        /// One engine registered on a connected account's Lichess.
        LichessEngine = "lichessEngine" fn lichess_engine(
            account: Username,
            id: LichessEngineId
        ) -> Reply<crate::types::LichessEngine>;
        /// Register this computer's engine on a connected account's Lichess, served from here
        /// while serving is on (`engine:write`).
        #[writes(Engine)]
        RegisterLichessEngine = "registerLichessEngine" fn register_lichess_engine(
            account: Username
        ) -> Reply<crate::types::LichessEngine>;
        /// Rename an engine registered on Lichess. One that another computer served is served
        /// from here afterwards.
        #[writes(Engine)]
        RenameLichessEngine = "renameLichessEngine" fn rename_lichess_engine(
            account: Username,
            id: LichessEngineId,
            name: LichessEngineName
        ) -> Reply<crate::types::LichessEngine>;
        /// Unregister an engine from Lichess. Answers `true` once done.
        #[writes(Engine)]
        DeleteLichessEngine = "deleteLichessEngine" fn delete_lichess_engine(
            account: Username,
            id: LichessEngineId
        ) -> Reply<bool>;
        /// Whether this computer answers the analysis requests of the engines it serves.
        LichessEngineServing = "lichessEngineServing" fn lichess_engine_serving() -> bool;
        /// Start or stop answering them. Never during a live game of yours. Answers whether it
        /// serves now.
        #[writes(Engine)]
        ServeLichessEngines = "serveLichessEngines" fn serve_lichess_engines(on: bool) -> bool;
    }

    /// Online play and challenges.
    trait OnlineApi {
        StartOnline = "startOnline" fn start_online(
            options: crate::types::OnlineOptions
        ) -> StartResult;
        /// Reattach to a game in progress on any connected account.
        ResumeOnline = "resumeOnline" fn resume_online() -> Option<Resumed>;
        /// Whether engine, review and explorer help is lent now (`online:assistance` reports
        /// each change).
        AssistanceStatus = "assistanceStatus" fn assistance_status() -> crate::types::Assistance;
        CancelOnline = "cancelOnline" fn cancel_online() -> ();
        PlayOnline = "playOnline" fn play_online(id: GameId, r#move: Uci) -> ();
        /// The moves played so far in a correspondence game still on this account's move at
        /// `fen`: the turn a reply from its notification is for.
        CorrespondenceTurn = "correspondenceTurn" fn correspondence_turn(
            account: Username,
            id: GameId,
            fen: FullFen
        ) -> u32;
        /// Send a move to a correspondence game that is not on the board (a reply from its
        /// notification): only while it is still this account's move at `fen` after the `plies`
        /// moves `correspondenceTurn` gave, and only once.
        PlayCorrespondence = "playCorrespondence" fn play_correspondence(
            account: Username,
            id: GameId,
            fen: FullFen,
            plies: u32,
            r#move: Uci
        ) -> ();
        OnlineAction = "onlineAction" fn online_action(
            id: GameId,
            action: crate::types::OnlineAction
        ) -> ();
        /// The chat of the game on the board, or of the one that last ended there (needs the
        /// setting on): the players' room, then, once the game is over, the spectators' (Lichess
        /// shows players theirs only then), which is left out when Lichess can't tell it.
        OnlineChat = "onlineChat" fn online_chat(id: GameId) -> Vec<ChatLine>;
        /// Say a line in a room of that game's chat. One whose answer was lost is read back from
        /// the chat, never sent again.
        SendChat = "sendChat" fn send_chat(id: GameId, room: ChatRoom, text: ChatText) -> ();
        /// Online/playing/signal of the given users, for the game in progress.
        Presence = "presence" fn presence(usernames: PresenceUsers) -> PresenceReport;
        /// Pending challenges to and from the connected accounts.
        Challenges = "challenges" fn challenges() -> Vec<ChallengeInfo>;
        AcceptChallenge = "acceptChallenge" fn accept_challenge(id: GameId) -> ();
        DeclineChallenge = "declineChallenge" fn decline_challenge(
            id: GameId,
            reason: DeclineReason
        ) -> ();
        /// Withdraw a challenge you sent.
        CancelChallenge = "cancelChallenge" fn cancel_challenge(id: GameId) -> ();
        /// A game link any two players can open to play each other, made by `options.account`
        /// so it can withdraw it. The clock, variant and rating come from `options`; it has no
        /// opponent and no colour.
        CreateGameLink = "createGameLink" fn create_game_link(
            options: crate::types::OnlineOptions
        ) -> Reply<GameLinks>;
        /// Withdraw a game link `account` made. Answers `true` once done, `false` when Lichess no
        /// longer has it (someone joined, or it expired).
        CancelGameLink = "cancelGameLink" fn cancel_game_link(
            account: Username,
            id: GameId
        ) -> Reply<bool>;
        /// A challenge by its link, as `account` sees it. One still open to the account joins
        /// the pending challenges, where it is accepted or declined.
        ShowChallenge = "showChallenge" fn show_challenge(
            account: Username,
            id: GameId
        ) -> Reply<ChallengeInfo>;
        /// The bots online on Lichess, to challenge.
        OnlineBots = "onlineBots" fn online_bots() -> Vec<OnlineBot>;
        /// Games the connected accounts are playing, most urgent first.
        OngoingGames = "ongoingGames" fn ongoing_games() -> Vec<OngoingGame>;
        /// Open one of those games on the online board (a correspondence game, or a live one).
        OpenGame = "openGame" fn open_game(account: Username, id: GameId) -> ();
    }

    /// Lichess players: profiles, ratings, messages and relations.
    trait SocialApi {
        PlayerPerf = "playerPerf" fn player_perf(username: Username, perf: PerfType) -> PerfStats;
        Crosstable = "crosstable" fn crosstable(
            a: Username,
            b: Username
        ) -> crate::types::Crosstable;
        /// A player's latest public games, from their side; `rated` returns more of their rated
        /// ones.
        RecentGames = "recentGames" fn recent_games(
            username: Username;
            rated: Option<bool>
        ) -> Vec<LichessGame>;
        /// A Lichess private message from one of the connected accounts.
        SendMessage = "sendMessage" fn send_message(
            account: Username,
            username: Username,
            text: MessageText
        ) -> Reply<MessageSent>;
        /// Whether a connected account follows or blocks a player on Lichess.
        Relation = "relation" fn relation(
            account: Username,
            username: Username
        ) -> Reply<LichessRelation>;
        /// Follow, unfollow, block or unblock a player on Lichess as a connected account.
        /// Answers `true` once done.
        SetRelation = "setRelation" fn set_relation(
            account: Username,
            username: Username,
            action: RelationAction
        ) -> Reply<bool>;
        /// Many players' Lichess profiles at once (fewer details than `profile`), unknown names
        /// left out.
        Profiles = "profiles" fn profiles(usernames: FriendList) -> Vec<LichessUser>;
        /// The top players of a rating category.
        Leaderboard = "leaderboard" fn leaderboard(perf: PerfType) -> Vec<LeaderboardEntry>;
        /// Players whose names start with `term` (three characters or more).
        SearchPlayers = "searchPlayers" fn search_players(
            term: Username
        ) -> Vec<PlayerSuggestion>;
        /// The players on FIDE's rating lists whose names match `query` (three characters or
        /// more).
        SearchFidePlayers = "searchFidePlayers" fn search_fide_players(
            query: FideQuery
        ) -> Vec<crate::types::FidePlayer>;
        /// A player on FIDE's rating lists, by their FIDE id.
        FidePlayer = "fidePlayer" fn fide_player(id: FideId) -> crate::types::FidePlayer;
        /// A FIDE player's rating history in standard, rapid and blitz.
        FideRatings = "fideRatings" fn fide_ratings(id: FideId) -> FideRatingHistory;
        /// A player's recent Lichess activity, by day.
        Activity = "activity" fn activity(username: Username) -> Vec<ActivityDay>;
        /// What the players on the Following list did lately, newest first.
        Timeline = "timeline" fn timeline() -> Vec<TimelineEntry>;
        /// Upload a PGN game to Lichess (as `account`, or anonymously when empty) for its page.
        ImportGame = "importGame" fn import_game(
            account: OptionalAccount,
            pgn: PgnText
        ) -> ImportedGame;
        /// The games a connected account bookmarked on Lichess, from its side.
        BookmarkedGames = "bookmarkedGames" fn bookmarked_games(
            account: Username
        ) -> Reply<Vec<LichessGame>>;
        /// Bookmark a Lichess game as a connected account (`on`), or remove its bookmark.
        /// Answers `true` once done.
        SetBookmark = "setBookmark" fn set_bookmark(
            account: Username,
            id: LichessId,
            on: bool
        ) -> Reply<bool>;
        /// The games a connected account imported to Lichess, newest first.
        ImportedGames = "importedGames" fn imported_games(
            account: Username
        ) -> Reply<Vec<UploadedGame>>;
        /// Every rating category's top ten at once.
        TopPlayers = "topPlayers" fn top_players() -> Vec<TopList>;
        /// The private notes a connected account wrote about a player, newest first.
        PlayerNotes = "playerNotes" fn player_notes(
            account: Username,
            username: Username
        ) -> Reply<Vec<PlayerNote>>;
        /// Add a private note about a player as a connected account. Answers `true` once added.
        AddPlayerNote = "addPlayerNote" fn add_player_note(
            account: Username,
            username: Username,
            text: NoteText
        ) -> Reply<bool>;
    }

    /// Lichess TV and broadcasts.
    trait SpectateApi {
        /// Lichess TV channels and who is on each.
        TvChannels = "tvChannels" fn tv_channels() -> Vec<TvChannel>;
        /// Watch a TV channel or any game by id (replacing what was watched); frames on
        /// `watch:frame`. Answers the watch's session.
        Watch = "watch" fn watch(target: WatchTarget) -> u64;
        /// Follow a broadcast round's live PGN; updates on `watch:broadcast`. Answers the watch's
        /// session.
        WatchBroadcast = "watchBroadcast" fn watch_broadcast(round_id: LichessId) -> u64;
        /// Stop watching; with `session`, only that watch, never one begun after it.
        StopWatching = "stopWatching" fn stop_watching(; session: Option<WatchSession>) -> ();
        /// A player's game in progress, or else the last one they played.
        CurrentGame = "currentGame" fn current_game(username: Username) -> PlayerGame;
        /// The spectators' chat of a game: none when nobody spoke in it.
        GameChat = "gameChat" fn game_chat(id: GameId) -> Vec<ChatLine>;
        /// A TV channel's best games in progress.
        TvChannelGames = "tvChannelGames" fn tv_channel_games(
            channel: TvChannelKey
        ) -> Vec<LiveGame>;
        /// Who is streaming chess now.
        LiveStreamers = "liveStreamers" fn live_streamers() -> Vec<LiveStreamer>;
        /// The simuls running now, then those still taking players, as Lichess lists them.
        CurrentSimuls = "currentSimuls" fn current_simuls() -> Vec<Simul>;
        LichessPicture = "lichessPicture" fn lichess_picture(
            url: LichessPictureUrl
        ) -> crate::types::LichessPicture;
        /// Follow the games the players play against each other, as they start and end; the
        /// games in progress on `watch:games`. Answers the stream's session.
        WatchPlayersGames = "watchPlayersGames" fn watch_players_games(
            usernames: StreamUsers
        ) -> u64;
        /// Follow games side by side: each one's position, and its result once it ends, on
        /// `watch:games`. Answers the stream's session.
        WatchGames = "watchGames" fn watch_games(ids: GameIds) -> u64;
        /// Add games to the games `session` follows.
        AddWatchedGames = "addWatchedGames" fn add_watched_games(
            session: WatchSession,
            ids: GameIds
        ) -> ();
        /// Stop the games stream `session`.
        StopGames = "stopGames" fn stop_games(session: WatchSession) -> ();
        Broadcasts = "broadcasts" fn broadcasts(
            ; query: Option<BroadcastQuery>
        ) -> Vec<BroadcastSummary>;
        BroadcastTour = "broadcastTour" fn broadcast_tour(id: LichessId) -> BroadcastTourDetail;
        /// The tournament a broadcast round is in.
        BroadcastRound = "broadcastRound" fn broadcast_round(id: LichessId) -> BroadcastRoundPlace;
        /// The broadcasts the player is alerted to when a round starts (`broadcast:round-started`).
        #[reads(Broadcasts)]
        BroadcastAlerts = "broadcastAlerts" fn broadcast_alerts() -> Vec<BroadcastAlert>;
        /// Alert the player (`on`) or no longer to the tournament `tour_id`'s rounds as they
        /// start: every round, or `round_id` alone. A round already under way is not announced.
        /// Answers the alerts.
        #[writes(Broadcasts)]
        SetBroadcastAlert = "setBroadcastAlert" fn set_broadcast_alert(
            tour_id: LichessId,
            on: bool;
            round_id: Option<LichessId>
        ) -> Vec<BroadcastAlert>;
        /// Lichess's official broadcasts: those with a round on or to come, best first, then the
        /// last finished.
        OfficialBroadcasts = "officialBroadcasts" fn official_broadcasts() -> Vec<BroadcastSummary>;
        /// The broadcasts a player made, newest first, a page at a time (a connected account sees
        /// its own private ones too).
        UserBroadcasts = "userBroadcasts" fn user_broadcasts(
            username: Username;
            page: Option<BroadcastPageNumber>
        ) -> BroadcastPage;
        /// The broadcast rounds the account is a member of, most recent first.
        MyBroadcastRounds = "myBroadcastRounds" fn my_broadcast_rounds(
            account: Username
        ) -> Reply<Vec<MyBroadcastRound>>;
        /// A broadcast tournament's players, best first.
        BroadcastPlayers = "broadcastPlayers" fn broadcast_players(
            tour_id: LichessId
        ) -> Vec<BroadcastPlayer>;
        /// One player of a broadcast tournament, with their games in it.
        BroadcastPlayerGames = "broadcastPlayerGames" fn broadcast_player_games(
            tour_id: LichessId,
            player: BroadcastPlayerId
        ) -> BroadcastPlayerDetail;
        /// A broadcast tournament's team standings, best first.
        BroadcastTeams = "broadcastTeams" fn broadcast_teams(
            tour_id: LichessId
        ) -> Vec<BroadcastTeam>;
        /// Follow every live round of a broadcast tournament, or of the group `group_id` it is in,
        /// in one stream; each round's updates on `watch:broadcast` under its own round. Answers
        /// the watch's session.
        WatchBroadcastTour = "watchBroadcastTour" fn watch_broadcast_tour(
            tour_id: LichessId;
            group_id: Option<LichessId>
        ) -> u64;
        /// Creates a broadcast tournament run by the account.
        CreateBroadcast = "createBroadcast" fn create_broadcast(
            account: Username,
            form: BroadcastForm
        ) -> Reply<BroadcastTourDetail>;
        /// Replaces the whole of a broadcast tournament the account runs. Answers `true` once set.
        UpdateBroadcast = "updateBroadcast" fn update_broadcast(
            account: Username,
            tour_id: LichessId,
            form: BroadcastForm
        ) -> Reply<bool>;
        /// Adds a round to a broadcast tournament the account runs.
        CreateBroadcastRound = "createBroadcastRound" fn create_broadcast_round(
            account: Username,
            tour_id: LichessId,
            round: BroadcastRoundForm
        ) -> Reply<BroadcastRoundRef>;
        /// Changes what the form names of a round the account runs.
        UpdateBroadcastRound = "updateBroadcastRound" fn update_broadcast_round(
            account: Username,
            round_id: LichessId,
            round: BroadcastRoundForm
        ) -> Reply<BroadcastRoundRef>;
        /// Removes every game of a round the account runs. Answers `true` once done.
        ResetBroadcastRound = "resetBroadcastRound" fn reset_broadcast_round(
            account: Username,
            round_id: LichessId
        ) -> Reply<bool>;
        /// Sends games as PGN to a round the account runs that has no source of its own.
        PushBroadcastRound = "pushBroadcastRound" fn push_broadcast_round(
            account: Username,
            round_id: LichessId,
            pgn: PgnText
        ) -> Reply<BroadcastPushed>;
    }

    /// Lichess tournaments.
    trait TournamentsApi {
        /// Current arenas, and the Swiss events of the account's teams.
        Tournaments = "tournaments" fn tournaments(account: OptionalAccount) -> TournamentList;
        /// One tournament; `page` picks the leaderboard page (10 players each, arenas only).
        Tournament = "tournament" fn tournament(
            system: TournamentSystem,
            id: TournamentId,
            account: OptionalAccount;
            page: Option<StandingPage>
        ) -> TournamentDetail;
        /// Answers `true` once joined. A team battle is joined with one of its teams the account
        /// is in (`team`), unless it joined before.
        #[writes(Tournaments)]
        JoinTournament = "joinTournament" fn join_tournament(
            system: TournamentSystem,
            id: TournamentId,
            account: Username;
            password: Option<TournamentPassword>,
            team: Option<TeamId>
        ) -> Reply<bool>;
        /// Answers `true` once left.
        #[writes(Tournaments)]
        LeaveTournament = "leaveTournament" fn leave_tournament(
            system: TournamentSystem,
            id: TournamentId,
            account: Username
        ) -> Reply<bool>;
        /// Creates an arena on Lichess run by the account.
        #[writes(Tournaments)]
        CreateTournament = "createTournament" fn create_tournament(
            account: Username,
            arena: NewArena
        ) -> Reply<TournamentSummary>;
        /// The account's new settings for an arena it made.
        #[writes(Tournaments)]
        UpdateTournament = "updateTournament" fn update_tournament(
            account: Username,
            id: TournamentId,
            arena: NewArena
        ) -> Reply<TournamentSummary>;
        /// Ends an arena or Swiss event the account made. Answers `true` once ended.
        #[writes(Tournaments)]
        TerminateTournament = "terminateTournament" fn terminate_tournament(
            system: TournamentSystem,
            id: TournamentId,
            account: Username
        ) -> Reply<bool>;
        /// The teams of a team battle the account made, and how many leaders of each score.
        /// Answers `true` once set.
        #[writes(Tournaments)]
        UpdateTeamBattle = "updateTeamBattle" fn update_team_battle(
            account: Username,
            id: TournamentId,
            teams: TeamIds,
            leaders: LeaderCount
        ) -> Reply<bool>;
        /// A finished arena's results, best first: the first `nb` players (100 when absent).
        TournamentResults = "tournamentResults" fn tournament_results(
            id: TournamentId;
            nb: Option<ResultCount>
        ) -> Vec<TournamentStanding>;
        /// A team battle's teams, best first, with their top players.
        TournamentTeams = "tournamentTeams" fn tournament_teams(
            id: TournamentId
        ) -> Vec<TeamStanding>;
        /// The arenas a player made, the last starting first (at most 30).
        CreatedTournaments = "createdTournaments" fn created_tournaments(
            username: Username
        ) -> Vec<TournamentSummary>;
        /// The arenas a player played, the last first, with their rank and score (at most 30).
        PlayedTournaments = "playedTournaments" fn played_tournaments(
            username: Username
        ) -> Vec<PlayedTournament>;
        /// Creates a Swiss event for a team the account leads.
        #[writes(Tournaments)]
        CreateSwiss = "createSwiss" fn create_swiss(
            account: Username,
            team: TeamId,
            swiss: NewSwiss
        ) -> Reply<TournamentSummary>;
        /// The account's new settings for a Swiss event it made.
        #[writes(Tournaments)]
        UpdateSwiss = "updateSwiss" fn update_swiss(
            account: Username,
            id: TournamentId,
            swiss: NewSwiss
        ) -> Reply<TournamentSummary>;
        /// Starts the next round of a Swiss event the account made at `date` (milliseconds);
        /// later rounds then wait to be started too. Answers `true` once set.
        #[writes(Tournaments)]
        ScheduleSwissRound = "scheduleSwissRound" fn schedule_swiss_round(
            account: Username,
            id: TournamentId,
            date: RoundDate
        ) -> Reply<bool>;
        /// A Swiss event in FIDE's Tournament Report File format.
        SwissTrf = "swissTrf" fn swiss_trf(id: TournamentId) -> String;
        /// The bulk pairings the account scheduled.
        BulkPairings = "bulkPairings" fn bulk_pairings(account: Username) -> Reply<Vec<BulkPairing>>;
        BulkPairingShow = "bulkPairing" fn bulk_pairing(
            account: Username,
            id: LichessId
        ) -> Reply<BulkPairing>;
        /// Schedules games between connected accounts, run by `account`; every player's own
        /// login goes with it. Lichess takes all of the games or none.
        CreateBulkPairing = "createBulkPairing" fn create_bulk_pairing(
            account: Username,
            pairing: NewBulkPairing
        ) -> Reply<BulkPairing>;
        /// Cancels a bulk pairing whose games are not yet created; answers `true` once it is.
        CancelBulkPairing = "cancelBulkPairing" fn cancel_bulk_pairing(
            account: Username,
            id: LichessId
        ) -> Reply<bool>;
        /// Starts every clock of a bulk pairing's games now.
        StartBulkPairingClocks = "startBulkPairingClocks" fn start_bulk_pairing_clocks(
            account: Username,
            id: LichessId
        ) -> Reply<bool>;
        /// Adds a bulk pairing's games to a new database named `name`.
        #[writes(GameDb)]
        BulkPairingGames = "bulkPairingGames" fn bulk_pairing_games(
            account: Username,
            id: LichessId,
            name: DatabaseName
        ) -> Reply<GameDbSaved>;
        /// Starts a game's clocks now, with both players' logins: both are connected accounts.
        StartGameClocks = "startGameClocks" fn start_game_clocks(
            game: GameId,
            white: Username,
            black: Username
        ) -> Reply<bool>;
    }

    /// Lichess teams.
    trait TeamsApi {
        /// The teams a player is in.
        TeamsOf = "teamsOf" fn teams_of(username: Username) -> Vec<LichessTeam>;
        /// Teams whose name matches `text`, or the most popular ones when it is empty or
        /// absent; `page` from 1 (the first when absent).
        SearchTeams = "searchTeams" fn search_teams(
            ; text: Option<TeamQuery>,
            page: Option<TeamListPage>
        ) -> TeamList;
        /// One team; as `account`, whether it is a member or asked to join, when it has a login.
        Team = "team" fn team(id: TeamId, account: OptionalAccount) -> LichessTeam;
        /// A team's arenas and Swiss events, the latest ten of each.
        TeamTournaments = "teamTournaments" fn team_tournaments(
            id: TeamId
        ) -> Vec<TournamentSummary>;
        /// A team's members, the latest to join first (at most 5,000); as `account` when the list
        /// is private to its members.
        TeamMembers = "teamMembers" fn team_members(
            id: TeamId,
            account: OptionalAccount
        ) -> Vec<TeamMember>;
        /// Joins a team as the account; a team that reviews who joins needs `message`, and one
        /// with a password its `password`. Answers `true` once joined or asked.
        JoinTeam = "joinTeam" fn join_team(
            account: Username,
            id: TeamId;
            message: Option<TeamJoinMessage>,
            password: Option<TeamPassword>
        ) -> Reply<bool>;
        /// Answers `true` once left.
        LeaveTeam = "leaveTeam" fn leave_team(account: Username, id: TeamId) -> Reply<bool>;
        /// The messages leaders sent the account's teams, or one team's when `team` is given,
        /// the newest first; `page` from 1.
        TeamUpdates = "teamUpdates" fn team_updates(
            account: Username;
            team: Option<TeamId>,
            page: Option<TeamListPage>
        ) -> Reply<TeamUpdatePage>;
        /// The requests to join a team the account leads, waiting for an answer.
        TeamRequests = "teamRequests" fn team_requests(
            account: Username,
            id: TeamId
        ) -> Reply<Vec<TeamJoinRequest>>;
        /// Lets `username` into a team the account leads (`accept`), or turns them down.
        /// Answers `true` once done.
        AnswerTeamRequest = "answerTeamRequest" fn answer_team_request(
            account: Username,
            id: TeamId,
            username: Username,
            accept: bool
        ) -> Reply<bool>;
        /// Removes a member from a team the account leads. Answers `true` once done.
        KickTeamMember = "kickTeamMember" fn kick_team_member(
            account: Username,
            id: TeamId,
            username: Username
        ) -> Reply<bool>;
        /// Sends every member of a team the account leads a message. Answers `true` once sent.
        MessageTeam = "messageTeam" fn message_team(
            account: Username,
            id: TeamId,
            text: MessageText
        ) -> Reply<bool>;
    }

    /// Puzzles, the puzzle database, training runs and the voice input log.
    trait PuzzlesApi {
        /// Lichess puzzle training. Rated results change the account's Lichess puzzle rating.
        PuzzleNext = "puzzleNext" fn puzzle_next(
            request: crate::types::PuzzleRequest
        ) -> Reply<PuzzleDraw>;
        /// Report a puzzle result to Lichess (needs `puzzle:write`).
        #[writes(Puzzles)]
        PuzzleSolve = "puzzleSolve" fn puzzle_solve(
            request: PuzzleSolveRequest
        ) -> Reply<PuzzleSolveResult>;
        /// The daily puzzle; public, nothing is recorded.
        PuzzleDaily = "puzzleDaily" fn puzzle_daily() -> Puzzle;
        /// One puzzle by its Lichess id; public, nothing is recorded.
        PuzzleById = "puzzleById" fn puzzle_by_id(id: PuzzleId) -> Puzzle;
        /// Read-only: the account's puzzle dashboard, as Lichess reports it.
        PuzzleDashboard = "puzzleDashboard" fn puzzle_dashboard(
            account: Username,
            days: Days
        ) -> Reply<crate::types::PuzzleDashboard>;
        /// Read-only: the account's most recent puzzle attempts.
        PuzzleActivity = "puzzleActivity" fn puzzle_activity(
            account: Username,
            max: ActivityMax
        ) -> Reply<Vec<PuzzleActivityEntry>>;
        /// Read-only: the puzzles of `theme` the account failed on Lichess in the last `days`
        /// days, to play again.
        PuzzleReplay = "puzzleReplay" fn puzzle_replay(
            account: Username,
            days: Days,
            theme: PuzzleAngle
        ) -> Reply<crate::types::PuzzleReplay>;
        /// A Lichess puzzle race's results, while Lichess keeps them (half an hour).
        PuzzleRace = "puzzleRace" fn puzzle_race(id: RacerId) -> crate::types::PuzzleRace;
        /// Read-only: anyone's public Storm dashboard.
        StormDashboard = "stormDashboard" fn storm_dashboard(
            username: Username,
            days: Days
        ) -> crate::types::StormDashboard;
        /// Local puzzle database (downloaded from database.lichess.org).
        #[reads(Puzzles)]
        PuzzleDbStatus = "puzzleDbStatus" fn puzzle_db_status() -> crate::types::PuzzleDbStatus;
        #[writes(Puzzles)]
        PuzzleDbInstall = "puzzleDbInstall" fn puzzle_db_install() -> crate::types::PuzzleDbStatus;
        PuzzleDbCancel = "puzzleDbCancel" fn puzzle_db_cancel() -> ();
        #[writes(Puzzles)]
        PuzzleDbDelete = "puzzleDbDelete" fn puzzle_db_delete() -> crate::types::PuzzleDbStatus;
        LocalPuzzles = "localPuzzles" fn local_puzzles(query: LocalPuzzleQuery) -> Vec<Puzzle>;
        /// Puzzles of rising difficulty, for Storm, Streak and Rush.
        LocalLadder = "localLadder" fn local_ladder(query: LocalLadderQuery) -> Vec<Puzzle>;
        /// Local training log (Practice, Downloaded and Rated attempts), kept in the puzzle
        /// database. It never leaves this computer.
        #[writes(Puzzles)]
        RecordPuzzleAttempt = "recordPuzzleAttempt" fn record_puzzle_attempt(
            attempt: PuzzleAttemptInput
        ) -> crate::types::PuzzleProgress;
        PuzzleProgress = "puzzleProgress" fn puzzle_progress(
            query: PuzzleProgressQuery
        ) -> crate::types::PuzzleProgress;
        /// The puzzles missed at least once in the training log, the one due soonest first.
        PuzzleSchedule = "puzzleSchedule" fn puzzle_schedule() -> Vec<crate::types::PuzzleCard>;
        /// Local scores (Storm, Streak, Rush and the practice drills). They never leave this
        /// computer.
        #[writes(Puzzles)]
        SaveRun = "saveRun" fn save_run(run: RunInput) -> RunSaved;
        RunSummary = "runSummary" fn run_summary(kind: RunKind) -> crate::types::RunSummary;
        /// The drills of `kind` missed at least once, the one due soonest first.
        RunSchedule = "runSchedule" fn run_schedule(kind: RunKind) -> Vec<crate::types::RunCard>;
        #[writes(Puzzles)]
        ClearRuns = "clearRuns" fn clear_runs(; kind: Option<RunKind>) -> ();
        /// Local log of voice input (Settings › Voice). It never leaves this computer unless
        /// exported. Answers the new entry's id.
        #[writes(VoiceHistory)]
        SaveVoiceAttempt = "saveVoiceAttempt" fn save_voice_attempt(
            attempt: VoiceAttemptInput
        ) -> i64;
        #[writes(VoiceHistory)]
        UpdateVoiceAttempt = "updateVoiceAttempt" fn update_voice_attempt(
            id: VoiceId,
            update: VoiceUpdate
        ) -> ();
        /// Newest first.
        VoiceHistory = "voiceHistory" fn voice_history(limit: VoiceLimit) -> Vec<VoiceAttempt>;
        #[writes(VoiceHistory)]
        ClearVoiceHistory = "clearVoiceHistory" fn clear_voice_history() -> ();
        /// The voice input log as a document to export.
        VoiceHistoryDocument = "voiceHistoryDocument" fn voice_history_document() -> String;
    }

    /// Offline speech recognition and its model.
    trait VoiceApi {
        /// Offline speech recognition: listens for these phrases, discarding any utterance in
        /// progress.
        VoiceStart = "voiceStart" fn voice_start(
            grammar: VoiceGrammar,
            sample_rate: SampleRate
        ) -> ();
        /// Base64 16-bit little-endian mono PCM at the started sample rate.
        VoiceAccept = "voiceAccept" fn voice_accept(audio: VoiceAudio) -> crate::voice::Heard;
        /// Ends the utterance (push-to-talk released).
        VoiceFinish = "voiceFinish" fn voice_finish() -> crate::voice::Heard;
        /// Releases the recognizer and its model.
        VoiceStop = "voiceStop" fn voice_stop() -> ();
        /// Whether the offline speech model is installed, or being prepared.
        VoiceModelStatus = "voiceModelStatus" fn voice_model_status() -> crate::voice::Status;
        /// Downloads, verifies and unpacks the speech model, reporting `voicemodel:progress`.
        VoiceModelInstall = "voiceModelInstall" fn voice_model_install() -> ();
        /// Deletes the downloaded speech model, refused while it downloads or voice input
        /// listens; `voiceModelInstall` brings it back.
        VoiceModelDelete = "voiceModelDelete" fn voice_model_delete() -> ();
    }

    /// The local library: studies, played games, drills, sessions and repertoire notes.
    trait LibraryApi {
        /// The local library as saved: studies, played games, drills, sessions and training
        /// notes.
        Library = "library" fn library() -> crate::types::Library;
        /// One change to the studies. `incremental` answers only the studies it changed;
        /// `based_on` is the chapter's PGN as the window last read it, so a save over a change
        /// made elsewhere is refused.
        #[writes(Studies)]
        StudyCommand = "studyCommand" fn study_command(
            command: crate::types::StudyCommand;
            incremental: Option<bool>,
            based_on: Option<crate::check::ChapterPgn>
        ) -> StudyCommandResult;
        /// Deletes chapter `chapter` of the linked study `id` on Lichess, then here: the study
        /// stays linked, so its other edits still upload. Refused once the study's chapters were
        /// moved, added or removed since the download, and for its only chapter.
        #[writes(Studies)]
        DeleteCloudChapter = "deleteCloudChapter" fn delete_cloud_chapter(
            id: LibraryId,
            chapter: LibraryId
        ) -> Reply<StudyCommandResult>;
        /// Add or replace a played game; it becomes the most recent.
        #[writes(PlayedGames)]
        SaveArchivedGame = "saveArchivedGame" fn save_archived_game(game: ArchivedGame) -> ();
        #[writes(PlayedGames)]
        RemoveArchivedGame = "removeArchivedGame" fn remove_archived_game(id: LibraryId) -> ();
        /// Drills from a stored review's mistakes (one side's, when given); `added` counts new
        /// ones.
        #[writes(Drills)]
        AddMistakes = "addMistakes" fn add_mistakes(
            review_key: ReviewKey;
            color: Option<Side>
        ) -> MistakesAdded;
        /// Drills of one kind of tactic from the player's mistakes and blunders in the reviewed
        /// games of an Insights filter, the newest first, a few at a time; `added` counts new
        /// ones.
        #[writes(Drills)]
        PractiseTactic = "practiseTactic" fn practise_tactic(
            query: InsightsQuery,
            tactic: crate::types::MissedTactic
        ) -> MistakesAdded;
        /// Schedule a drill again; answers every drill.
        #[writes(Drills)]
        AnswerMistake = "answerMistake" fn answer_mistake(id: LibraryId, solved: bool) -> Vec<Drill>;
        /// The reviewed games with positions in practice, most recently played first.
        MistakeGames = "mistakeGames" fn mistake_games() -> Vec<MistakeGame>;
        /// Keep an unfinished game or analysis so it can be resumed. `based_on` is the session as
        /// the frontend last read or saved it, so a save over one continued elsewhere since (the
        /// command line, another window) is refused.
        #[writes(Sessions)]
        SaveSession = "saveSession" fn save_session(
            kind: SessionKind,
            session: SessionDocument;
            based_on: Option<crate::check::SessionBase>
        ) -> ();
        /// Tournaments joined from KChess that have not ended.
        #[reads(Tournaments)]
        JoinedTournaments = "joinedTournaments" fn joined_tournaments() -> Vec<JoinedTournament>;
        /// The unfinished game or analysis of this kind kept to resume, or null; the library's
        /// `sessions` alone.
        #[reads(Sessions)]
        Session = "session" fn session(kind: SessionKind) -> Option<SessionDocument>;
        /// The mistake drills; the library's `mistakes` alone.
        Mistakes = "mistakes" fn mistakes() -> Vec<Drill>;
        /// The played games, the most recent first; the library's `games` alone.
        PlayedGames = "playedGames" fn played_games() -> Vec<crate::types::PlayedGame>;
        /// The saved studies; the library's `studies` alone.
        #[reads(Studies)]
        Studies = "studies" fn studies() -> Vec<crate::types::Study>;
        /// The library without its played games, sessions or tournaments, all read at once: the
        /// studies, mistake drills and repertoire notes that practice and Home show together.
        PracticeLibrary = "practiceLibrary" fn practice_library() -> crate::types::Library;
        /// Answers every repertoire's missed positions.
        #[writes(Repertoire)]
        RecordRepertoireMiss = "recordRepertoireMiss" fn record_repertoire_miss(
            key: RepertoireKey,
            fen: Position
        ) -> RepertoireMisses;
        /// Forget a repertoire's misses; answers the misses left and the ones removed (for Undo).
        #[writes(Repertoire)]
        ClearRepertoireMisses = "clearRepertoireMisses" fn clear_repertoire_misses(
            key: RepertoireKey
        ) -> ClearedMisses;
        /// Put back a cleared repertoire's misses (Undo), added to any recorded since.
        #[writes(Repertoire)]
        RestoreRepertoireMisses = "restoreRepertoireMisses" fn restore_repertoire_misses(
            key: RepertoireKey,
            misses: MissCounts
        ) -> RepertoireMisses;
        /// Answer a repertoire line right or wrong; its spaced-repetition schedule moves on.
        /// Returns every repertoire's schedule.
        #[writes(Repertoire)]
        ReviewRepertoireLine = "reviewRepertoireLine" fn review_repertoire_line(
            key: RepertoireKey,
            line: RepertoireLine,
            correct: bool
        ) -> RepertoireSchedule;
        /// How each page was last left (tabs, filters, toggles).
        #[reads(ViewPreferences)]
        ViewPreferences = "viewPreferences" fn view_preferences() -> crate::types::ViewPreferences;
        /// Remember a view preference for every KChess app on this profile; a null value forgets
        /// it.
        #[writes(ViewPreferences)]
        SetViewPreference = "setViewPreference" fn set_view_preference(
            preference: ViewPreference
        ) -> ();
        /// The notifications kept on this profile, newest first: at most 100, none older than
        /// 30 days.
        #[reads(Notifications)]
        Notifications = "notifications" fn notifications() -> Vec<NotificationEntry>;
        /// Keep a notification the app showed. One with the key of a kept one replaces it, or,
        /// saying the same, leaves it as it was. Answers the notifications kept.
        #[writes(Notifications)]
        RecordNotification = "recordNotification" fn record_notification(
            entry: NotificationInput
        ) -> Vec<NotificationEntry>;
        /// Mark one notification read, or every one. Answers the notifications kept.
        #[writes(Notifications)]
        MarkNotificationsRead = "markNotificationsRead" fn mark_notifications_read(;
            id: Option<NotificationId>
        ) -> Vec<NotificationEntry>;
        /// Remove one notification, or every one. Answers the notifications kept.
        #[writes(Notifications)]
        ClearNotifications = "clearNotifications" fn clear_notifications(;
            id: Option<NotificationId>
        ) -> Vec<NotificationEntry>;
    }

    /// The local game database: PGN files imported into databases of any size, searched by
    /// player, event, year and rating. Every read that shows games or moves is help a live game
    /// withholds, as the opening explorer is.
    trait GameDbApi {
        #[reads(GameDb)]
        GameDbStatus = "gameDbStatus" fn game_db_status() -> crate::types::GameDbStatus;
        /// Reads the PGN file at `path` into the database `into`, or into a new one named `name`
        /// (the file's name when absent). Progress arrives as `gamedb:progress`; a failed or
        /// cancelled import leaves every database as it was.
        #[writes(GameDb)]
        GameDbImport = "gameDbImport" fn game_db_import(
            path: PgnFilePath;
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbImported;
        /// Stops the import that runs; it ends as `cancelled`.
        GameDbCancel = "gameDbCancel" fn game_db_cancel() -> ();
        #[writes(GameDb)]
        GameDbDelete = "gameDbDelete" fn game_db_delete(
            database: DatabaseId
        ) -> crate::types::GameDbStatus;
        /// Renames `database`. Refused for "Your games", while an import into it runs, and when
        /// another database has that name, whatever its case.
        #[writes(GameDb)]
        GameDbRename = "gameDbRename" fn game_db_rename(
            database: DatabaseId,
            name: DatabaseName
        ) -> crate::types::GameDbStatus;
        /// One page of the games a search matches.
        #[assist(Lookups)]
        GameDbGames = "gameDbGames" fn game_db_games(query: GameDbQuery) -> GameDbPage;
        /// A game's PGN, for the analysis board.
        #[assist(Lookups)]
        GameDbGame = "gameDbGame" fn game_db_game(
            database: DatabaseId,
            game: GameDbGameId
        ) -> String;
        /// Downloads Lichess's over-the-board broadcast games into the "Broadcast games" database
        /// (id `master`) month by month, each month checked against the archive's SHA-256 sums
        /// before it is read; a later call brings only the months the database lacks. `months`
        /// keeps to the archive's newest that many months. Progress arrives as `gamedb:progress`
        /// (`downloading`, then each month's import); `gameDbCancel` stops it and keeps the
        /// months already in.
        /// Adds the games of `pgn` (a game from the board, usually) to the database `into`, or a
        /// new one named `name`; answers the database and the last game's id. Refused for "Your
        /// games", which follows the games you play.
        #[writes(GameDb)]
        GameDbAddGames = "gameDbAddGames" fn game_db_add_games(
            pgn: PgnText;
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbSaved;
        /// Puts `pgn` in the place of the game `game`: the new game is added first and the old one
        /// removed after, so a failure never loses it.
        #[writes(GameDb)]
        GameDbReplaceGame = "gameDbReplaceGame" fn game_db_replace_game(
            database: DatabaseId,
            game: GameDbGameId,
            pgn: PgnText
        ) -> GameDbSaved;
        /// Removes from `database` the games `games` lists, or every game `search` (a search of
        /// this database) finds; answers how many. The opening tree and the position index are
        /// built again from the games left (`gamedb:progress`, `indexing`); a failure or a cancel
        /// leaves the database as it was.
        #[writes(GameDb)]
        GameDbDeleteGames = "gameDbDeleteGames" fn game_db_delete_games(
            database: DatabaseId;
            games: Option<GameDbGameIds>,
            search: Option<GameDbQuery>
        ) -> u64;
        #[writes(GameDb)]
        GameDbRestoreDeleted = "gameDbRestoreDeleted" fn game_db_restore_deleted(
            database: DatabaseId
        ) -> GameDbImported;
        /// Copies the games `games` lists, or that `search` finds, from `database` into the
        /// database `into`, or a new one named `name`, as an import adds them.
        #[writes(GameDb)]
        GameDbCopyGames = "gameDbCopyGames" fn game_db_copy_games(
            database: DatabaseId;
            games: Option<GameDbGameIds>,
            search: Option<GameDbQuery>,
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbImported;
        /// Writes the games `games` lists, or that `search` finds, from `database` as one PGN
        /// file at `path`; answers how many.
        GameDbExport = "gameDbExport" fn game_db_export(
            database: DatabaseId,
            path: PgnSavePath;
            games: Option<GameDbGameIds>,
            search: Option<GameDbQuery>
        ) -> u64;
        /// Merges the games `games` lists, or that `search` finds, from `database` into one
        /// chapter: the last of the study `study`, named `name` (the database's name when none),
        /// or the only one of a new study named `name`. Its moves are every game's from the first
        /// game's start, the most played move the main line at each branch and the others its
        /// variations, with the games' comments and NAGs and a comment naming each game where
        /// its line ends (`kchess_domain::tree::merge`). Games from another start or variant are
        /// left out, and those past 200 games or past what a chapter holds.
        #[writes(Studies)]
        GameDbMergeGames = "gameDbMergeGames" fn game_db_merge_games(
            database: DatabaseId;
            games: Option<GameDbGameIds>,
            search: Option<GameDbQuery>,
            study: Option<LibraryId>,
            name: Option<StudyName>
        ) -> GameDbMerged;
        /// The position `fen` through every game database (Your games aside): how its games
        /// ended, its main lines (the most played move after move) and its strongest games.
        #[assist(Lookups)]
        GameDbOpeningReport = "gameDbOpeningReport" fn game_db_opening_report(
            fen: Fen
        ) -> crate::types::GameDbOpeningReport;
        /// The player named `name` in `database`: their results and openings with each colour,
        /// their rating by month and their best wins.
        #[assist(Lookups)]
        GameDbPlayer = "gameDbPlayer" fn game_db_player(
            database: DatabaseId,
            name: PlayerName
        ) -> GameDbPlayerReport;
        /// Insights (`insights`) over the games of a player's database (`source` `player`), as
        /// if they were an account's: the player's results broken down, their accuracy and
        /// mistakes from the evals of the games Lichess analysed, their time use from the
        /// games' clocks, and their endgames and pawn structures. `filters` apply where the
        /// games tell; the report's `account` is the player's name.
        #[assist(Lookups)]
        GameDbInsights = "gameDbInsights" fn game_db_insights(
            database: DatabaseId,
            filters: crate::types::InsightsFilters
        ) -> InsightsReport;
        /// The event of game `game` of `database`, as it was played around that game's date:
        /// its standings and each player's results.
        #[assist(Lookups)]
        GameDbEvent = "gameDbEvent" fn game_db_event(
            database: DatabaseId,
            game: GameDbGameId
        ) -> crate::types::GameDbEventReport;
        /// How many games of `database` are copies of an earlier one: the same players, date,
        /// result, start and moves.
        GameDbDuplicates = "gameDbDuplicates" fn game_db_duplicates(database: DatabaseId) -> u64;
        /// Removes those copies, keeping the first of each game; answers how many went. The
        /// indexes are built again as `gameDbDeleteGames` builds them.
        #[writes(GameDb)]
        GameDbRemoveDuplicates = "gameDbRemoveDuplicates" fn game_db_remove_duplicates(
            database: DatabaseId
        ) -> u64;
        /// The names in `database` that are likely one player's spellings ("Carlsen, M" and
        /// "Carlsen, Magnus"), the groups with the most games first.
        GameDbNameGroups = "gameDbNameGroups" fn game_db_name_groups(
            database: DatabaseId
        ) -> Vec<GameDbNameGroup>;
        /// Gives the games of each of `names` in `database` the name `into`, which it must have;
        /// answers how many games changed.
        #[writes(GameDb)]
        GameDbMergeNames = "gameDbMergeNames" fn game_db_merge_names(
            database: DatabaseId,
            into: PlayerName,
            names: PlayerNames
        ) -> u64;
        /// The first move of the line `moves` from `fen` that no game of the game databases
        /// (Your games aside) played from its position, with the games that reached that position
        /// and what they played. The line's own game does not count: game `game` of `database`
        /// (where it was opened from), nor a game of `white` against `black` with its moves.
        #[assist(Lookups)]
        GameDbNovelty = "gameDbNovelty" fn game_db_novelty(
            fen: Fen,
            moves: Moves;
            white: Option<PlayerName>,
            black: Option<PlayerName>,
            database: Option<DatabaseId>,
            game: Option<GameDbGameId>
        ) -> crate::types::GameDbNovelty;
        /// Each of a repertoire's positions through every database but Your games: the games
        /// that went on from it, how each of the repertoire's moves there did, with its verdict
        /// for the side to move, and the most played others. One answer a step, in order.
        #[assist(Lookups)]
        GameDbRepertoire = "gameDbRepertoire" fn game_db_repertoire(
            steps: RepertoireSteps
        ) -> Vec<crate::types::GameDbRepertoireCheck>;
        /// A repertoire's positions, both sides', through your games in Your games where you
        /// had `color` (your Lichess and Chess.com names, and "You"): where each left it, by a
        /// move of yours it does not play or a reply of your opponent's it has no answer to,
        /// the most played first.
        #[assist(Lookups)]
        GameDbRepertoireGames = "gameDbRepertoireGames" fn game_db_repertoire_games(
            steps: RepertoireSteps,
            color: Side
        ) -> crate::types::GameDbRepertoireGames;
        /// A repertoire (`color`'s) through the games of a player's database (`source`
        /// `player`) where that player had the other side: each move they chose where the
        /// repertoire waits for theirs, those it has no answer to (`prepared` false) first, the
        /// most played first, with results for `color`.
        #[assist(Lookups)]
        GameDbRepertoirePlayer = "gameDbRepertoirePlayer" fn game_db_repertoire_player(
            steps: RepertoireSteps,
            color: Side,
            database: DatabaseId
        ) -> crate::types::GameDbRepertoireGames;
        /// The endgames of Your games with five pieces or fewer where your move gave away a
        /// win, or a draw, as the endgame tablebases on this computer have it, the newest first.
        #[assist(Lookups)]
        GameDbYourEndgames = "gameDbYourEndgames" fn game_db_your_endgames(
        ) -> crate::types::YourEndgames;
        /// A repertoire of `color` made from the games in `database` (Your games, or a player's
        /// from Player's games) where you, or that player, had it: from the standard start,
        /// the most played move at their turn and the other side's common replies at its turn.
        #[assist(Lookups)]
        GameDbRepertoireBuild = "gameDbRepertoireBuild" fn game_db_repertoire_build(
            color: Side,
            database: DatabaseId
        ) -> crate::types::GameDbRepertoireBuilt;
        #[writes(GameDb)]
        GameDbMasterInstall = "gameDbMasterInstall" fn game_db_master_install(;
            months: Option<MasterMonths>
        ) -> GameDbImported;
        /// Downloads TCEC's latest release of engine games (`github.com/TCEC-Chess/tcecgames`,
        /// CC BY-SA 3.0) into the engine games database (`tcec`), checked against the SHA-256
        /// GitHub gives it: every standard-chess competition game so far, replacing those of an
        /// older release. Nothing is downloaded when the database holds the latest release.
        /// Progress arrives as `gamedb:progress`; `gameDbCancel` stops it and leaves the database
        /// as it was.
        #[writes(GameDb)]
        GameDbTcecInstall = "gameDbTcecInstall" fn game_db_tcec_install() -> GameDbImported;
        /// Downloads a Lichess broadcast's games, one round's or every round's, into the database
        /// `into`, or a new one named `name`. Progress arrives as `gamedb:progress`
        /// (`downloading`, then the import); `gameDbCancel` stops it and leaves the database as it
        /// was.
        #[writes(GameDb)]
        GameDbBroadcastInstall = "gameDbBroadcastInstall" fn game_db_broadcast_install(
            scope: BroadcastScope,
            id: LichessId;
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbImported;
        /// Downloads the games of a Lichess arena or Swiss event into the database `into`, or a
        /// new one named `name`. Progress arrives as `gamedb:progress` (`downloading`, then the
        /// import); `gameDbCancel` stops it and leaves the database as it was.
        #[writes(GameDb)]
        GameDbTournamentInstall = "gameDbTournamentInstall" fn game_db_tournament_install(
            system: TournamentSystem,
            id: TournamentId;
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbImported;
        /// Downloads one player's games from Lichess or Chess.com into a database of their own,
        /// which the request names and keeps: a later call for the same player replaces its games
        /// with those the new request brings. Progress arrives as `gamedb:progress`
        /// (`downloading`, then the import); `gameDbCancel` stops it and leaves the database as
        /// it was.
        #[writes(GameDb)]
        GameDbPlayerInstall = "gameDbPlayerInstall" fn game_db_player_install(
            request: PlayerGames
        ) -> GameDbImported;
        /// Lichess's months of rated games, newest first (`database.lichess.org/standard`), and
        /// the months each database of strong Lichess games holds.
        GameDbLichessMonths = "gameDbLichessMonths" fn game_db_lichess_months() -> LichessArchive;
        /// How many bytes a month of Lichess's rated games downloads, when Lichess says.
        GameDbLichessSize = "gameDbLichessSize" fn game_db_lichess_size(
            month: LichessMonth
        ) -> Option<u64>;
        /// Downloads a month of Lichess's rated games and keeps its strong games (both players
        /// rated at least the request's floor; no bullet, no bots) in that floor's database
        /// (`lichess-<floor>`), checked against the archive's SHA-256 as it arrives. The month,
        /// some 30 GB, is read as it downloads and never saved. Progress arrives as
        /// `gamedb:progress` (`downloading`, its games counted); `gameDbCancel` stops it and
        /// leaves the database as it was.
        #[writes(GameDb)]
        GameDbLichessInstall = "gameDbLichessInstall" fn game_db_lichess_install(
            request: LichessGames
        ) -> GameDbImported;
    }

    /// Network usage and the user's themes.
    trait SystemApi {
        /// Data downloaded from Lichess per account, and what is stored locally.
        Usage = "usage" fn usage() -> UsageReport;
        /// The bytes free on the disk the profile is on, read now; none when the system does not
        /// say. A frontend asks before a download, to warn when it would fill the disk.
        FreeSpace = "freeSpace" fn free_space() -> Option<u64>;
        /// The bytes of every file in the profile's folder: its databases, downloads, logs,
        /// themes and working files, so what it takes in all is never less than shown.
        ProfileSize = "profileSize" fn profile_size() -> u64;
        /// The bytes the Electron app (2026.11.4 and before) left in the profile: Chromium's
        /// caches and web storage, which nothing reads now.
        LeftoverSize = "leftoverSize" fn leftover_size() -> u64;
        /// Removes what the Electron app left in the profile, and nothing of KChess's own.
        RemoveLeftovers = "removeLeftovers" fn remove_leftovers() -> ();
        #[writes(Usage)]
        ResetUsage = "resetUsage" fn reset_usage() -> ();
        #[writes(Accounts)]
        DeleteAllData = "deleteAllData" fn delete_all_data() -> ();
        /// The user's own app themes from the profile's themes folder, with a line per file that
        /// could not be used.
        CustomThemes = "customThemes" fn custom_themes() -> CustomThemeReport;
        Network = "network" fn network() -> crate::types::NetworkState;
    }
}
