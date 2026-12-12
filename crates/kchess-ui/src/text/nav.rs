use super::{Argument, Message, arguments, format};

labels! {
    STOCKFISH_ISNT_SET_UP = "nav-stockfish-isnt-set-up";
    DOWNLOAD_STOCKFISH = "nav-download-stockfish";
    CHOOSE_ENGINE = "nav-choose-engine";
    INTERFACE = "nav-interface";
    ANALYSIS = "nav-analysis";
    SYSTEM = "nav-system";
    APPEARANCE = "nav-appearance";
    THEMES = "nav-themes";
    SOUND = "nav-sound";
    NOTIFICATIONS = "nav-notifications";
    GAMEPLAY = "nav-gameplay";
    GESTURES = "nav-gestures";
    VOICE_INPUT = "nav-voice-input";
    CHESS_ENGINE = "nav-chess-engine";
    CLOUD_EVALUATION = "nav-cloud-evaluation";
    ACCOUNTS = "nav-accounts";
    ONLINE_PLAY = "nav-online-play";
    STORAGE = "nav-storage";
    UPDATES = "nav-updates";
    AI = "nav-ai";
}

messages! {
    fn download_it_or_choose_an_engine(to: impl Argument) = "nav-download-it-or-choose-an-engine";
}
