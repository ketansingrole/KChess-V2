//! The team dialogs: joining (a message for the leaders of a team that reviews who joins, and a
//! password for one that has one), and a leader's message to every member, asked again before it
//! goes since every member gets it.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{MessageText, TeamId, TeamJoinMessage, TeamPassword, Username};
use kchess_contracts::types::{LichessTeam, Reply};

use super::{TeamsPage, members};
use crate::assets::icon;
use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::Palette;
use crate::widgets;

/// Joining a team that asks for something first.
pub struct JoinDialog {
    page: WeakEntity<TeamsPage>,
    account: String,
    team: LichessTeam,
    /// What the account tells the leaders; only for a team that reviews who joins.
    pub(super) message: Option<Entity<TextareaState>>,
    pub(super) password: Entity<InputState>,
    sending: Loading,
    reconnect: bool,
    _subscriptions: Vec<Subscription>,
}

impl JoinDialog {
    /// `error`: why joining without the dialog failed, shown until the next try.
    pub(super) fn new(
        page: WeakEntity<TeamsPage>,
        account: String,
        team: LichessTeam,
        error: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> JoinDialog {
        let message = (!team.open).then(|| {
            cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(4)
                    .placeholder("A few words for the leaders")
            })
        });
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Password (if any)")
        });
        let mut subscriptions = vec![cx.observe(&password, |_, _, cx| cx.notify())];
        if let Some(message) = &message {
            subscriptions.push(cx.observe(message, |_, _, cx| cx.notify()));
        }
        let mut sending = Loading::default();
        if let Some(error) = error {
            sending.show_error(error);
        }
        JoinDialog {
            page,
            account,
            team,
            message,
            password,
            sending,
            reconnect: false,
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending.busy() {
            return;
        }
        let message = self
            .message
            .as_ref()
            .map(|message| message.read(cx).value().trim().to_string());
        let password = self.password.read(cx).value().to_string();
        let turn = self.sending.start();
        self.reconnect = false;
        cx.notify();
        let join = cx.global::<AppCore>().request(calls::JoinTeam {
            account: Username(self.account.clone()),
            id: TeamId(self.team.id.clone()),
            message: message.map(TeamJoinMessage),
            password: (!password.is_empty()).then_some(TeamPassword(password)),
        });
        let requested = !self.team.open;
        cx.spawn_in(window, async move |this, cx| {
            let answer = join.await;
            this.update_in(cx, |this, window, cx| {
                if !this.sending.settle(turn, "teams", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(_)) => {
                        window.close_dialog(cx);
                        this.page
                            .update(cx, |page, cx| page.joined(requested, window, cx))
                            .ok();
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for JoinDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let unsaid = self
            .message
            .as_ref()
            .is_some_and(|message| message.read(cx).value().trim().is_empty());
        let buttons = [
            Button::new("team-join-cancel")
                .ghost()
                .label("Cancel")
                .on_click(|_, window, cx| window.close_dialog(cx))
                .into_any_element(),
            Button::new("team-join-send")
                .primary()
                .icon(icon("log-in"))
                .label(if self.team.open {
                    "Join"
                } else {
                    "Ask to join"
                })
                .loading(self.sending.busy())
                .disabled(unsaid)
                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                .into_any_element(),
        ];
        v_flex()
            .gap(px(12.))
            .when(self.reconnect, |dialog| {
                dialog.child(crate::widgets::reconnect_banner(
                    "team-join-reconnect",
                    format!("Connect @{} again to allow joining teams", self.account),
                    true,
                ))
            })
            .children(
                self.message
                    .as_ref()
                    .map(|message| Textarea::new(message).aria_label("Message to the leaders")),
            )
            .child(Input::new(&self.password).aria_label("Team password"))
            .child(widgets::dialog_footer(
                self.sending
                    .error()
                    .cloned()
                    .map(|error| ("team-join-error", error)),
                None,
                buttons,
                &palette,
            ))
    }
}

/// A leader's message to every member of a team.
pub struct MessageMembersDialog {
    account: String,
    team: LichessTeam,
    pub(super) text: Entity<TextareaState>,
    sending: Loading,
    reconnect: bool,
    _subscriptions: Vec<Subscription>,
}

impl MessageMembersDialog {
    pub(super) fn new(
        account: String,
        team: LichessTeam,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MessageMembersDialog {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(5)
                .placeholder("Write a message")
        });
        let subscriptions = vec![cx.observe(&text, |_, _, cx| cx.notify())];
        MessageMembersDialog {
            account,
            team,
            text,
            sending: Loading::default(),
            reconnect: false,
            _subscriptions: subscriptions,
        }
    }

    /// Asks before sending: every member gets it.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text.read(cx).value().trim().is_empty() || self.sending.busy() {
            return;
        }
        let dialog = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            "Send to every member?",
            format!(
                "All {} of {} get this message on Lichess.",
                members(self.team.nb_members),
                self.team.name
            ),
            "Send",
            move |window, cx| {
                dialog.update(cx, |dialog, cx| dialog.send(window, cx)).ok();
            },
        );
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().trim().to_string();
        if text.is_empty() || self.sending.busy() {
            return;
        }
        let turn = self.sending.start();
        self.reconnect = false;
        cx.notify();
        let send = cx.global::<AppCore>().request(calls::MessageTeam {
            account: Username(self.account.clone()),
            id: TeamId(self.team.id.clone()),
            text: MessageText(text),
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = send.await;
            this.update_in(cx, |this, window, cx| {
                if !this.sending.settle(turn, "teams", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(_)) => {
                        window.close_dialog(cx);
                        window.push_notification(format!("Message sent to {}", this.team.name), cx);
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for MessageMembersDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.text.read(cx).value().trim().is_empty();
        let buttons = [
            Button::new("team-message-cancel")
                .ghost()
                .label("Cancel")
                .on_click(|_, window, cx| window.close_dialog(cx))
                .into_any_element(),
            Button::new("team-message-send")
                .primary()
                .icon(icon("send"))
                .label("Send")
                .loading(self.sending.busy())
                .disabled(empty)
                .on_click(cx.listener(|this, _, window, cx| this.ask(window, cx)))
                .into_any_element(),
        ];
        v_flex()
            .gap(px(12.))
            .when(self.reconnect, |dialog| {
                dialog.child(crate::widgets::reconnect_banner(
                    "team-message-reconnect",
                    format!(
                        "Connect @{} again to allow messaging your team",
                        self.account
                    ),
                    true,
                ))
            })
            .child(Textarea::new(&self.text).aria_label("Message"))
            .child(widgets::dialog_footer(
                self.sending
                    .error()
                    .cloned()
                    .map(|error| ("team-message-error", error)),
                None,
                buttons,
                &palette,
            ))
    }
}
