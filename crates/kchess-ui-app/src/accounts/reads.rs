//! Reading the accounts, and adopting what a read or a change made here answered with.

use gpui_kit::Context;
use kchess_contracts::calls;
use kchess_contracts::types::AppData;

use super::Accounts;
use crate::core::{Answer, AppCore, Edits};
use crate::log::ResultExt as _;

impl Accounts {
    /// Show the accounts a change made here answered with: a read started before it is read again.
    pub(super) fn adopt(&mut self, data: AppData) {
        self.data = Some(data);
        self.reads.edited();
    }

    /// The accounts an action sent at `sent` answered with, which its next steps read (a
    /// connect, an add, a sign-out): shown at once, and read again when a change shown since may
    /// be missing from them (`answered`).
    pub(super) fn adopt_answer(&mut self, sent: Edits, data: AppData, cx: &mut Context<Self>) {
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
    pub(super) fn answered(&mut self, sent: Edits, data: AppData, cx: &mut Context<Self>) {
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
            core.lookup(calls::LoadData {}),
            core.lookup(calls::Usage {}),
            core.lookup(calls::ChesscomAccounts {}),
        );
        self.refreshing = Some(cx.spawn(async move |this, cx| {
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
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::handle;
    use crate::accounts::testing::*;
    use crate::core::Reads;
    use crate::loading::Epoch;
    use kchess_contracts::types::Account;
    use std::collections::HashMap;

    /// A sync's answer, read as it ended, may come after a follow's and lack that player: the
    /// player then left Following until the next read (Windows CI, 2026-11-28).
    #[gpui_kit::test]
    fn a_sync_sent_before_a_follow_leaves_the_player_followed(cx: &mut gpui_kit::TestAppContext) {
        let (_core, _window) = accounts_holding(vec![account("me", true)], cx);
        cx.update(|cx| {
            handle(cx).update(cx, |this, cx| {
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
            refreshing: None,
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
}
