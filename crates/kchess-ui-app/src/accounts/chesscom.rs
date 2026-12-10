//! The Chess.com players whose games are synced.

use gpui_kit::{App, Context, Window};
use kchess_contracts::calls;
use kchess_contracts::check::ChesscomUsername;
use kchess_ui::text;

use super::{Accounts, say};
use crate::core::AppCore;
use crate::log::ResultExt as _;

impl Accounts {
    /// `addChesscomAccount`: sync a Chess.com player's games; `done` hears whether the player was
    /// added (they stay added when only their games could not be read yet).
    pub fn add_chesscom(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(bool, &mut Window, &mut App) + 'static,
    ) {
        self.syncs += 1;
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let added = core.request(calls::build(|| {
            Ok(calls::AddChesscomAccount {
                username: ChesscomUsername::new(name.trim().to_string())?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = added.await;
            let players = core.request(calls::ChesscomAccounts {}).await;
            let Ok(usage_read) = this.update(cx, |this, _| this.usage_reads.start()) else {
                return;
            };
            let usage = core.request(calls::Usage {}).await;
            this.update_in(cx, |this, window, cx| {
                this.syncs -= 1;
                this.adopt_usage(usage_read, usage);
                let before = this.chesscom().len();
                if let Some(players) = players.warn_on_err() {
                    this.chesscom = players;
                }
                let added = this.chesscom().len() > before;
                if let Err(cause) = result {
                    say(window, cx, crate::loading::failure("accounts", &cause));
                }
                // The game count (`loadData`) changed with the games synced.
                this.refresh(cx);
                window.defer(cx, move |window, cx| done(added, window, cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `syncChesscomGames`: download one Chess.com player's new games (every player's when `None`).
    pub fn sync_chesscom(
        &mut self,
        username: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.syncs += 1;
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let synced = core.request(calls::build(|| {
            Ok(calls::SyncChesscomGames {
                username: username.map(ChesscomUsername::new).transpose()?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = synced.await;
            let Ok(usage_read) = this.update(cx, |this, _| this.usage_reads.start()) else {
                return;
            };
            let usage = core.request(calls::Usage {}).await;
            this.update_in(cx, |this, window, cx| {
                this.syncs -= 1;
                this.adopt_usage(usage_read, usage);
                match result {
                    Ok(players) => {
                        this.chesscom = players;
                        say(window, cx, text::services::CHESS_COM_GAMES_SYNCED);
                    }
                    Err(cause) => say(window, cx, crate::loading::failure("accounts", &cause)),
                }
                this.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `removeChesscomAccount`: stop syncing a Chess.com player and delete their games here.
    pub fn remove_chesscom(
        &mut self,
        username: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let removed = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::RemoveChesscomAccount {
                username: ChesscomUsername::new(username.clone())?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = removed.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(players) => {
                        this.chesscom = players;
                        this.refresh(cx);
                        say(
                            window,
                            cx,
                            text::services::removed_their_chess_com_games_were(&username),
                        );
                    }
                    Err(cause) => say(window, cx, crate::loading::failure("accounts", &cause)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
