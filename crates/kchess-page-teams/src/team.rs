//! One team: its description, leaders and members, its arenas and Swiss events, its messages
//! for a member, joining and leaving, and for a leader the join requests, removing a member and a
//! message to every member.

use std::collections::HashSet;
use std::future::Future;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::CoreError;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, OptionalAccount, TeamId, Username};
use kchess_contracts::types::{
    LichessTeam, Reply, TeamJoinRequest, TeamMember, TeamUpdatePage, TournamentSummary,
};

use super::dialogs::{JoinDialog, MessageMembersDialog};
use super::{TeamsPage, ago, members, update_row};
use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::Palette;
use crate::widgets::{self, KeyboardFocus as _, Look, Pressable as _};
use kchess_ui::icon;
use kchess_ui_nav::link::{Link, follow};

/// Members shown on a page of the list.
pub(super) const MEMBERS_PAGE: usize = 20;
/// The most of a description shown, in characters.
const DESCRIPTION_SHOWN: usize = 1200;

/// The team open on the page and what was read of it. Its loads are kept from team to team, so
/// an answer for a team left behind never counts for the next (`reset`).
#[derive(Default)]
pub(super) struct TeamView {
    pub(super) id: Option<String>,
    pub(super) team: Option<LichessTeam>,
    loading: Loading,
    events: Option<Vec<TournamentSummary>>,
    events_loading: Loading,
    members: Option<Vec<TeamMember>>,
    members_loading: Loading,
    members_page: usize,
    updates: Option<TeamUpdatePage>,
    updates_loading: Loading,
    updates_page: usize,
    requests: Option<Vec<TeamJoinRequest>>,
    requests_loading: Loading,
    /// The writes under way, by what they do ("kick:bob"): their buttons wait. They run side by
    /// side, so they keep no `Loading` of their own: one answered that the account must connect
    /// again is said by the team's (`loading.show_reconnect`), until it is read again.
    pending: HashSet<String>,
}

impl TeamView {
    /// Another team is open, `id`, or none: what was read of the last one goes, and answers
    /// still to come for it no longer count.
    pub(super) fn reset(&mut self, id: Option<String>) {
        self.id = id;
        self.team = None;
        self.events = None;
        self.members = None;
        self.members_page = 0;
        self.updates = None;
        self.updates_page = 0;
        self.requests = None;
        self.pending.clear();
        for loading in [
            &mut self.loading,
            &mut self.events_loading,
            &mut self.members_loading,
            &mut self.updates_loading,
            &mut self.requests_loading,
        ] {
            loading.stop();
        }
    }

    /// The account must connect again to do what it asked: read the team's requests or
    /// messages, or write.
    pub(super) fn needs_reconnect(&self) -> bool {
        self.loading.needs_reconnect()
            || self.requests_loading.needs_reconnect()
            || self.updates_loading.needs_reconnect()
    }
}

/// Whether `account` is one of the team's leaders.
fn leads(team: &LichessTeam, account: Option<&str>) -> bool {
    account.is_some_and(|account| {
        team.leaders
            .iter()
            .any(|leader| leader.eq_ignore_ascii_case(account))
    })
}

/// A description cut to `DESCRIPTION_SHOWN` characters.
fn shown_description(text: &str) -> String {
    match text.char_indices().nth(DESCRIPTION_SHOWN) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_string(),
    }
}

impl TeamsPage {
    /// The team `id` afresh: it, its events and its members; then its requests and messages as
    /// what it says allows.
    pub(super) fn load_team(&mut self, id: &str, cx: &mut Context<Self>) {
        let core = cx.global::<AppCore>().clone();
        let account = OptionalAccount(Self::account(cx).unwrap_or_default());
        let team = core.request(calls::Team {
            id: TeamId(id.to_string()),
            account: account.clone(),
        });
        self.view.loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.loading,
            team,
            |this, answer, cx| {
                if let Ok(team) = answer {
                    this.view.team = Some(team);
                    this.load_member_parts(cx);
                }
            },
        );
        let events = core.request(calls::TeamTournaments {
            id: TeamId(id.to_string()),
        });
        self.view.events_loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.events_loading,
            events,
            |this, answer, _| this.view.events = answer.ok(),
        );
        self.load_members(cx);
    }

    fn load_members(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.view.id.clone() else {
            return;
        };
        let members = cx.global::<AppCore>().request(calls::TeamMembers {
            id: TeamId(id),
            account: OptionalAccount(Self::account(cx).unwrap_or_default()),
        });
        self.view.members_loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.members_loading,
            members,
            |this, answer, _| {
                if let Ok(members) = answer {
                    let pages = members.len().div_ceil(MEMBERS_PAGE).max(1);
                    this.view.members_page = this.view.members_page.min(pages - 1);
                    this.view.members = Some(members);
                }
            },
        );
    }

    /// What only a member reads (the team's messages) and only a leader (its join requests).
    fn load_member_parts(&mut self, cx: &mut Context<Self>) {
        let (Some(team), Some(account)) = (self.view.team.clone(), Self::account(cx)) else {
            return;
        };
        if team.joined == Some(true) {
            self.load_team_updates(self.view.updates_page, cx);
        } else {
            self.view.updates_loading.stop();
            self.view.updates = None;
        }
        if !leads(&team, Some(&account)) {
            self.view.requests_loading.stop();
            self.view.requests = None;
            return;
        }
        let requests = cx.global::<AppCore>().request(calls::TeamRequests {
            account: Username(account),
            id: TeamId(team.id),
        });
        self.view.requests_loading.load_reply(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.requests_loading,
            requests,
            |this, answer, _| match answer {
                Ok(Reply::Done(requests)) => this.view.requests = Some(requests),
                // Asked to reconnect: `needs_reconnect` says so.
                Ok(_) => {}
                Err(_) => this.view.requests = None,
            },
        );
    }

    /// One page (from 0) of the messages the open team's leaders sent.
    fn load_team_updates(&mut self, page: usize, cx: &mut Context<Self>) {
        let (Some(id), Some(account)) = (self.view.id.clone(), Self::account(cx)) else {
            return;
        };
        self.view.updates_page = page;
        let updates = cx.global::<AppCore>().request(calls::TeamUpdates {
            account: Username(account),
            team: Some(TeamId(id)),
            page: Some(Bounded(page as u64 + 1)),
        });
        self.view.updates_loading.load_reply(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.updates_loading,
            updates,
            |this, answer, _| match answer {
                Ok(Reply::Done(updates)) => this.view.updates = Some(updates),
                // Asked to reconnect: `needs_reconnect` says so.
                Ok(_) => {}
                Err(_) => this.view.updates = None,
            },
        );
    }

    /// Sends a write about the open team, `key` naming it while it waits. Its answer counts only
    /// while that team is still open: `done` gets what Lichess answered, a login to renew asks to
    /// reconnect, and a failure is logged and said.
    fn write<T: 'static>(
        &mut self,
        key: String,
        request: impl Future<Output = Result<Reply<T>, CoreError>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(id) = self.view.id.clone() else {
            return;
        };
        if !self.view.pending.insert(key.clone()) {
            return;
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            this.update_in(cx, |this, window, cx| {
                let current = this.view.id.as_deref() == Some(id.as_str());
                if current {
                    this.view.pending.remove(&key);
                }
                if current && crate::loading::needs_reconnect(&answer) {
                    this.view.loading.show_reconnect();
                }
                match answer {
                    Ok(Reply::Done(value)) if current => done(this, value, window, cx),
                    Ok(_) => {}
                    Err(cause) => {
                        let message = crate::loading::failure("teams", &cause);
                        window.push_notification(Notification::error(message), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Join: at once for a team anyone may join; one whose leaders review who joins asks for a
    /// message first.
    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(team), Some(account)) = (self.view.team.clone(), Self::account(cx)) else {
            return;
        };
        if !team.open {
            self.open_join(team, account, None, window, cx);
            return;
        }
        let join = cx.global::<AppCore>().request(calls::JoinTeam {
            account: Username(account.clone()),
            id: TeamId(team.id.clone()),
            message: None,
            password: None,
        });
        let id = team.id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = join.await;
            this.update_in(cx, |this, window, cx| {
                if this.view.id.as_deref() != Some(id.as_str()) {
                    return;
                }
                this.view.pending.remove("join");
                if crate::loading::needs_reconnect(&answer) {
                    this.view.loading.show_reconnect();
                }
                match answer {
                    Ok(Reply::Done(_)) => this.joined(false, window, cx),
                    Ok(_) => {}
                    // A team with a password refuses a join without it: ask for it.
                    Err(cause) => {
                        let error = crate::loading::failure("teams", &cause);
                        this.open_join(team, account, Some(error.into()), window, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        self.view.pending.insert("join".into());
        cx.notify();
    }

    fn open_join(
        &mut self,
        team: LichessTeam,
        account: String,
        error: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = cx.entity().downgrade();
        let name = team.name.clone();
        let dialog = cx.new(|cx| JoinDialog::new(page, account, team, error, window, cx));
        crate::widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title(format!("Join {name}"))
                .w(px(480.))
                .child(dialog.clone())
        });
    }

    /// The account joined the open team (`requested`: asked to, for its leaders to review).
    pub(super) fn joined(&mut self, requested: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(team) = &mut self.view.team else {
            return;
        };
        let note = if requested {
            team.requested = Some(true);
            format!("Request sent to {}", team.name)
        } else {
            team.joined = Some(true);
            format!("You joined {}", team.name)
        };
        window.push_notification(note, cx);
        if let Some(id) = self.view.id.clone() {
            self.load_team(&id, cx);
        }
        cx.notify();
    }

    fn ask_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(team), Some(account)) = (self.view.team.clone(), Self::account(cx)) else {
            return;
        };
        let page = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            format!("Leave {}?", team.name),
            format!("@{account} leaves the team on Lichess."),
            "Leave",
            move |window, cx| {
                page.update(cx, |page, cx| page.leave(window, cx)).ok();
            },
        );
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(account)) = (self.view.id.clone(), Self::account(cx)) else {
            return;
        };
        let leave = cx.global::<AppCore>().request(calls::LeaveTeam {
            account: Username(account),
            id: TeamId(id.clone()),
        });
        self.write(
            "leave".into(),
            leave,
            window,
            cx,
            move |this, _, window, cx| {
                if let Some(team) = &mut this.view.team {
                    team.joined = Some(false);
                    window.push_notification(format!("You left {}", team.name), cx);
                }
                this.load_team(&id, cx);
            },
        );
    }

    fn answer_request(
        &mut self,
        name: String,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(id), Some(account)) = (self.view.id.clone(), Self::account(cx)) else {
            return;
        };
        let answer = cx.global::<AppCore>().request(calls::AnswerTeamRequest {
            account: Username(account),
            id: TeamId(id),
            username: Username(name.clone()),
            accept,
        });
        let key = format!("request:{}", name.to_lowercase());
        self.write(key, answer, window, cx, move |this, _, _, cx| {
            if let Some(requests) = &mut this.view.requests {
                requests.retain(|request| !request.name.eq_ignore_ascii_case(&name));
            }
            if accept {
                this.load_members(cx);
            }
        });
    }

    fn ask_kick(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(team) = self.view.team.clone() else {
            return;
        };
        let page = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            format!("Remove @{name}?"),
            format!("@{name} leaves {} on Lichess.", team.name),
            "Remove",
            move |window, cx| {
                let name = name.clone();
                page.update(cx, |page, cx| page.kick(name, window, cx)).ok();
            },
        );
    }

    fn kick(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(account)) = (self.view.id.clone(), Self::account(cx)) else {
            return;
        };
        let kick = cx.global::<AppCore>().request(calls::KickTeamMember {
            account: Username(account),
            id: TeamId(id),
            username: Username(name.clone()),
        });
        let key = format!("kick:{}", name.to_lowercase());
        self.write(key, kick, window, cx, move |this, _, _, _| {
            if let Some(members) = &mut this.view.members {
                members.retain(|member| !member.name.eq_ignore_ascii_case(&name));
            }
            if let Some(team) = &mut this.view.team {
                team.nb_members = team.nb_members.saturating_sub(1);
            }
        });
    }

    fn open_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(team), Some(account)) = (self.view.team.clone(), Self::account(cx)) else {
            return;
        };
        let dialog = cx.new(|cx| MessageMembersDialog::new(account, team, window, cx));
        let field = dialog.read(cx).text.clone();
        crate::widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title("Message members")
                .w(px(480.))
                .child(dialog.clone())
        });
        window.defer(cx, move |window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx));
        });
    }

    pub(super) fn team_view(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let back = h_flex().child(
            Button::new("teams-back")
                .ghost()
                .icon(icon("arrow-left"))
                .label("All teams")
                .on_click(cx.listener(|this, _, _, cx| this.close_team(cx))),
        );
        let account = Self::account(cx);
        let reconnect = self.view.needs_reconnect().then(|| {
            crate::widgets::reconnect_banner(
                "teams-reconnect",
                format!(
                    "Connect @{} again to allow taking part in teams",
                    account.as_deref().unwrap_or_default()
                ),
                false,
            )
        });
        let Some(team) = self.view.team.clone() else {
            let body = match self.view.loading.error() {
                Some(error) => widgets::card(palette)
                    .child(widgets::retry_line(
                        "teams-team-retry",
                        error.clone(),
                        palette.error,
                        cx.listener(|this, _, _, cx| {
                            if let Some(id) = this.view.id.clone() {
                                this.load_team(&id, cx);
                            }
                        }),
                    ))
                    .into_any_element(),
                None => widgets::card(palette)
                    .child(widgets::loading_rows(
                        "teams-team-loading",
                        "Loading…",
                        4,
                        palette,
                    ))
                    .into_any_element(),
            };
            return v_flex()
                .gap(px(16.))
                .child(back)
                .child(body)
                .into_any_element();
        };
        let leader = leads(&team, account.as_deref());
        v_flex()
            .gap(px(16.))
            .child(back)
            .children(reconnect)
            .child(self.header_card(&team, account.as_deref(), leader, cx, palette))
            .when(leader, |view| view.child(self.requests_card(cx, palette)))
            .when(team.joined == Some(true), |view| {
                view.child(self.team_updates_card(cx, palette))
            })
            .child(self.events_card(cx, palette))
            .child(self.members_card(account.as_deref(), leader, cx, palette))
            .into_any_element()
    }

    fn header_card(
        &self,
        team: &LichessTeam,
        account: Option<&str>,
        leader: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let mut facts = vec![members(team.nb_members)];
        if !team.leaders.is_empty() {
            let names: Vec<String> = team.leaders.iter().map(|name| format!("@{name}")).collect();
            facts.push(format!("Led by {}", names.join(", ")));
        }
        let mut actions = Vec::new();
        if account.is_some() {
            if team.joined == Some(true) {
                actions.push(
                    Button::new("teams-leave")
                        .outline()
                        .icon(icon("log-out"))
                        .label("Leave")
                        .loading(self.view.pending.contains("leave"))
                        .on_click(cx.listener(|this, _, window, cx| this.ask_leave(window, cx)))
                        .into_any_element(),
                );
            } else if team.requested == Some(true) {
                actions.push(
                    div()
                        .id("teams-requested")
                        .test_support()
                        .aria_label("Request sent")
                        .child(widgets::badge("Request sent", Look::Primary, palette))
                        .into_any_element(),
                );
            } else {
                actions.push(
                    Button::new("teams-join")
                        .primary()
                        .icon(icon("log-in"))
                        .label("Join")
                        .loading(self.view.pending.contains("join"))
                        .disabled(self.view.pending.contains("join"))
                        .on_click(cx.listener(|this, _, window, cx| this.join(window, cx)))
                        .into_any_element(),
                );
            }
        }
        if leader {
            actions.push(
                Button::new("teams-message")
                    .outline()
                    .icon(icon("send"))
                    .label("Message members")
                    .on_click(cx.listener(|this, _, window, cx| this.open_message(window, cx)))
                    .into_any_element(),
            );
        }
        widgets::card(palette)
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.highlighted)
                    .child(team.name.clone()),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(palette.text_muted)
                    .child(facts.join(" · ")),
            )
            .children(team.description.as_deref().map(|text| {
                div()
                    .text_size(px(13.))
                    .line_height(relative(1.5))
                    .child(shown_description(text))
            }))
            .when(!actions.is_empty(), |card| {
                card.child(
                    h_flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .pt(px(4.))
                        .children(actions),
                )
            })
    }

    fn requests_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let card = widgets::card(palette)
            .gap(px(8.))
            .child(widgets::heading("Join requests", palette));
        widgets::loaded_list(
            card,
            (
                self.view.requests.as_ref(),
                self.view.requests_loading.error(),
            ),
            (
                "teams-requests-retry",
                cx.listener(|this, _, _, cx| this.load_member_parts(cx)),
            ),
            self.view
                .requests_loading
                .busy()
                .then(|| widgets::loading_rows("teams-requests-loading", "Loading…", 2, palette)),
            ("No requests", |requests| requests.is_empty()),
            |card, requests| {
                card.child(
                    v_flex().gap(px(4.)).children(
                        requests
                            .iter()
                            .enumerate()
                            .map(|(index, request)| self.request_row(index, request, cx, palette)),
                    ),
                )
            },
            palette,
        )
    }

    fn request_row(
        &self,
        index: usize,
        request: &TeamJoinRequest,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let name = request.name.clone();
        let waiting = self
            .view
            .pending
            .contains(&format!("request:{}", name.to_lowercase()));
        let (accept, decline) = (name.clone(), name.clone());
        v_flex()
            .gap(px(2.))
            .py(px(6.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(player_link(("teams-request-name", index), &name, palette))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(palette.text_muted)
                            .truncate()
                            .child(ago(request.date)),
                    )
                    .child(
                        Button::new(("teams-accept", index))
                            .small()
                            .primary()
                            .icon(icon("check"))
                            .label("Accept")
                            .disabled(waiting)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.answer_request(accept.clone(), true, window, cx)
                            })),
                    )
                    .child(
                        Button::new(("teams-decline", index))
                            .small()
                            .ghost()
                            .icon(icon("x"))
                            .label("Decline")
                            .disabled(waiting)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.answer_request(decline.clone(), false, window, cx)
                            })),
                    ),
            )
            .children(request.message.clone().map(|message| {
                div()
                    .text_size(px(13.))
                    .text_color(palette.text_muted)
                    .child(message)
            }))
            .into_any_element()
    }

    fn team_updates_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let card = widgets::card(palette)
            .gap(px(8.))
            .child(widgets::heading("Messages", palette));
        widgets::loaded_list(
            card,
            (
                self.view.updates.as_ref(),
                self.view.updates_loading.error(),
            ),
            (
                "teams-team-updates-retry",
                cx.listener(|this, _, _, cx| this.load_team_updates(this.view.updates_page, cx)),
            ),
            self.view.updates_loading.busy().then(|| {
                widgets::loading_rows("teams-team-updates-loading", "Loading…", 2, palette)
            }),
            ("No messages", |updates| updates.updates.is_empty()),
            |card, updates| {
                card.child(v_flex().children(updates.updates.iter().enumerate().map(
                    |(index, update)| update_row(("teams-team-update", index), update, palette),
                )))
                .when(updates.pages > 1, |card| {
                    card.child(widgets::pager(
                        "teams-team-updates",
                        self.view.updates_page,
                        updates.pages as usize,
                        cx.listener(|this, page: &usize, _, cx| this.load_team_updates(*page, cx)),
                    ))
                })
            },
            palette,
        )
    }

    fn events_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let card = widgets::card(palette)
            .gap(px(8.))
            .child(widgets::heading("Tournaments", palette));
        widgets::loaded_list(
            card,
            (self.view.events.as_ref(), self.view.events_loading.error()),
            (
                "teams-events-retry",
                cx.listener(|this, _, _, cx| {
                    if let Some(id) = this.view.id.clone() {
                        this.load_team(&id, cx);
                    }
                }),
            ),
            Some(widgets::loading_rows(
                "teams-events-loading",
                "Loading…",
                2,
                palette,
            )),
            ("No tournaments", |events| events.is_empty()),
            |card, events| {
                card.child(
                    v_flex().children(events.iter().enumerate().map(|(index, event)| {
                        let (system, id) = (event.system, event.id.clone());
                        kchess_ui_board::event_rows::event_row(
                            ("teams-event", index),
                            event,
                            None,
                            move |window, cx| {
                                let id = id.clone();
                                follow(Link::Tournament { system, id }, window, cx)
                            },
                            palette,
                        )
                    })),
                )
            },
            palette,
        )
    }

    fn members_card(
        &self,
        account: Option<&str>,
        leader: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let card = widgets::card(palette)
            .gap(px(8.))
            .child(widgets::heading("Members", palette));
        widgets::loaded_list(
            card,
            (
                self.view.members.as_ref(),
                self.view.members_loading.error(),
            ),
            (
                "teams-members-retry",
                cx.listener(|this, _, _, cx| this.load_members(cx)),
            ),
            Some(widgets::loading_rows(
                "teams-members-loading",
                "Loading…",
                4,
                palette,
            )),
            ("No members to show", |list| list.is_empty()),
            |card, list| {
                let pages = list.len().div_ceil(MEMBERS_PAGE);
                let page = self.view.members_page.min(pages.saturating_sub(1));
                let shown = list.iter().skip(page * MEMBERS_PAGE).take(MEMBERS_PAGE);
                card.child(v_flex().children(shown.enumerate().map(|(index, member)| {
                    let removable =
                        leader && account.is_some_and(|me| !me.eq_ignore_ascii_case(&member.name));
                    self.member_row(index, member, removable, cx, palette)
                })))
                .when(pages > 1, |card| {
                    card.child(widgets::pager(
                        "teams-members",
                        page,
                        pages,
                        cx.listener(|this, page: &usize, _, cx| {
                            this.view.members_page = *page;
                            cx.notify();
                        }),
                    ))
                })
            },
            palette,
        )
    }

    fn member_row(
        &self,
        index: usize,
        member: &TeamMember,
        removable: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let name = member.name.clone();
        let waiting = self
            .view
            .pending
            .contains(&format!("kick:{}", name.to_lowercase()));
        h_flex()
            .id(("teams-member", index))
            .test_support()
            .gap(px(8.))
            .py(px(4.))
            .child(player_link(("teams-member-name", index), &name, palette))
            .children(
                member
                    .title
                    .clone()
                    .map(|title| widgets::badge(title, Look::Primary, palette)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .text_color(palette.text_muted)
                    .truncate()
                    .children(member.joined_at.map(|at| format!("Joined {}", ago(at)))),
            )
            .when(removable, |row| {
                row.child(
                    Button::new(("teams-kick", index))
                        .small()
                        .ghost()
                        .icon(icon("user-x"))
                        .accessibility_label(format!("Remove @{name}"))
                        .disabled(waiting)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.ask_kick(name.clone(), window, cx)
                        })),
                )
            })
            .into_any_element()
    }
}

/// A player's name that opens them on the Players page.
fn player_link(id: (&'static str, usize), name: &str, palette: &Palette) -> AnyElement {
    let shown = format!("@{name}");
    let name = name.to_string();
    div()
        .id(id)
        .test_support()
        .role(Role::Link)
        .keyboard_focus(palette.primary)
        .aria_label(shown.clone())
        .min_w_0()
        .flex_shrink_0()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .truncate()
        .cursor_pointer()
        .pressable_link()
        .on_click(move |_, window, cx| {
            kchess_ui_board::player_search::open_player(&name, window, cx)
        })
        .child(shown)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::TeamView;

    /// A write that asks to reconnect is said through the team's own `Loading`, and opening
    /// another team forgets it.
    #[test]
    fn a_writes_reconnect_shows_until_another_team_opens() {
        let mut view = TeamView::default();
        view.reset(Some("chess-club".into()));
        assert!(!view.needs_reconnect());
        view.loading.show_reconnect();
        assert!(view.needs_reconnect());
        view.reset(Some("other-club".into()));
        assert!(!view.needs_reconnect());
    }
}
