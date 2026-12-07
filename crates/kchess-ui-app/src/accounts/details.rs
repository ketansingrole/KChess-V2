//! The login checks, and what Lichess says of each connected account: its email and kid mode.

use gpui_kit::{App, Context, Window};
use kchess_contracts::calls;
use kchess_contracts::check::Username;
use kchess_contracts::types::{LichessPreferences, Reply};

use super::{AccountDetails, Accounts, say};
use crate::core::AppCore;
use crate::loading::Turn;
use crate::log::ResultExt as _;

/// A read's answer when Lichess gave one; a failure is logged.
fn done<T>(answer: Result<Reply<T>, kchess_contracts::CoreError>) -> Option<T> {
    match answer.warn_on_err()? {
        Reply::Done(value) => Some(value),
        Reply::NeedsReconnect => None,
    }
}

impl Accounts {
    /// Whether `username`'s login lacks a permission KChess asks for now.
    pub fn needs_reconnect(&self, username: &str) -> bool {
        self.login_checks
            .iter()
            .any(|check| check.username.eq_ignore_ascii_case(username))
    }

    /// Asks Lichess which connected logins lack a permission (`loginChecks`). A failure keeps
    /// what was known and is logged: each feature still asks to reconnect when refused.
    #[doc(hidden)]
    pub fn check_logins(&mut self, cx: &mut Context<Self>) {
        let turn = self.login_reads.start();
        self.read_details(turn, cx);
        let checks = cx.global::<AppCore>().request(calls::LoginChecks {});
        cx.spawn(async move |this, cx| {
            let Some(checks) = checks.await.warn_on_err() else {
                return;
            };
            this.update(cx, |this, cx| {
                if !this.login_reads.is_current(turn) {
                    return;
                }
                this.login_checks = checks;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What Lichess last said of `username` itself.
    pub fn details(&self, username: &str) -> AccountDetails {
        self.details
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(username))
            .map(|(_, details)| details.clone())
            .unwrap_or_default()
    }

    /// Whether the account that plays online is in kid mode on Lichess: KChess then hides chat,
    /// messages and notes, as Lichess does.
    pub fn kid_mode(&self, cx: &App) -> bool {
        self.active(cx)
            .is_some_and(|account| self.details(&account).kid == Some(true))
    }

    /// The latest kid mode write sent for `username`: a later one makes answers about the mode
    /// asked before it out of date.
    fn kid_write(&self, username: &str) -> Turn {
        self.kid_writes
            .get(&username.to_lowercase())
            .copied()
            .unwrap_or_default()
            .current()
    }

    /// Reads each connected account's email address and kid mode. A failure or a login without
    /// the permission leaves it unknown and is logged. Only while `turn` is the latest check; the
    /// kid mode only while no write to it was sent since, which says what it is.
    fn read_details(&mut self, turn: Turn, cx: &mut Context<Self>) {
        self.details_asked.clear();
        let connected = self.connected();
        self.read_details_of(connected, turn, cx);
    }

    /// Reads the details of the connected accounts not asked about since the last login check,
    /// as part of that check.
    pub(super) fn read_new_details(&mut self, cx: &mut Context<Self>) {
        let new: Vec<String> = self
            .connected()
            .into_iter()
            .filter(|name| !self.details_asked.contains(&name.to_lowercase()))
            .collect();
        if !new.is_empty() {
            let turn = self.login_reads.current();
            self.read_details_of(new, turn, cx);
        }
    }

    /// `read_details` for `usernames`.
    fn read_details_of(&mut self, usernames: Vec<String>, turn: Turn, cx: &mut Context<Self>) {
        for username in usernames {
            self.details_asked.insert(username.to_lowercase());
            let kid_write = self.kid_write(&username);
            let core = cx.global::<AppCore>();
            let email = core.request(calls::AccountEmail {
                account: Username(username.clone()),
            });
            let kid = core.request(calls::AccountKid {
                account: Username(username.clone()),
            });
            cx.spawn(async move |this, cx| {
                let (email, kid) = futures::join!(email, kid);
                let mut details = AccountDetails {
                    email: done(email).filter(|email: &String| !email.is_empty()),
                    kid: done(kid),
                };
                this.update(cx, |this, cx| {
                    if this.login_reads.is_current(turn) {
                        if this.kid_write(&username) != kid_write {
                            details.kid = this.details(&username).kid;
                        }
                        this.details.insert(username, details);
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Reads `username`'s Lichess preferences and hands them to `read`; asks to reconnect when
    /// the login lacks the permission.
    pub fn read_lichess_settings(
        &mut self,
        username: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        read: impl FnOnce(LichessPreferences, &mut Window, &mut App) + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let prefs = cx.global::<AppCore>().request(calls::AccountPreferences {
            account: Username(username.clone()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = prefs.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.notify();
                match answer {
                    Ok(Reply::Done(prefs)) => read(prefs, window, cx),
                    Ok(Reply::NeedsReconnect) => say(
                        window,
                        cx,
                        format!("Connect @{username} again to allow reading its settings"),
                    ),
                    Err(error) => say(window, cx, crate::loading::failure("accounts", &error)),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Turns `username`'s kid mode on Lichess on or off.
    pub fn set_kid(
        &mut self,
        username: String,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = username.to_lowercase();
        let write = self.kid_writes.entry(key.clone()).or_default().start();
        let set = cx.global::<AppCore>().request(calls::SetAccountKid {
            account: Username(username.clone()),
            on,
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = set.await;
            this.update_in(cx, |this, window, cx| {
                match answer {
                    // A later write's answer says what the mode is now.
                    Ok(Reply::Done(_)) if this.kid_write(&key) != write => {}
                    Ok(Reply::Done(_)) => {
                        this.details.entry(username).or_default().kid = Some(on);
                    }
                    Ok(Reply::NeedsReconnect) => say(
                        window,
                        cx,
                        format!("Connect @{username} again to allow kid mode"),
                    ),
                    Err(error) => say(window, cx, crate::loading::failure("accounts", &error)),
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
    use crate::accounts::testing::*;
    use crate::accounts::{handle, init};

    /// Two checks of the logins answered the other way round (the one at start asks Lichess
    /// as the one after connecting again does): the later check's answer shows, and the earlier
    /// one's, arriving after it, does not say the login connected again still lacks a permission.
    #[gpui_kit::test]
    fn an_earlier_login_check_does_not_replace_a_later_one(cx: &mut gpui_kit::TestAppContext) {
        use kchess_contracts::types::LoginCheck;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        let asked = AtomicUsize::new(0);
        script.on::<calls::LoginChecks>(move |_| {
            Ok(match asked.fetch_add(1, Ordering::SeqCst) {
                0 => vec![LoginCheck {
                    username: "player".into(),
                    missing: vec!["board:play".into()],
                }],
                _ => Vec::new(),
            })
        });
        let held = script.hold::<calls::LoginChecks>();
        cx.update(init);
        cx.run_until_parked();
        cx.update(|cx| handle(cx).update(cx, |this, cx| this.check_logins(cx)));
        cx.run_until_parked();
        assert_eq!(held.held(), 2);
        held.release_one(1);
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(handle(cx).read(cx).login_checks, []));
    }

    /// Kid mode turned on while the details read at start is still out: that read, asked
    /// before the write and answered after it, does not put the mode back off.
    #[gpui_kit::test]
    fn a_details_read_from_before_a_kid_write_keeps_the_write(cx: &mut gpui_kit::TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        script
            .answer::<calls::AccountEmail>(Reply::Done("player@example.org".into()))
            .answer::<calls::AccountKid>(Reply::Done(false))
            .answer::<calls::SetAccountKid>(Reply::Done(true))
            .answer::<calls::LoginChecks>(Vec::new());
        let (accounts, window) = with_player(cx);
        let held = script.hold::<calls::AccountKid>();
        accounts.update(cx, |accounts, cx| accounts.check_logins(cx));
        act(&accounts, window, cx, |accounts, window, cx| {
            accounts.set_kid("Player".into(), true, window, cx)
        });
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        accounts.read_with(cx, |accounts, _| {
            let details = accounts.details("player");
            assert_eq!(details.kid, Some(true));
            assert_eq!(details.email.as_deref(), Some("player@example.org"));
        });
    }

    /// Kid mode turned on then off, the second write answered first: the mode stays off.
    #[gpui_kit::test]
    fn an_earlier_kid_writes_answer_does_not_replace_a_later_ones(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        script.answer::<calls::SetAccountKid>(Reply::Done(true));
        let (accounts, window) = with_player(cx);
        let held = script.hold::<calls::SetAccountKid>();
        for on in [true, false] {
            act(&accounts, window, cx, |accounts, window, cx| {
                accounts.set_kid("Player".into(), on, window, cx)
            });
        }
        cx.run_until_parked();
        held.release_one(1);
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        accounts.read_with(cx, |accounts, _| {
            assert_eq!(accounts.details("player").kid, Some(false));
        });
    }
}
