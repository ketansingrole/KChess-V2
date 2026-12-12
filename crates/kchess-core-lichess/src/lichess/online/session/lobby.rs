use kchess_contracts::CoreEvent;
use kchess_contracts::error::CoreError;
use kchess_contracts::types::{LobbyState, OnlinePhase};
use kchess_domain::online_game::server::ServerEvent;
use kchess_readers::lichess::events::EventKind;
use serde_json::Value;

use crate::host::Level;
use crate::lichess::online::state::OnlineSession;

impl OnlineSession {
    pub fn stay_connected(&self, account: &str) {
        self.st().lobby_account = account.to_string();
        self.start_lobby();
    }

    pub(super) fn start_lobby(&self) {
        self.reopen_lobby();
        self.sync_streams();
    }

    pub(super) fn lobby_state(
        &self,
        account: &str,
        phase: OnlinePhase,
        message: Option<&kchess_contracts::said::Said>,
    ) {
        self.emit(CoreEvent::OnlineLobby(LobbyState {
            account: account.to_string(),
            phase,
            message: message.cloned(),
        }));
    }

    pub(super) fn on_lobby_event(&self, account: &str, event: &Value) {
        if EventKind::of(event).is_some_and(EventKind::is_challenge) {
            self.on_challenge(account, event);
            return;
        }
        match ServerEvent::read(event) {
            ServerEvent::GameStart { game } => {
                let game = game.unwrap_or_default();
                let game_id = game.game_id.clone().unwrap_or_default();
                self.challenge_became_game(&game_id);
                if game.correspondence() || !game.board_compatible() {
                    if !game.board_compatible() {
                        self.started_elsewhere(&game_id, game.correspondence());
                    }
                    self.ongoing_changed();
                    return;
                }
                self.started_elsewhere(&game_id, false);
                let this = self.clone();
                let account = account.to_string();
                crate::tasks::spawn(async move {
                    let attached = crate::tasks::caught(this.attach(&account, &game_id))
                        .await
                        .unwrap_or_else(|_| {
                            Err(CoreError::new(
                                kchess_contracts::said::THE_GAME_COULD_NOT_BE_OPENED,
                            ))
                        });
                    if let Err(cause) = attached {
                        this.log(
                            Level::Warn,
                            format!("Could not open game: {account} {game_id} {}", cause.message),
                        );
                        this.report(&cause, None);
                        this.ongoing_changed();
                    }
                });
            }
            ServerEvent::GameFinish { game } => {
                let game_id = game.and_then(|game| game.game_id).unwrap_or_default();
                self.finished_elsewhere(&game_id);
                self.ongoing_changed();
            }
            _ => {}
        }
    }
}
