//! The Lichess accounts: who is connected,
//! which account plays online, connecting, syncing, logging out and removing, and what each
//! account downloaded and keeps; and the Chess.com players whose games are synced. Pages read it; the sidebar's account menu and Settings → My
//! accounts act on it.

use std::collections::HashMap;

use crate::log::ResultExt as _;
use crate::prefs::ViewPreference;
use futures::FutureExt as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::select::SelectState;
use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Window};
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::{ChesscomUsername, FriendList, Username};
use kchess_contracts::types::{
    Account, AppData, ChesscomAccount, LichessPreferences, LoginCheck, ProfileArea, RelationAction,
    Reply, UsageReport,
};
use kchess_domain::records::accounts::{ListedAccount, connected_account_index};
use kchess_ui::widgets::Choice;

use crate::core::{Answer, AppCore, Edits, Reads};
use crate::loading::{Epoch, Turn};

pub struct Accounts {
    /// `loadData`'s answer: the accounts and their sync state; `None` until it is read.
    pub data: Option<AppData>,
    /// `usage`: bytes downloaded per account, and what each keeps (`UsageReport`).
    pub usage: UsageReport,
    /// `chesscomAccounts`: the Chess.com players synced, with when each last synced.
    pub chesscom: Vec<ChesscomAccount>,
    /// `loginChecks`: the connected accounts whose login lacks a permission KChess asks for now.
    /// Read once at start and after each connect, since it asks Lichess.
    pub login_checks: Vec<LoginCheck>,
    /// Each connected account's email address and kid mode, as Lichess last answered: read with
    /// the login checks, so a login without the permission leaves them unknown.
    details: HashMap<String, AccountDetails>,
    /// The connected accounts, in lower case, whose details were asked for since the last login
    /// check: one known only once the accounts are read (at start, before the first read had
    /// answered) is asked for then. The check at start found no account yet, so no account's kid
    /// mode or email was ever read until another was connected.
    details_asked: std::collections::HashSet<String>,
    /// An account action runs: connecting, following, importing, signing out or removing.
    pub busy: bool,
    /// Game syncs running. They take minutes on a big account and run beside the actions: the
    /// core joins a second sync of the same account to the running one.
    syncs: usize,
    reads: Reads,
    /// The `usage` reads, a sync's among them, which reads it as it ends outside `reads`: the
    /// core answers each on its own threads, so only the latest one's answer is shown. A sync's
    /// read arriving after a later one (another window's sync, Sync all's Chess.com one) showed
    /// less downloaded than the account had.
    usage_reads: Epoch,
    /// The `loginChecks` reads and the details read with them: each asks Lichess, so the one at
    /// start may answer after the one a connect asked for, and only the latest one's counts. The
    /// start's, answering last, said the login just connected again still lacked its permission.
    login_reads: Epoch,
    /// Each account's kid mode writes (`set_kid`), by its name in lower case: a details read
    /// asked before one, or an earlier write, answered after it, put back the mode it changed.
    kid_writes: HashMap<String, Epoch>,
}

/// A read's answer when Lichess gave one; a failure is logged.
fn done<T>(answer: Result<Reply<T>, kchess_contracts::CoreError>) -> Option<T> {
    match answer.warn_on_err()? {
        Reply::Done(value) => Some(value),
        Reply::NeedsReconnect => None,
    }
}

/// What Lichess says of a connected account itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountDetails {
    pub email: Option<String>,
    pub kid: Option<bool>,
}

/// How views reach the accounts: `cx.global::<AccountsHandle>().0`.
#[derive(Clone)]
pub struct AccountsHandle(pub Entity<Accounts>);

impl Global for AccountsHandle {}

pub fn init(cx: &mut App) {
    let accounts = cx.new(|_| Accounts {
        data: None,
        usage: UsageReport::default(),
        chesscom: Vec::new(),
        login_checks: Vec::new(),
        details: HashMap::new(),
        details_asked: std::collections::HashSet::new(),
        busy: false,
        syncs: 0,
        reads: Reads::default(),
        usage_reads: Epoch::default(),
        login_reads: Epoch::default(),
        kid_writes: HashMap::new(),
    });
    cx.set_global(AccountsHandle(accounts.clone()));
    accounts.update(cx, |accounts, cx| {
        accounts.refresh(cx);
        accounts.check_logins(cx);
    });
    // Another window signed in, synced or removed an account.
    crate::core::on_profile_change(cx, &[ProfileArea::Accounts, ProfileArea::Usage], {
        let accounts = accounts.downgrade();
        move |cx| {
            accounts
                .update(cx, |accounts, cx| accounts.refresh(cx))
                .ok();
        }
    });
}

/// The accounts, from anywhere.
pub fn handle(cx: &App) -> Entity<Accounts> {
    cx.global::<AccountsHandle>().0.clone()
}

/// Notifications from code that has no window at hand.
fn say(window: &mut Window, cx: &mut App, message: impl Into<SharedString>) {
    window.push_notification(message.into(), cx);
}

impl Accounts {
    /// A game sync runs.
    pub fn syncing(&self) -> bool {
        self.syncs > 0
    }

    /// Anything runs: an account action or a sync.
    pub fn working(&self) -> bool {
        self.busy || self.syncing()
    }

    /// Every account KChess keeps (connected or only tracked).
    pub fn all(&self) -> &[Account] {
        self.data.as_ref().map_or(&[], |data| &data.accounts)
    }

    /// The games synced, of every account.
    pub fn game_count(&self) -> i64 {
        self.data.as_ref().map_or(0, |data| data.game_count)
    }

    /// The Chess.com players whose games are synced.
    pub fn chesscom(&self) -> &[ChesscomAccount] {
        &self.chesscom
    }

    /// The usernames signed in through OAuth.
    pub fn connected(&self) -> Vec<String> {
        self.all()
            .iter()
            .filter(|account| account.connected)
            .map(|account| account.username.clone())
            .collect()
    }

    /// Every account kept here, then the Chess.com players (`name@chess.com`): what a picker of
    /// synced games offers.
    pub fn with_chesscom(&self) -> Vec<String> {
        self.all()
            .iter()
            .map(|account| account.username.clone())
            .chain(
                self.chesscom()
                    .iter()
                    .map(|player| kchess_domain::chesscom::account_of(&player.username)),
            )
            .collect()
    }

    /// The players followed: accounts kept here that are not signed in.
    pub fn tracked(&self) -> Vec<Account> {
        self.all()
            .iter()
            .filter(|account| !account.connected)
            .cloned()
            .collect()
    }

    /// The account that plays online.
    pub fn active(&self, cx: &App) -> Option<String> {
        active_account(self.all(), cx)
    }

    /// The bytes downloaded for `username`.
    pub fn downloaded(&self, username: &str) -> f64 {
        self.usage
            .accounts
            .get(&username.to_lowercase())
            .map_or(0.0, |account| account.total.bytes_in as f64)
    }

    /// Games kept, and their bytes with the account's cache.
    pub fn stored(&self, username: &str) -> (f64, f64) {
        let storage = self
            .usage
            .storage
            .get(&username.to_lowercase())
            .copied()
            .unwrap_or_default();
        (
            storage.games as f64,
            (storage.bytes + storage.cache_bytes) as f64,
        )
    }

    /// Show the accounts a change made here answered with: a read started before it is read again.
    fn adopt(&mut self, data: AppData) {
        self.data = Some(data);
        self.reads.edited();
    }

    /// The accounts an action sent at `sent` answered with, which its next steps read (a
    /// connect, an add, a sign-out): shown at once, and read again when a change shown since may
    /// be missing from them (`answered`).
    fn adopt_answer(&mut self, sent: Edits, data: AppData, cx: &mut Context<Self>) {
        let stale = self.reads.edited_since(sent);
        self.adopt(data);
        self.read_new_details(cx);
        if stale {
            self.refresh(cx);
        }
    }

    /// The accounts a sync or a write sent at `sent` answered with. A change shown meanwhile (a
    /// player followed, game alerts turned off) may be missing from them: a sync of the account
    /// signed in that ended after a follow once took the player off Following until the next
    /// read, and the page, sorting then, put everyone after the one that came online (Windows CI,
    /// 2026-11-28); two game alert switches answered the other way round left the first one's.
    /// The accounts are read again instead.
    fn answered(&mut self, sent: Edits, data: AppData, cx: &mut Context<Self>) {
        if self.reads.edited_since(sent) {
            self.refresh(cx);
        } else {
            self.adopt(data);
            self.read_new_details(cx);
        }
    }

    /// Read the accounts and their usage again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let read = self.reads.start();
        let usage_read = self.usage_reads.start();
        let core = cx.global::<AppCore>().clone();
        let (data, usage, chesscom) = (
            core.request(calls::LoadData {}),
            core.request(calls::Usage {}),
            core.request(calls::ChesscomAccounts {}),
        );
        cx.spawn(async move |this, cx| {
            let (data, usage, chesscom) = (data.await, usage.await, chesscom.await);
            this.update(cx, |this, cx| {
                // Only the newest read shows: an older answer may predate a sign-in or sync, so one
                // that started before this window's own change reads again.
                match this.reads.answer(read) {
                    Answer::Show => {}
                    Answer::Again => return this.refresh(cx),
                    Answer::Superseded => return,
                }
                if let Some(data) = data.warn_on_err() {
                    this.data = Some(data);
                    this.read_new_details(cx);
                }
                this.adopt_usage(usage_read, usage);
                if let Some(chesscom) = chesscom.warn_on_err() {
                    this.chesscom = chesscom;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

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
    fn read_new_details(&mut self, cx: &mut Context<Self>) {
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

    pub fn set_active(&mut self, username: &str, cx: &mut Context<Self>) {
        crate::prefs::set(
            cx,
            ViewPreference::OnlineAccount(Some(username.to_string())),
        );
        cx.notify();
    }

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

    /// `sync`: download one account's games (all when `None`), and say what that cost.
    /// Syncing everyone waits for no other sync but starts only when none runs; one account's sync
    /// always starts (a player just followed is not in a sync of everyone already running).
    pub fn sync(&mut self, username: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if username.is_none() && self.syncing() {
            return;
        }
        // Everyone's games: the Chess.com players' too.
        if username.is_none() && !self.chesscom().is_empty() {
            self.sync_chesscom(None, window, cx);
        }
        self.syncs += 1;
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let before: f64 = self.total_downloaded();
        let sent = self.reads.edits();
        let synced = core.request(calls::SyncGames {
            username: username.map(Username),
        });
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
                    Ok(data) => {
                        this.answered(sent, data, cx);
                        let downloaded = this.total_downloaded() - before;
                        let message = if downloaded > 0. {
                            format!(
                                "Lichess games synced · {} downloaded",
                                kchess_ui::widgets::format_bytes(downloaded)
                            )
                        } else {
                            "Lichess games synced".into()
                        };
                        say(window, cx, message);
                    }
                    Err(cause) => say(window, cx, crate::loading::failure("accounts", &cause)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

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
        let added = core.request(calls::AddChesscomAccount {
            username: ChesscomUsername(name.trim().to_string()),
        });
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
        let synced = core.request(calls::SyncChesscomGames {
            username: username.map(ChesscomUsername),
        });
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
                        say(window, cx, "Chess.com games synced");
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
        let removed = cx
            .global::<AppCore>()
            .request(calls::RemoveChesscomAccount {
                username: ChesscomUsername(username.clone()),
            });
        cx.spawn_in(window, async move |this, cx| {
            let result = removed.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(players) => {
                        this.chesscom = players;
                        this.refresh(cx);
                        say(window, cx, format!("{username} removed. Their Chess.com games were deleted from this device."));
                    }
                    Err(cause) => say(window, cx, crate::loading::failure("accounts", &cause)),
                }
                cx.notify();
            })
.ok();
        })
        .detach();
    }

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

    /// Show the usage the read `turn` answered with, unless a later read started.
    fn adopt_usage(&mut self, turn: Turn, usage: Result<UsageReport, kchess_contracts::CoreError>) {
        if self.usage_reads.is_current(turn)
            && let Some(usage) = usage.warn_on_err()
        {
            self.usage = usage;
        }
    }

    fn total_downloaded(&self) -> f64 {
        self.usage
            .accounts
            .iter()
            .map(|(_, account)| account.total.bytes_in as f64)
            .sum()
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

/// The account Lichess actions use: the one chosen for online play when it
/// is connected, else the first connected one.
pub(crate) fn active_account(
    accounts: &[kchess_contracts::types::Account],
    cx: &App,
) -> Option<String> {
    let preferred = crate::prefs::get(cx)
        .online_account
        .as_deref()
        .unwrap_or_default();
    let listed: Vec<ListedAccount> = accounts
        .iter()
        .map(|account| ListedAccount {
            username: Some(account.username.as_str()),
            connected: account.connected,
        })
        .collect();
    let index = connected_account_index(&listed, Some(preferred))?;
    listed[index].username.map(str::to_string)
}

/// Which connected account plays.
pub fn set_active_account(account: &str, cx: &mut App) {
    crate::prefs::set(cx, ViewPreference::OnlineAccount(Some(account.to_string())));
}

/// An account as a picker names it: `@name`, a Chess.com player's `@name · Chess.com`.
pub fn account_label(account: &str) -> String {
    match kchess_domain::chesscom::username_of(account) {
        Some(player) => format!("@{player} · Chess.com"),
        None => format!("@{account}"),
    }
}

/// An account picker's choices: each of `accounts` by its name, labelled `account_label`.
pub fn account_choices<'a>(accounts: impl IntoIterator<Item = &'a String>) -> Vec<Choice> {
    accounts
        .into_iter()
        .map(|name| Choice::new(name.clone(), account_label(name)))
        .collect()
}

/// Gives an account picker its `choices` and selects `selected`. Done as the accounts change,
/// never while drawing: a Select told its items asks for its page to be drawn again.
pub fn fill_account_select(
    select: &Entity<SelectState<Vec<Choice>>>,
    choices: Vec<Choice>,
    selected: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let selected = SharedString::from(selected.to_string());
    select.update(cx, |state, cx| {
        state.set_items(choices, window, cx);
        state.set_selected_value(&selected, window, cx);
    });
}

/// What the app does when accounts change, which this crate cannot do itself: tell the online
/// state an account connected, let the pages forget a signed-out account (the puzzles' chosen
/// account), and start the pages afresh. Set by the app (`cx.set_global(AccountHooks { … })`);
/// until then nothing else happens.
#[derive(Clone, Copy, Default)]
pub struct AccountHooks {
    pub connected: Option<fn(&mut App)>,
    /// Whether any account is left.
    pub signed_out: Option<fn(bool, &mut App)>,
    pub restart_pages: Option<fn(&mut Window, &mut App)>,
}

impl Global for AccountHooks {}

fn hooks(cx: &App) -> AccountHooks {
    cx.try_global::<AccountHooks>().copied().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(username: &str, connected: bool) -> kchess_contracts::types::Account {
        kchess_contracts::types::Account {
            username: username.into(),
            connected,
            last_synced_at: None,
            synced_play_time: None,
            game_alerts: true,
        }
    }

    /// Lichess actions use the account chosen for online play while it is connected, else the
    /// first connected one; a player only followed never plays.
    #[gpui_kit::test]
    fn the_active_account_is_the_one_chosen_while_it_is_connected(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(|cx| {
            let all = [
                account("first", true),
                account("second", true),
                account("followed", false),
            ];
            assert_eq!(super::active_account(&all, cx), Some("first".into()));
            super::set_active_account("second", cx);
            assert_eq!(super::active_account(&all, cx), Some("second".into()));
            super::set_active_account("followed", cx);
            assert_eq!(super::active_account(&all, cx), Some("first".into()));
            assert_eq!(super::active_account(&all[2..], cx), None);
        });
    }

    /// A window that shows the accounts, as the app's sidebar does: the window an account
    /// action's answer is shown in.
    struct Shown;

    impl gpui_kit::Render for Shown {
        fn render(
            &mut self,
            _: &mut Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            let busy = handle(cx).read(cx).busy;
            use gpui_kit::ParentElement as _;
            gpui_kit::div().child(if busy { "Busy" } else { "Ready" })
        }
    }

    /// The accounts over a core of the test's own, holding `accounts`, in a window.
    fn accounts_holding(
        accounts: Vec<kchess_contracts::types::Account>,
        cx: &mut gpui_kit::TestAppContext,
    ) -> (crate::tests::TestCore, gpui_kit::AnyWindowHandle) {
        cx.executor().allow_parking();
        let core = cx.update(|cx| {
            gpui_kit::init(cx);
            let core = crate::tests::start_core(cx);
            super::init(cx);
            core
        });
        let data = cx.update(|cx| cx.global::<AppCore>().request(calls::LoadData {}));
        let mut data = futures::executor::block_on(data).expect("the core's data");
        data.accounts = accounts;
        cx.run_until_parked();
        cx.update(|cx| super::handle(cx).update(cx, |this, _| this.adopt(data)));
        let window = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| Shown))
                .expect("a window")
                .0
        });
        cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
            .expect("the window");
        (core, window)
    }

    /// Connecting and syncing show at once that they run, before the core answers; the account
    /// that plays is the one the accounts hold.
    #[gpui_kit::test]
    fn actions_show_at_once_that_they_run(cx: &mut gpui_kit::TestAppContext) {
        let (_core, window) = accounts_holding(vec![account("player", true)], cx);
        cx.update_window(window, |_, window, cx| {
            let accounts = super::handle(cx);
            assert_eq!(accounts.read(cx).active(cx), Some("player".into()));
            accounts.update(cx, |this, cx| this.sync(None, window, cx));
            assert!(accounts.read(cx).syncing());
            accounts.update(cx, |this, cx| this.connect(window, cx));
            assert!(accounts.read(cx).busy);
        })
        .unwrap();
    }

    /// Following a player tells the page whether Lichess took it: without a Lichess login kept,
    /// the core refuses, and the page hears so.
    #[gpui_kit::test]
    fn a_refused_relation_is_heard(cx: &mut gpui_kit::TestAppContext) {
        use std::sync::atomic::{AtomicU8, Ordering};
        static HEARD: AtomicU8 = AtomicU8::new(0);
        let (_core, window) = accounts_holding(vec![account("player", true)], cx);
        cx.update_window(window, |_, window, cx| {
            super::handle(cx).update(cx, |this, cx| {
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
            let working = cx.update(|cx| super::handle(cx).read(cx).working());
            if !working && crate::tests::logged_in(area) > before {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let working = cx.update(|cx| super::handle(cx).read(cx).working());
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
                super::handle(cx).update(cx, |this, cx| action(invalid(), this, window, cx));
            })
            .unwrap();
            wait_for_log(cx, what, "accounts", before);
        }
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
            cx.set_global(super::AccountHooks {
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
            super::handle(cx).update(cx, |this, cx| {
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
            super::set_active_account("second", cx);
            let mut data = super::handle(cx)
                .read(cx)
                .data
                .clone()
                .expect("the accounts");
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
            super::handle(cx).update(cx, |this, cx| {
                this.after_sign_out(async move { Ok(data) }, None, window, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(super::handle(cx).read(cx).active(cx), Some("second".into()));
        });
    }

    /// A sync's answer, read as it ended, may come after a follow's and lack that player: the
    /// player then left Following until the next read (Windows CI, 2026-11-28).
    #[gpui_kit::test]
    fn a_sync_sent_before_a_follow_leaves_the_player_followed(cx: &mut gpui_kit::TestAppContext) {
        let (_core, _window) = accounts_holding(vec![account("me", true)], cx);
        cx.update(|cx| {
            super::handle(cx).update(cx, |this, cx| {
                let stale = this.data.clone().expect("the accounts");
                let sent = this.reads.edits();
                let mut followed = stale.clone();
                followed.accounts.push(account("dana", false));
                this.adopt(followed);
                this.answered(sent, stale, cx);
                let names: Vec<String> = this
                    .tracked()
                    .into_iter()
                    .map(|account| account.username)
                    .collect();
                assert_eq!(names, ["dana"]);
            });
        });
    }

    /// Until the app sets its hooks nothing else happens; then the one it set runs.
    #[gpui_kit::test]
    fn the_hooks_the_app_set_run(cx: &mut gpui_kit::TestAppContext) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static LEFT: AtomicUsize = AtomicUsize::new(0);
        fn signed_out(left: bool, _: &mut gpui_kit::App) {
            LEFT.fetch_add(if left { 10 } else { 1 }, Ordering::SeqCst);
        }
        cx.update(|cx| {
            let none = super::hooks(cx);
            assert!(none.connected.is_none() && none.signed_out.is_none());
            assert!(none.restart_pages.is_none());
            cx.set_global(super::AccountHooks {
                signed_out: Some(signed_out),
                ..Default::default()
            });
            if let Some(hook) = super::hooks(cx).signed_out {
                hook(true, cx);
            }
        });
        assert_eq!(LEFT.load(Ordering::SeqCst), 10);
    }
    use crate::core::{Answer, Reads};
    use crate::loading::Epoch;
    use kchess_contracts::types::{Account, AppData};

    /// A refresh started before a sign-in (or sync, or removal) here answers with the accounts
    /// as they were: it reads again rather than replacing the newer ones.
    #[test]
    fn a_read_from_before_a_local_change_is_read_again() {
        let settings = kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core;
        let mut accounts = Accounts {
            data: None,
            usage: Default::default(),
            chesscom: Vec::new(),
            login_checks: Vec::new(),
            details: HashMap::new(),
            details_asked: std::collections::HashSet::new(),
            busy: false,
            syncs: 0,
            reads: Reads::default(),
            usage_reads: Epoch::default(),
            login_reads: Epoch::default(),
            kid_writes: HashMap::new(),
        };
        let read = accounts.reads.start();
        accounts.adopt(AppData {
            settings,
            accounts: vec![Account {
                username: "new".into(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            }],
            game_count: 0,
        });
        assert_eq!(accounts.reads.answer(read), Answer::Again);
        assert_eq!(accounts.connected(), ["new"]);
    }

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
        cx.update(super::init);
        cx.run_until_parked();
        cx.update(|cx| super::handle(cx).update(cx, |this, cx| this.check_logins(cx)));
        cx.run_until_parked();
        assert_eq!(held.held(), 2);
        held.release_one(1);
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(super::handle(cx).read(cx).login_checks, []));
    }

    /// A window that reads the accounts, as the pages do: their actions answer in it.
    struct Reading(gpui_kit::Entity<Accounts>);

    impl gpui_kit::Render for Reading {
        fn render(
            &mut self,
            _: &mut Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            let busy = self.0.read(cx).busy;
            use gpui_kit::ParentElement as _;
            gpui_kit::div().child(if busy { "Busy" } else { "Ready" })
        }
    }

    /// Accounts with `player` connected, outside the app's global, and a window for its actions.
    fn with_player(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (gpui_kit::Entity<Accounts>, gpui_kit::AnyWindowHandle) {
        let settings = kchess_contracts::defaults::default_settings()
            .expect("the default settings")
            .core;
        let accounts = cx.new(|_| Accounts {
            data: None,
            usage: Default::default(),
            chesscom: Vec::new(),
            login_checks: Vec::new(),
            details: HashMap::new(),
            details_asked: std::collections::HashSet::new(),
            busy: false,
            syncs: 0,
            reads: Reads::default(),
            usage_reads: Epoch::default(),
            login_reads: Epoch::default(),
            kid_writes: HashMap::new(),
        });
        accounts.update(cx, |accounts, _| {
            accounts.adopt(AppData {
                settings,
                accounts: vec![Account {
                    username: "Player".into(),
                    connected: true,
                    last_synced_at: None,
                    synced_play_time: None,
                    game_alerts: true,
                }],
                game_count: 0,
            })
        });
        let window = cx.update(|cx| {
            let reading = accounts.clone();
            gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(|_| Reading(reading)))
                .expect("a window")
                .0
        });
        cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
            .expect("the window");
        (accounts, window)
    }

    /// `action` on the accounts, in `window`.
    fn act(
        accounts: &gpui_kit::Entity<Accounts>,
        window: gpui_kit::AnyWindowHandle,
        cx: &mut gpui_kit::TestAppContext,
        action: impl FnOnce(&mut Accounts, &mut Window, &mut gpui_kit::Context<Accounts>),
    ) {
        cx.update_window(window, |_, window, cx| {
            accounts.update(cx, |accounts, cx| action(accounts, window, cx))
        })
        .expect("the window");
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
