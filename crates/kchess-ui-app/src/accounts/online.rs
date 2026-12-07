//! Which connected account plays online.

use gpui_kit::{App, Context};
use kchess_domain::records::accounts::{ListedAccount, connected_account_index};

use super::Accounts;
use crate::prefs::ViewPreference;

impl Accounts {
    /// The account that plays online.
    pub fn active(&self, cx: &App) -> Option<String> {
        active_account(self.all(), cx)
    }

    pub fn set_active(&mut self, username: &str, cx: &mut Context<Self>) {
        crate::prefs::set(
            cx,
            ViewPreference::OnlineAccount(Some(username.to_string())),
        );
        cx.notify();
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

#[cfg(test)]
mod tests {
    use crate::accounts::testing::*;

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
}
