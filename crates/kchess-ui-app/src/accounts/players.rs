//! The players followed: following, importing, clearing their data, game alerts, and
//! relations on Lichess.

use gpui_kit::component::WindowExt as _;
use gpui_kit::{App, Context, Window};
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::{FriendList, Username};
use kchess_contracts::types::{RelationAction, Reply};

use super::{Accounts, handle, say};
use crate::core::AppCore;

impl Accounts {
    /// `addAccount`: follow a player and download their games; `done` hears whether it worked.
    pub fn follow(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(bool, &mut Window, &mut App) + 'static,
    ) {
        let typed = name.trim().trim_start_matches('@').to_lowercase();
        self.busy = true;
        cx.notify();
        let sent = self.reads.edits();
        let added = cx.global::<AppCore>().request(calls::AddAccount {
            username: Username(name),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = added.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(data) => {
                        this.adopt_answer(sent, data, cx);
                        let username = this
                            .all()
                            .iter()
                            .map(|account| account.username.as_str())
                            .find(|username| username.to_lowercase() == typed)
                            .map(str::to_string);
                        // After this update: the caller reads the accounts again.
                        window.defer(cx, move |window, cx| done(true, window, cx));
                        // A connected account follows them on Lichess too.
                        if let Some(name) = username.clone().filter(|name| !this.is_connected(name))
                        {
                            this.set_relation(
                                name,
                                RelationAction::Follow,
                                window,
                                cx,
                                |_, _, _| {},
                            );
                        }
                        this.sync(username, window, cx);
                    }
                    Err(cause) => {
                        say(window, cx, crate::loading::failure("accounts", &cause));
                        window.defer(cx, move |window, cx| done(false, window, cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn is_connected(&self, username: &str) -> bool {
        self.connected()
            .iter()
            .any(|name| name.eq_ignore_ascii_case(username))
    }

    /// Follow, unfollow, block or unblock `username` on Lichess as the
    /// online account. Without one there is nothing to do; a login from before the permission is
    /// asked to reconnect. `done` hears whether Lichess took it.
    pub fn set_relation(
        &mut self,
        username: String,
        action: RelationAction,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(bool, &mut Window, &mut App) + 'static,
    ) {
        let Some(account) = self.active(cx) else {
            return;
        };
        let call = cx.global::<AppCore>().request(calls::SetRelation {
            account: Username(account.clone()),
            username: Username(username),
            action,
        });
        let action = action.as_str();
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |_, window, cx| {
                let took = match answer {
                    Ok(Reply::Done(took)) => took,
                    Ok(Reply::NeedsReconnect) => {
                        let note = gpui_kit::component::notification::Notification::warning(
                            format!("Connect @{account} again to {action} players on Lichess"),
                        )
                        .title("Lichess needs a new permission");
                        let reconnect = kchess_ui::widgets::action_notification(
                            note,
                            "relation-reconnect",
                            "Reconnect",
                            |window, cx| {
                                handle(cx).update(cx, |accounts, cx| accounts.connect(window, cx))
                            },
                        );
                        window.push_notification(reconnect, cx);
                        false
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "accounts",
                            &format!("Lichess {action} failed: {}", cause.message),
                        );
                        say(window, cx, cause.message);
                        false
                    }
                };
                window.defer(cx, move |window, cx| done(took, window, cx));
            })
            .ok();
        })
        .detach();
    }

    /// Free a followed player's games and profile, still following them.
    pub fn clear_data(&mut self, username: String, window: &mut Window, cx: &mut Context<Self>) {
        let sent = self.reads.edits();
        let cleared = cx.global::<AppCore>().request(calls::ClearAccountData {
            username: Username(username.clone()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = cleared.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(data) => {
                        this.answered(sent, data, cx);
                        this.refresh(cx);
                        say(
                            window,
                            cx,
                            format!("Cleared @{username}'s synced data. You still follow them; sync to download again."),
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

    /// Follow players without downloading their games.
    pub fn import(&mut self, names: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let count = names.len();
        self.busy = true;
        cx.notify();
        let sent = self.reads.edits();
        let added = cx.global::<AppCore>().request(calls::AddFriends {
            usernames: FriendList(names),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = added.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(data) => {
                        this.answered(sent, data, cx);
                        this.refresh(cx);
                        say(
                            window,
                            cx,
                            format!(
                                "Added {} to Following. Their games aren't downloaded until you sync them.",
                                kchess_ui::widgets::format_counted(count as f64, "player", "players")
                            ),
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

    /// Announce (`on`) or not the games the added player `username` starts.
    pub fn set_game_alerts(
        &mut self,
        username: String,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sent = self.reads.edits();
        let call = cx.global::<AppCore>().request(calls::SetGameAlerts {
            username: Username(username),
            on,
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(data) => this.answered(sent, data, cx),
                    Err(cause) => say(window, cx, crate::loading::failure("accounts", &cause)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::handle;
    use crate::accounts::testing::*;
    use gpui_kit::AppContext as _;
    use kchess_contracts::types::{Account, AppData};

    /// Following a player tells the page whether Lichess took it: without a Lichess login kept,
    /// the core refuses, and the page hears so.
    #[gpui_kit::test]
    fn a_refused_relation_is_heard(cx: &mut gpui_kit::TestAppContext) {
        use std::sync::atomic::{AtomicU8, Ordering};
        static HEARD: AtomicU8 = AtomicU8::new(0);
        let (_core, window) = accounts_holding(vec![account("player", true)], cx);
        cx.update_window(window, |_, window, cx| {
            handle(cx).update(cx, |this, cx| {
                this.set_relation(
                    "friend".into(),
                    RelationAction::Follow,
                    window,
                    cx,
                    |took, _, _| HEARD.store(if took { 2 } else { 1 }, Ordering::SeqCst),
                );
            });
        })
        .unwrap();
        for _ in 0..500 {
            cx.run_until_parked();
            if HEARD.load(Ordering::SeqCst) != 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(HEARD.load(Ordering::SeqCst), 1, "refused");
    }

    /// Run the app's and the core's work until `area` has logged more than `before` lines: the
    /// core answers on a runtime of its own, so this waits in real time, at most five seconds.
    /// Wait until the accounts' work has ended and more is logged under `area` than `before`.
    /// The log is the process's, which the tests running beside this one write to as well: a
    /// line of theirs once ended the wait while this action was still at work, so the work's
    /// end is waited for too (its refusal is logged as it ends).
    fn wait_for_log(cx: &mut gpui_kit::TestAppContext, what: &str, area: &str, before: usize) {
        for _ in 0..500 {
            cx.run_until_parked();
            let working = cx.update(|cx| handle(cx).read(cx).working());
            if !working && crate::tests::logged_in(area) > before {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let working = cx.update(|cx| handle(cx).read(cx).working());
        panic!(
            "{what}: still working: {working}; logged under [{area}]:\n{}",
            crate::tests::logged()
        );
    }

    /// Every action on a player says when the core refuses it, in the window and in the log:
    /// a refusal shown but not logged left Export diagnostics with nothing to go on.
    #[gpui_kit::test]
    fn a_refused_action_on_a_player_is_shown_and_logged(cx: &mut gpui_kit::TestAppContext) {
        let (_core, window) = accounts_holding(vec![account("player", true)], cx);
        // A name no Lichess or Chess.com account can have: the core refuses it before asking.
        let invalid = || "no such name!".to_string();
        type Action = fn(String, &mut Accounts, &mut Window, &mut gpui_kit::Context<Accounts>);
        let actions: [(&str, Action); 6] = [
            ("follow", |name, this, window, cx| {
                this.follow(name, window, cx, |_, _, _| {})
            }),
            ("add a Chess.com player", |name, this, window, cx| {
                this.add_chesscom(name, window, cx, |_, _, _| {})
            }),
            ("sync a Chess.com player", |name, this, window, cx| {
                this.sync_chesscom(Some(name), window, cx)
            }),
            ("remove a Chess.com player", |name, this, window, cx| {
                this.remove_chesscom(name, window, cx)
            }),
            ("clear a player's data", |name, this, window, cx| {
                this.clear_data(name, window, cx)
            }),
            ("import players", |name, this, window, cx| {
                this.import(vec![name], window, cx)
            }),
        ];
        for (what, action) in actions {
            let before = crate::tests::logged_in("accounts");
            cx.update_window(window, |_, window, cx| {
                handle(cx).update(cx, |this, cx| action(invalid(), this, window, cx));
            })
            .unwrap();
            wait_for_log(cx, what, "accounts", before);
        }
    }

    /// Game alerts turned on then off for a player, the second write answered first: the first
    /// write's answer, arriving last, does not turn them back on; the accounts are read again.
    #[gpui_kit::test]
    fn an_earlier_alert_writes_answer_does_not_replace_a_later_ones(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        let settings = kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core;
        let profile = std::sync::Arc::new(std::sync::Mutex::new(AppData {
            settings,
            accounts: vec![Account {
                username: "dana".into(),
                connected: false,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: false,
            }],
            game_count: 0,
        }));
        script.on::<calls::SetGameAlerts>({
            let profile = profile.clone();
            move |call| {
                let mut profile = profile.lock().expect("the profile");
                profile.accounts[0].game_alerts = call.on;
                Ok(profile.clone())
            }
        });
        script.on::<calls::LoadData>({
            let profile = profile.clone();
            move |_| Ok(profile.lock().expect("the profile").clone())
        });
        let (accounts, window) = with_player(cx);
        let held = script.hold::<calls::SetGameAlerts>();
        for on in [true, false] {
            act(&accounts, window, cx, |accounts, window, cx| {
                accounts.set_game_alerts("dana".into(), on, window, cx)
            });
        }
        cx.run_until_parked();
        held.release_one(1);
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        accounts.read_with(cx, |accounts, _| {
            let alerts: Vec<bool> = accounts
                .all()
                .iter()
                .map(|account| account.game_alerts)
                .collect();
            assert_eq!(alerts, [false]);
        });
    }
}
