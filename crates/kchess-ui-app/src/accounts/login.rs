//! Connecting a Lichess account, signing out and removing an account.

use futures::FutureExt as _;
use gpui_kit::{Context, Window};
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::Username;
use kchess_contracts::types::{AppData, RelationAction};

use super::{Accounts, hooks, say};
use crate::core::AppCore;
use crate::prefs::ViewPreference;

impl Accounts {
    /// `connect`: sign in on Lichess in the browser; a new account plays online and is synced.
    pub fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let known: Vec<String> = self
            .connected()
            .iter()
            .map(|name| name.to_lowercase())
            .collect();
        let sent = self.reads.edits();
        let connected = cx.global::<AppCore>().request(calls::ConnectLichess {});
        cx.spawn_in(window, async move |this, cx| {
            let result = connected.await;
            let connected = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.notify();
                let result = match result {
                    Ok(result) => result,
                    Err(cause) => {
                        say(window, cx, crate::loading::failure("accounts", &cause));
                        return false;
                    }
                };
                this.adopt_answer(sent, result.data, cx);
                this.check_logins(cx);
                let username = result.username;
                if known.contains(&username.to_lowercase()) {
                    // Lichess authorises whoever is signed in to the browser: the same account.
                    say(
                        window,
                        cx,
                        format!(
                            "@{username} was already connected, so its login was refreshed. To add another account, sign in to it on lichess.org first."
                        ),
                    );
                    return true;
                }
                this.set_active(&username, cx);
                say(window, cx, format!("Connected @{username}"));
                this.sync(Some(username), window, cx);
                true
            });
            // Once the accounts hold the new one: the online state reads them.
            if matches!(connected, Ok(true)) {
                cx.update(|_, cx| hooks(cx).connected.map(|connected| connected(cx)))
.ok();
            }
        })
        .detach();
    }

    /// `logout`: sign the online account out (every account when `all`).
    pub fn logout(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let account = self.active(cx);
        if !all && account.is_none() {
            return;
        }
        let core = cx.global::<AppCore>().clone();
        // One future type for either call.
        let call = if all {
            core.request(calls::LogoutAll {}).boxed_local()
        } else {
            core.request(calls::Logout {
                username: Username(account.unwrap_or_default()),
            })
            .boxed_local()
        };
        self.after_sign_out(call, None, window, cx);
    }

    /// `removeAccount`: disconnect one's own account (signing it out), or stop tracking another.
    pub fn remove(&mut self, username: String, window: &mut Window, cx: &mut Context<Self>) {
        let connected = self
            .connected()
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&username));
        let call = cx.global::<AppCore>().request(calls::RemoveAccount {
            username: Username(username.clone()),
        });
        let note = (!connected).then(|| {
            format!("@{username} removed. Their stored games were deleted from this device.")
        });
        // A friend leaves Following on Lichess too.
        if !connected {
            self.set_relation(
                username.clone(),
                RelationAction::Unfollow,
                window,
                cx,
                |_, _, _| {},
            );
        }
        self.after_sign_out(call, note, window, cx);
    }

    /// Take the answer in, forget the account's choices, and start the pages afresh
    /// so nothing kept for the account outlives it.
    fn after_sign_out(
        &mut self,
        call: impl std::future::Future<Output = Result<AppData, kchess_contracts::CoreError>> + 'static,
        note: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        cx.notify();
        let sent = self.reads.edits();
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                let data = match result {
                    Ok(data) => data,
                    Err(cause) => {
                        say(window, cx, crate::loading::failure("accounts", &cause));
                        cx.notify();
                        return;
                    }
                };
                this.adopt_answer(sent, data, cx);
                // The account chosen for play while it is still connected, else the first one:
                // removing a followed player once handed play to the first account.
                let active = this.active(cx).unwrap_or_default();
                crate::prefs::set(cx, ViewPreference::OnlineAccount(Some(active.clone())));
                if let Some(note) = note {
                    say(window, cx, note);
                    this.refresh(cx);
                    return;
                }
                if let Some(signed_out) = hooks(cx).signed_out {
                    signed_out(!active.is_empty(), cx);
                }
                crate::log::write(
                    Level::Info,
                    "accounts",
                    "signed out; starting the pages afresh",
                );
                this.refresh(cx);
                // After this update: the new pages read and refresh the accounts themselves.
                if let Some(restart) = hooks(cx).restart_pages {
                    window.defer(cx, restart);
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::testing::*;
    use crate::accounts::{AccountHooks, handle, set_active_account};
    use gpui_kit::AppContext as _;

    /// Connecting and syncing show at once that they run, before the core answers; the account
    /// that plays is the one the accounts hold.
    #[gpui_kit::test]
    fn actions_show_at_once_that_they_run(cx: &mut gpui_kit::TestAppContext) {
        let (_core, window) = accounts_holding(vec![account("player", true)], cx);
        cx.update_window(window, |_, window, cx| {
            let accounts = handle(cx);
            assert_eq!(accounts.read(cx).active(cx), Some("player".into()));
            accounts.update(cx, |this, cx| this.sync(None, window, cx));
            assert!(accounts.read(cx).syncing());
            accounts.update(cx, |this, cx| this.connect(window, cx));
            assert!(accounts.read(cx).busy);
        })
        .unwrap();
    }

    /// After signing out the pages forget the account, told whether one is left, and start
    /// afresh.
    #[gpui_kit::test]
    fn signing_out_starts_the_pages_afresh(cx: &mut gpui_kit::TestAppContext) {
        use std::sync::atomic::{AtomicU8, Ordering};
        static LEFT: AtomicU8 = AtomicU8::new(0);
        static RESTARTED: AtomicU8 = AtomicU8::new(0);
        let (_core, window) = accounts_holding(Vec::new(), cx);
        cx.update(|cx| {
            cx.set_global(AccountHooks {
                connected: None,
                signed_out: Some(|left, _| LEFT.store(if left { 2 } else { 1 }, Ordering::SeqCst)),
                restart_pages: Some(|_, _| {
                    RESTARTED.fetch_add(1, Ordering::SeqCst);
                }),
            })
        });
        let data = cx.update(|cx| cx.global::<AppCore>().request(calls::LoadData {}));
        let mut data = futures::executor::block_on(data).expect("the core's data");
        data.accounts = vec![account("still", true)];
        // The answer arrives after the call, as the core's does.
        let (answer, answered) = futures::channel::oneshot::channel();
        cx.update_window(window, |_, window, cx| {
            handle(cx).update(cx, |this, cx| {
                let call = async move { answered.await.expect("the answer") };
                this.after_sign_out(call, None, window, cx);
            });
        })
        .unwrap();
        let _ = answer.send(Ok(data));
        for _ in 0..500 {
            cx.run_until_parked();
            if RESTARTED.load(Ordering::SeqCst) != 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(LEFT.load(Ordering::SeqCst), 2, "an account is left");
        assert_eq!(RESTARTED.load(Ordering::SeqCst), 1);
    }

    /// Removing a followed player, or signing out an account that does not play, keeps the
    /// account chosen for online play: each one once handed play to the first account connected.
    #[gpui_kit::test]
    fn a_sign_out_that_leaves_the_chosen_account_keeps_it(cx: &mut gpui_kit::TestAppContext) {
        let both = vec![account("first", true), account("second", true)];
        let (_core, window) = accounts_holding(both.clone(), cx);
        let data = cx.update(|cx| {
            set_active_account("second", cx);
            let mut data = handle(cx).read(cx).data.clone().expect("the accounts");
            data.accounts = both;
            data
        });
        // The sign-out reads the accounts again, and the test core has none of its own: answered
        // before the check, that read left no account to play (`active` None, Linux CI, PR 600).
        // Held, the accounts are the ones the sign-out left.
        let _reread = cx.update(|cx| {
            cx.global::<AppCore>()
                .bridge
                .hold(<calls::LoadData as kchess_contracts::calls::CoreCall>::METHOD)
        });
        cx.update_window(window, |_, window, cx| {
            handle(cx).update(cx, |this, cx| {
                this.after_sign_out(async move { Ok(data) }, None, window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(handle(cx).read(cx).active(cx), Some("second".into()));
        });
    }
}
