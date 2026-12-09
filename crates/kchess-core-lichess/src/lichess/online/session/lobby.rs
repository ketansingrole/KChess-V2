//! The online session's idle event stream.

use kchess_contracts::CoreEvent;
use kchess_domain::online_game::server::ServerEvent;
use kchess_readers::lichess::events::EventKind;
use std::sync::Arc;

use kchess_contracts::types::{LobbyState, OnlinePhase};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::host::Level;
use crate::lichess::client::Auth;
use kchess_contracts::error::CoreError;

use crate::lichess::online::requests::{Emitter, Listen, Quiet};
use crate::lichess::online::state::{Lane, OnlineSession};

impl OnlineSession {
    /* ── The idle event stream ─────────────────────────────────────────── */

    /// Keep `account`'s event stream open while nothing else is (empty: stop).
    pub fn stay_connected(&self, account: &str) {
        self.st().lobby_account = account.to_string();
        if account.is_empty() {
            self.stop_lobby();
        } else {
            self.start_lobby();
        }
    }

    pub(super) fn stop_lobby(&self) {
        let stopped = self.st().lobby.take();
        if let Some((_, token)) = stopped {
            token.cancel();
        }
        // Its account is watched again.
        self.sync_watchers();
    }

    pub(super) fn start_lobby(&self) {
        let started = {
            let mut st = self.st();
            let account = st.lobby_account.clone();
            let running = st
                .lobby
                .as_ref()
                .is_some_and(|(running, token)| *running == account && !token.is_cancelled());
            if account.is_empty() || st.controller.is_some() || running {
                None
            } else {
                if let Some((_, token)) = st.lobby.take() {
                    token.cancel();
                }
                let token = CancellationToken::new();
                st.lobby = Some((account.clone(), token.clone()));
                Some((account, token))
            }
        };
        // The lobby's account stops being watched before its stream opens, and the account a
        // stream stopped covering is watched again.
        self.sync_watchers();
        let Some((account, cancel)) = started else {
            return;
        };
        let this = self.clone();
        crate::tasks::spawn(async move {
            this.lobby_task(account, cancel.clone()).await;
            // A stream that ended on its own (no login, refused, gave up) no longer counts as
            // running, so the next `stay_connected` opens a new one.
            cancel.cancel();
        });
    }

    async fn lobby_task(&self, account: String, cancel: CancellationToken) {
        let auth = self.login(&account).await;
        if cancel.is_cancelled() {
            return;
        }
        let Ok(Some(auth)) = auth else {
            self.lobby_state(
                &account,
                OnlinePhase::AuthRequired,
                Some("Its Lichess login is unavailable. Reconnect it in Settings › Accounts."),
            );
            return;
        };
        self.run_lobby(account, auth, cancel).await;
    }

    fn lobby_state(&self, account: &str, phase: OnlinePhase, message: Option<&str>) {
        self.emit(CoreEvent::OnlineLobby(LobbyState {
            account: account.to_string(),
            phase,
            message: message.map(str::to_string),
        }));
    }

    async fn run_lobby(&self, account: String, auth: Auth, cancel: CancellationToken) {
        let quiet_account = account.clone();
        let this_for_quiet = self.clone();
        let quiet: Quiet = Arc::new(move |phase, message| {
            this_for_quiet.lobby_state(&quiet_account, phase, message);
        });
        let options = Listen {
            lane: Lane::Events,
            reconnect: true,
            finished: None,
            quiet: Some(quiet),
            session: 0,
            account: account.clone(),
            game_id: String::new(),
            refused: None,
            challenges: Some(auth.clone()),
        };
        let this = self.clone();
        let (for_account, cancel_for_emit) = (account.clone(), cancel.clone());
        let emit: Emitter = Arc::new(move |event: Value| {
            if cancel_for_emit.is_cancelled() {
                return;
            }
            if EventKind::of(&event).is_some_and(EventKind::is_challenge) {
                this.on_challenge(&for_account, &event);
                return;
            }
            match ServerEvent::read(&event) {
                ServerEvent::GameStart { game } => {
                    let game = game.unwrap_or_default();
                    let game_id = game.game_id.clone().unwrap_or_default();
                    this.challenge_became_game(&game_id);
                    if game.correspondence() || !game.board_compatible() {
                        if !game.board_compatible() {
                            this.started_elsewhere(&game_id, game.correspondence());
                        }
                        this.ongoing_changed();
                        return;
                    }
                    // Help is locked as the game starts, not once the board has read the
                    // account's login (a keychain prompt can take a while, or fail): until
                    // the board has it, it is a game played elsewhere.
                    this.started_elsewhere(&game_id, false);
                    let this = this.clone();
                    let account = for_account.clone();
                    crate::tasks::spawn(async move {
                        let attached = crate::tasks::caught(this.attach(&account, &game_id))
                            .await
                            .unwrap_or_else(|_| {
                                Err(CoreError::new("The game could not be opened."))
                            });
                        if let Err(cause) = attached {
                            this.log(
                                Level::Warn,
                                format!(
                                    "Could not open game: {account} {game_id} {}",
                                    cause.message
                                ),
                            );
                            this.report(&cause, None);
                            // Not on the board: a check finds whether it is still played.
                            this.ongoing_changed();
                        }
                    });
                }
                ServerEvent::GameFinish { game } => {
                    let game_id = game.and_then(|game| game.game_id).unwrap_or_default();
                    this.finished_elsewhere(&game_id);
                    this.ongoing_changed();
                }
                _ => {}
            }
        });
        let request = Self::events_request(&auth);
        self.listen(request, cancel, emit, options).await;
    }
}
