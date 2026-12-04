//! Games sent as PGN to a broadcast round the account runs: from the round itself (Watch), or a
//! game from the board sent to one of the account's rounds (the Export menu).

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{Disableable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{LichessId, PgnText, Username};
use kchess_contracts::types::{MyBroadcastRound, Reply};
use kchess_ui::icon;

use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::Palette;
use crate::widgets::{self, Choice};

/// Opens the dialog that sends games as the account `account`: to `round`, or to the round the
/// person picks of those the account runs; `pgn` written in at first.
pub fn open(
    account: String,
    round: Option<String>,
    pgn: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let dialog = cx.new(|cx| PushDialog::new(account, round, pgn, window, cx));
    widgets::open_dialog(window, cx, move |dialog_box, _, _| {
        dialog_box
            .title("Send to a broadcast")
            .w(px(520.))
            .child(dialog.clone())
    });
}

/// The rounds games may be sent to: those the account may edit that have not finished.
fn open_rounds(rounds: &[MyBroadcastRound]) -> Vec<Choice> {
    rounds
        .iter()
        .filter(|round| round.writeable && !round.finished)
        .map(|round| {
            Choice::new(
                round.round_id.clone(),
                format!("{} · {}", round.tour_name, round.round_name),
            )
        })
        .collect()
}

pub struct PushDialog {
    account: String,
    /// The round chosen for it; the person picks one when none was.
    round: Option<String>,
    rounds: Option<Entity<SelectState<Vec<Choice>>>>,
    /// The account runs no round that takes games.
    none_open: bool,
    /// The account's rounds: read when no round was chosen for it.
    reading: Loading,
    pgn: Entity<TextareaState>,
    sending: Loading,
    reconnect: bool,
    _subscriptions: Vec<Subscription>,
}

impl PushDialog {
    fn new(
        account: String,
        round: Option<String>,
        pgn: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pgn = cx.new(|cx| {
            let state = TextareaState::new(window, cx).rows(8).placeholder("PGN");
            match pgn {
                Some(pgn) => state.default_value(pgn),
                None => state,
            }
        });
        let subscriptions = vec![cx.observe(&pgn, |_, _, cx| cx.notify())];
        let mut dialog = PushDialog {
            account,
            round,
            rounds: None,
            none_open: false,
            reading: Loading::default(),
            pgn,
            sending: Loading::default(),
            reconnect: false,
            _subscriptions: subscriptions,
        };
        if dialog.round.is_none() {
            dialog.read_rounds(window, cx);
        }
        dialog
    }

    fn read_rounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turn = self.reading.start();
        let read = cx.global::<AppCore>().request(calls::MyBroadcastRounds {
            account: Username(self.account.clone()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = read.await;
            this.update_in(cx, |this, window, cx| {
                if !this.reading.settle(turn, "watch", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::Done(rounds)) => {
                        let choices = open_rounds(&rounds);
                        this.none_open = choices.is_empty();
                        let first = choices.first().map(|choice| choice.value.clone());
                        let select = cx.new(|cx| SelectState::new(choices, None, window, cx));
                        if let Some(first) = first {
                            select.update(cx, |select, cx| {
                                select.set_selected_value(&first, window, cx)
                            });
                        }
                        this._subscriptions
                            .push(cx.observe(&select, |_, _, cx| cx.notify()));
                        this.rounds = Some(select);
                    }
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The round the games go to.
    fn target(&self, cx: &App) -> Option<String> {
        self.round.clone().or_else(|| {
            self.rounds
                .as_ref()?
                .read(cx)
                .selected_value()
                .map(|round| round.to_string())
        })
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pgn = self.pgn.read(cx).value().trim().to_string();
        let Some(round) = self.target(cx) else {
            return;
        };
        if pgn.is_empty() || self.sending.busy() {
            return;
        }
        let turn = self.sending.start();
        self.reconnect = false;
        cx.notify();
        let send = cx.global::<AppCore>().request(calls::PushBroadcastRound {
            account: Username(self.account.clone()),
            round_id: LichessId(round),
            pgn: PgnText(pgn),
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = send.await;
            this.update_in(cx, |this, window, cx| {
                if !this.sending.settle(turn, "watch", &answer) {
                    return;
                }
                let games = |count: u32| widgets::format_counted(count as f64, "game", "games");
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(pushed)) if pushed.errors.is_empty() => {
                        window.close_dialog(cx);
                        window.push_notification(format!("{} sent", games(pushed.games)), cx);
                    }
                    Ok(Reply::Done(pushed)) => this.sending.show_error(format!(
                        "{} sent; Lichess refused: {}",
                        games(pushed.games),
                        pushed.errors.join("; ")
                    )),
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for PushDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.pgn.read(cx).value().trim().is_empty();
        let target = self.target(cx);
        let no_rounds = self.round.is_none() && self.none_open;
        v_flex()
            .gap(px(12.))
            .when(self.round.is_none(), |dialog| {
                dialog.child(match &self.rounds {
                    _ if no_rounds => {
                        widgets::hint("You run no broadcast round", &palette).into_any_element()
                    }
                    Some(rounds) => widgets::field(
                        "Round",
                        Select::new(rounds).accessibility_label("Round"),
                        None,
                        &palette,
                    )
                    .into_any_element(),
                    None if self.reading.busy() => {
                        widgets::loading("Reading your rounds…", &palette).into_any_element()
                    }
                    None => div().into_any_element(),
                })
            })
            .child(Textarea::new(&self.pgn).aria_label("PGN"))
            .when(self.reconnect, |dialog| {
                dialog.child(widgets::reconnect_banner(
                    "broadcast-push-reconnect",
                    format!(
                        "Connect @{} again to allow running broadcasts",
                        self.account
                    ),
                    true,
                ))
            })
            .child(widgets::dialog_footer(
                self.sending
                    .error()
                    .or(self.reading.error())
                    .cloned()
                    .map(|error| ("broadcast-push-error", error)),
                None,
                [
                    Button::new("broadcast-push-cancel")
                        .ghost()
                        .label("Cancel")
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("broadcast-push-send")
                        .primary()
                        .icon(icon("send"))
                        .label("Send")
                        .loading(self.sending.busy())
                        .disabled(empty || target.is_none())
                        .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::open_rounds;
    use kchess_contracts::types::MyBroadcastRound;

    fn round(id: &str, writeable: bool, finished: bool) -> MyBroadcastRound {
        MyBroadcastRound {
            tour_id: "t".into(),
            tour_name: "Open".into(),
            round_id: id.into(),
            round_name: format!("Round {id}"),
            writeable,
            ongoing: false,
            finished,
            starts_at: None,
        }
    }

    /// A round the account may only watch, or one that is over, takes no games.
    #[test]
    fn only_open_rounds_the_account_runs_take_games() {
        let choices = open_rounds(&[
            round("1", true, true),
            round("2", false, false),
            round("3", true, false),
        ]);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].value.as_ref(), "3");
        assert_eq!(choices[0].label.as_ref(), "Open · Round 3");
    }
}
