use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{MessageText, TeamId, TeamJoinMessage, TeamPassword, Username};
use kchess_contracts::types::{LichessTeam, Reply};
use kchess_ui::notice::PushNotice as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;

use super::{TeamsPage, members};
use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::Palette;
use crate::widgets;
use kchess_ui::icon;

pub(crate) struct JoinDialog {
    page: WeakEntity<TeamsPage>,
    account: String,
    team: LichessTeam,
    pub(super) message: Option<Entity<TextareaState>>,
    pub(super) password: Entity<InputState>,
    sending: Loading,
    _subscriptions: Vec<Subscription>,
}

impl JoinDialog {
    pub(super) fn new(
        page: WeakEntity<TeamsPage>,
        account: String,
        team: LichessTeam,
        error: Option<kchess_contracts::said::Said>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> JoinDialog {
        let message = (!team.open).then(|| {
            cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(4)
                    .placeholder_in_language(text::teams::A_FEW_WORDS_FOR_THE_LEADERS, window, cx)
            })
        });
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder_in_language(text::teams::PASSWORD_IF_ANY, window, cx)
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
        cx.notify();
        let join = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::JoinTeam {
                account: Username::new(self.account.clone())?,
                id: TeamId::new(self.team.id.clone())?,
                message: message.map(TeamJoinMessage::new).transpose()?,
                password: (!password.is_empty())
                    .then(|| TeamPassword::new(password))
                    .transpose()?,
            })
        }));
        let requested = !self.team.open;
        cx.spawn_in(window, async move |this, cx| {
            let answer = join.await;
            this.update_in(cx, |this, window, cx| {
                if !this.sending.settle_reply(turn, "teams", &answer) {
                    return;
                }
                if let Ok(Reply::Done(_)) = answer {
                    window.close_dialog(cx);
                    this.page
                        .update(cx, |page, cx| page.joined(requested, window, cx))
                        .ok();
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
                .label(text::CANCEL)
                .on_click(|_, window, cx| window.close_dialog(cx))
                .into_any_element(),
            Button::new("team-join-send")
                .primary()
                .icon(icon("log-in"))
                .label(if self.team.open {
                    text::teams::JOIN
                } else {
                    text::teams::ASK_TO_JOIN
                })
                .loading(self.sending.busy())
                .disabled(unsaid)
                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
                .into_any_element(),
        ];
        v_flex()
            .gap(space::M)
            .when(self.sending.needs_reconnect(), |dialog| {
                dialog.child(crate::widgets::reconnect_banner(
                    "team-join-reconnect",
                    text::teams::connect_again_to_allow_joining_teams(&self.account),
                    true,
                ))
            })
            .children(self.message.as_ref().map(|message| {
                Textarea::new(message).aria_label(text::teams::MESSAGE_TO_THE_LEADERS)
            }))
            .child(Input::new(&self.password).aria_label(text::teams::TEAM_PASSWORD))
            .child(widgets::dialog_footer(
                self.sending.error().map(|error| ("team-join-error", error)),
                None,
                buttons,
                &palette,
            ))
    }
}

pub(crate) struct MessageMembersDialog {
    account: String,
    team: LichessTeam,
    pub(super) text: Entity<TextareaState>,
    sending: Loading,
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
                .placeholder_in_language(text::teams::WRITE_A_MESSAGE, window, cx)
        });
        let subscriptions = vec![cx.observe(&text, |_, _, cx| cx.notify())];
        MessageMembersDialog {
            account,
            team,
            text,
            sending: Loading::default(),
            _subscriptions: subscriptions,
        }
    }

    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text.read(cx).value().trim().is_empty() || self.sending.busy() {
            return;
        }
        let dialog = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::teams::SEND_TO_EVERY_MEMBER,
            text::teams::all_of_get_this_message_on(members(self.team.nb_members), &self.team.name),
            text::teams::SEND,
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
        cx.notify();
        let send = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::MessageTeam {
                account: Username::new(self.account.clone())?,
                id: TeamId::new(self.team.id.clone())?,
                text: MessageText::new(text)?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let answer = send.await;
            this.update_in(cx, |this, window, cx| {
                if !this.sending.settle_reply(turn, "teams", &answer) {
                    return;
                }
                if let Ok(Reply::Done(_)) = answer {
                    window.close_dialog(cx);
                    window.push_notice(text::teams::message_sent_to(&this.team.name), cx);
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
                .label(text::CANCEL)
                .on_click(|_, window, cx| window.close_dialog(cx))
                .into_any_element(),
            Button::new("team-message-send")
                .primary()
                .icon(icon("send"))
                .label(text::teams::SEND)
                .loading(self.sending.busy())
                .disabled(empty)
                .on_click(cx.listener(|this, _, window, cx| this.ask(window, cx)))
                .into_any_element(),
        ];
        v_flex()
            .gap(space::M)
            .when(self.sending.needs_reconnect(), |dialog| {
                dialog.child(crate::widgets::reconnect_banner(
                    "team-message-reconnect",
                    text::teams::connect_again_to_allow_messaging_your(&self.account),
                    true,
                ))
            })
            .child(Textarea::new(&self.text).aria_label(text::teams::MESSAGE))
            .child(widgets::dialog_footer(
                self.sending
                    .error()
                    .map(|error| ("team-message-error", error)),
                None,
                buttons,
                &palette,
            ))
    }
}
