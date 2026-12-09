//! The default preferences, as data.

use crate::types::{
    Appearance, CloseAction, CoordinateMode, CoreSettings, EngineLevel, FrontendPreferences,
    PieceAnimation, PromotionMode, ReviewAuto, Settings,
};
use kchess_domain::training::engine_levels;

/// Minutes between correspondence-game polls.
const DEFAULT_CORRESPONDENCE_POLL_MINUTES: f64 = 5.0;
/// Default sound volume (0.0–1.0).
const DEFAULT_SOUND_VOLUME: f64 = 0.7;

/// The engine levels in `Settings`, from the domain's training data.
fn default_engine_levels() -> Result<Vec<EngineLevel>, String> {
    engine_levels::default_levels()
        .iter()
        .map(|level| {
            serde_json::from_value(serde_json::Value::String(level.clone()))
                .map_err(|cause| format!("the bundled engine levels are not known levels: {cause}"))
        })
        .collect()
}

/// The default preferences. The engine levels are the domain's data (`training` data).
pub fn default_settings() -> Result<Settings, String> {
    let engine_levels = default_engine_levels()?;
    Ok(Settings {
        core: CoreSettings {
            engine_path: String::new(),
            voice_history: true,
            engine_levels,
            review_auto: ReviewAuto::Recent,
            review_on_battery: false,
            receive_challenges: true,
            online_chat: true,
            correspondence_poll: DEFAULT_CORRESPONDENCE_POLL_MINUTES,
            cloud_eval: false,
        },
        frontend: FrontendPreferences {
            appearance: Appearance::System,
            board_theme: "brown".into(),
            light_theme: "kchess".into(),
            dark_theme: "kchess".into(),
            piece_set: "cburnett".into(),
            piece_animation: PieceAnimation::Normal,
            coordinates: CoordinateMode::Inside,
            sound_enabled: true,
            sound_volume: DEFAULT_SOUND_VOLUME,
            premove: true,
            // As on Lichess: a premove cannot stop to ask, so it becomes a queen; a move made on
            // your turn still asks.
            promotion: PromotionMode::Premove,
            show_legal_moves: true,
            notifications_enabled: true,
            notify_active: false,
            notify_background: true,
            notify_opponent_move: true,
            notify_low_time: true,
            notify_game_events: true,
            notify_computer_move: true,
            notify_sound: false,
            voice_push_to_talk: false,
            voice_confirm_moves: true,
            update_auto_check: true,
            update_auto_download: true,
            update_install_on_quit: true,
            notify_challenges: true,
            notify_following: true,
            zen_mode: false,
            blindfold: false,
            show_opening_name: true,
            swipe_navigation: true,
            swipe_indicator: true,
            puzzle_auto_next: false,
            confirm_correspondence: true,
            figurine_notation: false,
            open_at_login: false,
            close_action: CloseAction::Default,
            show_tray_icon: true,
            update_show_notes: true,
            highlight_moves: true,
            premove_queue: false,
            reduce_motion: false,
            confirm_every_move: false,
        },
    })
}
