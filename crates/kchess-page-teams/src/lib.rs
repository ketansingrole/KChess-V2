//! The Teams page: the Lichess teams of the active account first, the messages their leaders
//! sent, and finding teams by name (the most popular while the search is empty); a team opens with
//! its description, leaders, events, members and messages, where you join or leave it, and a
//! leader answers join requests, removes members and messages every member.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

// The app's services, the design system and the board, under the names this page's modules use.
use kchess_ui::theme;
use kchess_ui_app::{accounts, core, loading};
use kchess_ui_board::widgets;

mod dialogs;
mod team;

use crate::loading::Loading;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, TeamQuery, Username};
use kchess_contracts::types::{LichessTeam, Reply, TeamList, TeamUpdate, TeamUpdatePage};
use kchess_ui_nav::page::{NavGroup, Page, PageInfo, PageView};

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::core::AppCore;
use crate::theme::{Palette, radii};
use crate::widgets::KeyboardFocus as _;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, side_padding};
use team::TeamView;

pub struct TeamsPage {
    search: Entity<InputState>,
    /// The search the found teams answer, and their page from 0.
    searched: String,
    found_page: usize,
    found: Option<TeamList>,
    found_loading: Loading,
    /// The active account's teams, for that account.
    mine: Option<(String, Vec<LichessTeam>)>,
    mine_loading: Loading,
    /// The messages from the account's teams, a page at a time from 0.
    updates: Option<TeamUpdatePage>,
    updates_page: usize,
    updates_loading: Loading,
    /// The account must connect again to read its teams' messages.
    /// The team open in place of the lists, when one is.
    view: TeamView,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for TeamsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// "42 members".
fn members(count: u64) -> String {
    widgets::format_counted(count as f64, "member", "members")
}

/// "5 min ago", for a message or a request.
fn ago(millis: i64) -> String {
    widgets::time_ago(millis as f64, kchess_games::now_ms() as f64)
}

/// A team as a row that opens it: its name, and how many members it has.
fn team_row(
    id: impl Into<ElementId>,
    team: &LichessTeam,
    open: impl Fn(&mut Window, &mut App) + 'static,
    palette: &Palette,
) -> AnyElement {
    let count = members(team.nb_members);
    h_flex()
        .id(id)
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(format!("{}, {count}", team.name))
        .gap(px(10.))
        .px(px(8.))
        .py(px(6.))
        .rounded(radii::BOX)
        .cursor_pointer()
        .hover(|row| row.bg(palette.elevated))
        .on_click(move |_, window, cx| open(window, cx))
        .child(icon("people-team").size(px(20.)).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .child(team.name.clone()),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(13.))
                .text_color(palette.text_muted)
                .child(count),
        )
        .test_support()
        .into_any_element()
}

/// One message a leader sent: who, to which team and when, over its text.
fn update_row(id: impl Into<ElementId>, update: &TeamUpdate, palette: &Palette) -> AnyElement {
    let mut about = vec![format!("@{}", update.sender)];
    if let Some(team) = &update.team {
        about.push(team.name.clone());
    }
    about.push(ago(update.date));
    v_flex()
        .id(id)
        .test_support()
        .aria_label(format!("{}: {}", about.join(", "), update.text))
        .gap(px(2.))
        .py(px(6.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .truncate()
                .child(about.join(" · ")),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(palette.highlighted)
                .child(update.text.clone()),
        )
        .into_any_element()
}

impl TeamsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> TeamsPage {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search teams"));
        let accounts = crate::accounts::handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(
                &search,
                window,
                |this, search, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } => this.find(0, cx),
                    // Emptied, the field lists the most popular teams again.
                    InputEvent::Change
                        if search.read(cx).value().trim().is_empty()
                            && !this.searched.is_empty() =>
                    {
                        this.find(0, cx)
                    }
                    _ => {}
                },
            ),
            // Another account chosen: its teams and messages.
            cx.observe(&accounts, |this, _, cx| {
                let account = Self::account(cx);
                let shown = this.mine.as_ref().map(|(name, _)| name.clone());
                if account != shown && (this.mine.is_some() || this.mine_loading.busy()) {
                    this.load_account(cx);
                }
                cx.notify();
            }),
        ];
        TeamsPage {
            search,
            searched: String::new(),
            found_page: 0,
            found: None,
            found_loading: Loading::default(),
            mine: None,
            mine_loading: Loading::default(),
            updates: None,
            updates_page: 0,
            updates_loading: Loading::default(),
            view: TeamView::default(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn account(cx: &App) -> Option<String> {
        crate::accounts::handle(cx).read(cx).active(cx)
    }

    /// The page was shown: the account's teams and messages afresh, and the popular teams once.
    fn shown(&mut self, cx: &mut Context<Self>) {
        self.load_account(cx);
        if self.found.is_none() && !self.found_loading.busy() {
            self.find(0, cx);
        }
        if let Some(id) = self.view.id.clone() {
            self.load_team(&id, cx);
        }
    }

    /// The active account's teams and the first page of their messages; nothing without one.
    fn load_account(&mut self, cx: &mut Context<Self>) {
        let Some(account) = Self::account(cx) else {
            self.mine_loading.stop();
            self.updates_loading.stop();
            self.mine = None;
            self.updates = None;
            return;
        };
        let teams = cx.global::<AppCore>().request(calls::TeamsOf {
            username: Username(account.clone()),
        });
        self.mine_loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.mine_loading,
            teams,
            move |this, answer, _| match answer {
                Ok(teams) => this.mine = Some((account, teams)),
                Err(_) => this.mine = None,
            },
        );
        self.load_updates(0, cx);
    }

    /// One page (from 0) of the messages from the account's teams.
    fn load_updates(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(account) = Self::account(cx) else {
            return;
        };
        self.updates_page = page;
        let updates = cx.global::<AppCore>().request(calls::TeamUpdates {
            account: Username(account),
            team: None,
            page: Some(Bounded(page as u64 + 1)),
        });
        self.updates_loading.load_reply(
            cx,
            "teams",
            |this: &mut Self| &mut this.updates_loading,
            updates,
            |this, answer, _| {
                this.updates = match answer {
                    Ok(Reply::Done(updates)) => Some(updates),
                    _ => None,
                };
            },
        );
    }

    /// The teams the search names, or the most popular while it is empty: page `page` from 0.
    fn find(&mut self, page: usize, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_string();
        if text != self.searched {
            self.found = None;
        }
        self.searched = text.clone();
        self.found_page = page;
        let found = cx.global::<AppCore>().request(calls::SearchTeams {
            text: (!text.is_empty()).then_some(TeamQuery(text)),
            page: Some(Bounded(page as u64 + 1)),
        });
        self.found_loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.found_loading,
            found,
            |this, answer, _| {
                if let Ok(found) = answer {
                    this.found = Some(found);
                }
            },
        );
        cx.notify();
    }

    /// Opens the team `id`, in place of the lists.
    pub(crate) fn show_team(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.view.id.as_deref() != Some(id) {
            self.view.reset(Some(id.to_string()));
        }
        self.load_team(id, cx);
        cx.notify();
    }

    /// Back to the lists, which are read again: a team joined or left there shows.
    fn close_team(&mut self, cx: &mut Context<Self>) {
        self.view.reset(None);
        self.load_account(cx);
        cx.notify();
    }

    fn mine_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Option<Div> {
        Self::account(cx)?;
        let card = widgets::card(palette)
            .gap(px(8.))
            .child(widgets::heading("Your teams", palette));
        let page = cx.entity().downgrade();
        let open = move |id: &str| {
            let (page, id) = (page.clone(), id.to_string());
            move |_: &mut Window, cx: &mut App| {
                page.update(cx, |page, cx| page.show_team(&id, cx)).ok();
            }
        };
        Some(widgets::loaded_list(
            card,
            (
                self.mine.as_ref().map(|(_, teams)| teams),
                self.mine_loading.error(),
            ),
            (
                "teams-mine-retry",
                cx.listener(|this, _, _, cx| this.load_account(cx)),
            ),
            // One line, the height of "You’re not in a team yet": two placeholder rows that
            // turned into it moved Messages and the search up 42px (Windows Stress, 2026-12-03).
            Some(
                widgets::loading("Loading…", palette)
                    .id("teams-mine-loading")
                    .test_support()
                    .role(Role::Status),
            ),
            ("You’re not in a team yet", |teams| teams.is_empty()),
            |card, teams| {
                card.child(
                    v_flex().children(teams.iter().enumerate().map(|(index, team)| {
                        team_row(("teams-mine", index), team, open(&team.id), palette)
                    })),
                )
            },
            palette,
        ))
    }

    fn updates_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Option<Div> {
        let account = Self::account(cx)?;
        let card = widgets::card(palette)
            .gap(px(8.))
            .child(widgets::heading("Messages", palette));
        if self.updates_loading.needs_reconnect() {
            return Some(card.child(crate::widgets::reconnect_banner(
                "teams-updates-reconnect",
                format!("Connect @{account} again to allow reading your teams’ messages"),
                false,
            )));
        }
        Some(widgets::loaded_list(
            card,
            (self.updates.as_ref(), self.updates_loading.error()),
            (
                "teams-updates-retry",
                cx.listener(|this, _, _, cx| this.load_updates(this.updates_page, cx)),
            ),
            Some(widgets::loading_rows(
                "teams-updates-loading",
                "Loading…",
                2,
                palette,
            )),
            ("No messages", |updates| updates.updates.is_empty()),
            |card, updates| {
                card.child(v_flex().children(
                    updates.updates.iter().enumerate().map(|(index, update)| {
                        update_row(("teams-update", index), update, palette)
                    }),
                ))
                .when(updates.pages > 1, |card| {
                    card.child(widgets::pager(
                        "teams-updates",
                        self.updates_page,
                        updates.pages as usize,
                        cx.listener(|this, page: &usize, _, cx| this.load_updates(*page, cx)),
                    ))
                })
            },
            palette,
        ))
    }

    fn found_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let card = widgets::card(palette).gap(px(8.)).child(widgets::heading(
            if self.searched.is_empty() {
                "Popular teams"
            } else {
                "Teams found"
            },
            palette,
        ));
        let page = cx.entity().downgrade();
        let open = move |id: &str| {
            let (page, id) = (page.clone(), id.to_string());
            move |_: &mut Window, cx: &mut App| {
                page.update(cx, |page, cx| page.show_team(&id, cx)).ok();
            }
        };
        widgets::loaded_list(
            card,
            (self.found.as_ref(), self.found_loading.error()),
            (
                "teams-found-retry",
                cx.listener(|this, _, _, cx| this.find(this.found_page, cx)),
            ),
            Some(widgets::loading_rows(
                "teams-found-loading",
                "Loading…",
                4,
                palette,
            )),
            ("No teams found", |found| found.teams.is_empty()),
            |card, found| {
                card.child(v_flex().children(found.teams.iter().enumerate().map(
                    |(index, team)| team_row(("teams-found", index), team, open(&team.id), palette),
                )))
                .when(found.pages > 1, |card| {
                    card.child(widgets::pager(
                        "teams-found",
                        self.found_page,
                        found.pages as usize,
                        cx.listener(|this, page: &usize, _, cx| this.find(*page, cx)),
                    ))
                })
            },
            palette,
        )
    }
}

impl Render for TeamsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let body = if self.view.id.is_some() {
            self.team_view(window, cx, &palette)
        } else {
            let search = widgets::search_input(&self.search, "Search teams");
            v_flex()
                .gap(px(16.))
                .child(kchess_ui_board::player_search::centred_search(search, None))
                .children(self.mine_card(cx, &palette))
                .children(self.updates_card(cx, &palette))
                .child(self.found_card(cx, &palette))
                .into_any_element()
        };
        div()
            .id("teams-page")
            .test_support()
            .track_focus(&self.focus)
            // Escape goes back to the lists from a team, while no text field has the keys.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.view.id.is_some()
                    && kchess_ui::keys::page_has_keys(&this.focus, window, cx)
                    && widgets::is_escape(event)
                {
                    this.close_team(cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(px(16.))
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(body),
            )
    }
}

impl PageView for TeamsPage {
    const INFO: PageInfo = PageInfo {
        page: Page::Teams,
        label: "Teams",
        short: "Teams",
        icon: "people-team",
        group: Some(NavGroup::Lichess),
        keywords: "team club members join",
    };

    type Action = std::convert::Infallible;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        TeamsPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, again: bool, _window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |page, cx| page.shown(cx));
        }
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.search.clone()]
    }
}

/// The team `id`'s page.
#[cfg(any(test, feature = "test-support"))]
pub fn open_team(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    kchess_ui_nav::shell::show::<TeamsPage>(window, cx, move |page, _, cx| page.show_team(&id, cx));
}

#[cfg(test)]
mod tests;
