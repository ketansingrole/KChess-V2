//! The Lichess accounts: who is connected,
//! which account plays online, connecting, syncing, logging out and removing, and what each
//! account downloaded and keeps; and the Chess.com players whose games are synced. Pages read it; the sidebar's account menu and Settings → My
//! accounts act on it.

mod chesscom;
mod details;
mod login;
mod online;
mod picker;
mod players;
mod reads;
mod syncs;
#[cfg(test)]
mod testing;
mod usage;

pub use online::set_active_account;
pub use picker::{account_choices, account_label, fill_account_select};

use std::collections::HashMap;

use gpui_kit::component::WindowExt as _;
use gpui_kit::{App, AppContext as _, Entity, Global, SharedString, Window};
use kchess_contracts::types::{
    Account, AppData, ChesscomAccount, LoginCheck, ProfileArea, UsageReport,
};

use crate::core::Reads;
use crate::loading::Epoch;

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
    /// The latest `refresh`'s wait for its answers: the next refresh drops it, which cancels it.
    refreshing: Option<gpui_kit::Task<()>>,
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
        refreshing: None,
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
}
