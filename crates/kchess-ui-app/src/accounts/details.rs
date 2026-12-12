use gpui_kit::{App, Context, Window};
use kchess_contracts::calls;
use kchess_contracts::check::Username;
use kchess_contracts::types::{LichessPreferences, Reply};
use kchess_ui::text;

use super::{AccountDetails, Accounts, say};
use crate::core::AppCore;
use crate::loading::{Epoch, Turn};
use crate::log::ResultExt as _;

fn done<T>(answer: Result<Reply<T>, kchess_contracts::CoreError>) -> Option<T> {
    answer.warn_on_err()?.done()
}

impl Accounts {
    pub fn needs_reconnect(&self, username: &str) -> bool {
        self.login_checks
            .iter()
            .any(|check| check.username.eq_ignore_ascii_case(username))
    }

    #[doc(hidden)]
    pub fn check_logins(&mut self, cx: &mut Context<Self>) {
        let turn = self.login_reads.start();
        self.read_details(turn, cx);
        let checks = cx.global::<AppCore>().lookup(calls::LoginChecks {});
        let task = cx.spawn(async move |this, cx| {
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
        });
        self.login_reads.hold(task);
    }

    pub fn details(&self, username: &str) -> AccountDetails {
        self.details
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(username))
            .map(|(_, details)| details.clone())
            .unwrap_or_default()
    }

    pub fn kid_mode(&self, cx: &App) -> bool {
        self.active(cx)
            .is_some_and(|account| self.details(&account).kid == Some(true))
    }

    fn kid_write(&self, username: &str) -> Turn {
        self.kid_writes
            .get(&username.to_lowercase())
            .map_or_else(|| Epoch::default().current(), Epoch::current)
    }

    fn read_details(&mut self, turn: Turn, cx: &mut Context<Self>) {
        self.details_asked.clear();
        let connected = self.connected();
        self.read_details_of(connected, turn, cx);
    }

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

    fn read_details_of(&mut self, usernames: Vec<String>, turn: Turn, cx: &mut Context<Self>) {
        for username in usernames {
            self.details_asked.insert(username.to_lowercase());
            let kid_write = self.kid_write(&username);
            let kid = cx.global::<AppCore>().lookup(calls::build(|| {
                Ok(calls::AccountKid {
                    account: Username::new(username.clone())?,
                })
            }));
            let task = cx.spawn(async move |this, cx| {
                let mut details = AccountDetails {
                    kid: done(kid.await),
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
            });
            self.login_reads.hold(task);
        }
    }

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
        let prefs = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AccountPreferences {
                account: Username::new(username.clone())?,
            })
        }));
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
                        text::services::connect_again_to_allow_reading_its(&username),
                    ),
                    Err(error) => say(window, cx, crate::loading::failure("accounts", &error)),
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn set_kid(
        &mut self,
        username: String,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = username.to_lowercase();
        let write = self.kid_writes.entry(key.clone()).or_default().start();
        let set = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::SetAccountKid {
                account: Username::new(username.clone())?,
                on,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let answer = set.await;
            this.update_in(cx, |this, window, cx| {
                match answer {
                    Ok(Reply::Done(_)) if this.kid_write(&key) != write => {}
                    Ok(Reply::Done(_)) => {
                        this.details.entry(username).or_default().kid = Some(on);
                    }
                    Ok(Reply::NeedsReconnect) => say(
                        window,
                        cx,
                        text::services::connect_again_to_allow_kid_mode(&username),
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

    #[gpui_kit::test]
    fn a_details_read_from_before_a_kid_write_keeps_the_write(cx: &mut gpui_kit::TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        script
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
        });
    }
}
