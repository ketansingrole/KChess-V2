//! Account pickers: their choices and labels.

use gpui_kit::component::select::SelectState;
use gpui_kit::{App, Entity, SharedString, Window};
use kchess_ui::text;
use kchess_ui::widgets::Choice;

/// An account as a picker names it: `@name`, a Chess.com player's `@name · Chess.com`.
pub fn account_label(account: &str) -> String {
    match kchess_domain::chesscom::username_of(account) {
        Some(player) => text::services::chess_com(player),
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
