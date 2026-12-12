use gpui_kit::component::select::SelectState;
use gpui_kit::{App, Entity, SharedString, Window};
use kchess_ui::text;
use kchess_ui::widgets::Choice;

pub fn account_label(account: &str) -> String {
    match kchess_domain::chesscom::username_of(account) {
        Some(player) => text::services::chess_com(player),
        None => format!("@{account}"),
    }
}

pub fn account_choices<'a>(accounts: impl IntoIterator<Item = &'a String>) -> Vec<Choice> {
    accounts
        .into_iter()
        .map(|name| Choice::new(name.clone(), account_label(name)))
        .collect()
}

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
