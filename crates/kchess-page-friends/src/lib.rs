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

use kchess_hack as _;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use kchess_contracts::calls;
use kchess_contracts::check::{FriendList, PresenceUsers, Username};
use kchess_contracts::types::{
    Account, FollowedUser, FollowingProblem, FollowingReport, GameRecord, LichessUser,
    TimelineEntry, UserPresence,
};
use kchess_ui_app::loading::{Epoch, Loading};
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::{ActionInfo, Page, PageAction, PageView};
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;

use kchess_ui::icon;
use kchess_ui::theme::{Palette, radii};
use kchess_ui_app::accounts::{self, Accounts, AccountsHandle};
use kchess_ui_app::core::AppCore;
use kchess_ui_app::{network, timer};
use kchess_ui_board::widgets::Pressable as _;
use kchess_ui_board::widgets::{self, KeyboardFocus as _, Look};
use kchess_ui_data::activity;
use kchess_ui_data::player_search::{self, NameField};
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, side_padding};

mod import;
use import::ImportDialog;

#[cfg(test)]
mod tests;

const PRESENCE_CHUNK: usize = 50;
const PROFILES_CHUNK: usize = 1000;
const PRESENCE_EVERY: Duration = Duration::from_secs(20);
const PROFILE_FRESH_MS: f64 = 3_600_000.;
const PROFILES_EVERY: Duration = Duration::from_secs(300);

const TIMELINE_FIRST: usize = 12;
const TIMELINE_MORE: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Follow,
    Import,
    Sync,
}

fn sync_all(window: &mut Window, cx: &mut App) {
    accounts::handle(cx).update(cx, |accounts, cx| accounts.sync(None, window, cx));
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static PROFILE_READS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static READS_STARTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(any(test, feature = "test-support"))]
fn note(line: String) {
    PROFILE_READS.with_borrow_mut(|reads| reads.push(line));
}

pub struct FriendsPage {
    input: Entity<InputState>,
    names: player_search::NameMatches,
    profiles: HashMap<String, LichessUser>,
    profiles_asked: Option<std::time::Instant>,
    status: HashMap<String, UserPresence>,
    presence_polls: Epoch,
    order: Option<Vec<String>>,
    loading: bool,
    profiles_work: Option<Task<()>>,
    profiles_everyone: bool,
    versus: BTreeMap<String, GameRecord>,
    versus_reads: Epoch,
    followed: usize,
    importer: Option<Entity<ImportDialog>>,
    timeline: Option<Vec<TimelineEntry>>,
    timeline_loading: Loading,
    timeline_shown: usize,
    focus: FocusHandle,
    rows: ListState,
    _poll: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for FriendsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn key(name: &str) -> String {
    name.to_lowercase()
}

fn rank(name: &str, status: &HashMap<String, UserPresence>) -> u8 {
    match status.get(&key(name)) {
        Some(presence) if presence.playing => 0,
        Some(presence) if presence.online => 1,
        _ => 2,
    }
}

fn ago(millis: f64) -> String {
    widgets::time_ago(millis, kchess_games::now_ms() as f64)
}

impl FriendsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> FriendsPage {
        kchess_ui_app::prefs::observe(cx, |prefs| prefs.players_recent.clone());
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::friends::LICHESS_USERNAME,
                window,
                cx,
            )
        });
        let accounts = accounts::handle(cx);
        let subscriptions = vec![
            player_search::follow_name_field(
                &input,
                |page: &mut Self| &mut page.names,
                true,
                window,
                cx,
                |this, field, window, cx| match field {
                    NameField::Entered(Some(name)) => this.pick(name, window, cx),
                    NameField::Entered(None) => {}
                    NameField::Changed => this.search_names(cx),
                },
            ),
            cx.observe(&accounts, |this, accounts, cx| {
                let count = accounts.read(cx).tracked().len();
                if count != this.followed {
                    this.followed = count;
                    this.load_profiles(text::friends::THE_PLAYERS_FOLLOWED_CHANGED.as_str(), cx);
                    this.refresh_status(cx);
                    this.load_timeline(cx);
                }
                this.load_versus(cx);
                cx.notify();
            }),
        ];
        let poll = timer::every(PRESENCE_EVERY, cx, |this, cx| {
            this.refresh_status(cx);
            true
        });
        FriendsPage {
            input,
            names: Default::default(),
            profiles: HashMap::new(),
            profiles_asked: None,
            profiles_work: None,
            profiles_everyone: false,
            status: HashMap::new(),
            presence_polls: Epoch::default(),
            order: None,
            loading: false,
            versus: BTreeMap::new(),
            versus_reads: Epoch::default(),
            followed: 0,
            importer: None,
            timeline: None,
            timeline_loading: Loading::default(),
            timeline_shown: TIMELINE_FIRST,
            focus: cx.focus_handle(),
            rows: widgets::long_list_state(),
            _poll: poll,
            _subscriptions: subscriptions,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn reload_profiles(&mut self, cx: &mut Context<Self>) {
        self.load_profiles("the test", cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn profile_reads() -> Vec<String> {
        PROFILE_READS.with_borrow(Clone::clone)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn loading_profiles(&self) -> bool {
        self.loading
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn online(&self, name: &str) -> bool {
        self.status
            .get(&key(name))
            .is_some_and(|presence| presence.online)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn import_error(&self, cx: &App) -> Option<String> {
        self.importer.as_ref()?.read(cx).error()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn import_problems(&self, cx: &App) -> Vec<String> {
        self.importer
            .as_ref()
            .map(|dialog| dialog.read(cx).problems())
            .unwrap_or_default()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn record(&self, name: &str) -> Option<String> {
        let versus = self.versus.get(&key(name))?;
        Some(format!("{}W {}L {}D", versus.win, versus.loss, versus.draw))
    }

    fn friends(cx: &App) -> Vec<Account> {
        accounts::handle(cx).read(cx).tracked()
    }

    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        self.order = None;
        if !self.status.is_empty() {
            self.sort(cx);
        }
        accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        self.load_profiles(text::friends::THE_PAGE_WAS_SHOWN.as_str(), cx);
        self.refresh_status(cx);
        self.load_versus(cx);
        self.load_timeline(cx);
    }

    fn load_timeline(&mut self, cx: &mut Context<Self>) {
        if Self::friends(cx).is_empty() || !network::online(cx) {
            self.timeline_loading.stop();
            self.timeline = None;
            return;
        }
        let timeline = cx.global::<AppCore>().lookup(calls::Timeline {});
        self.timeline_loading.load(
            cx,
            "friends",
            |this: &mut Self| &mut this.timeline_loading,
            timeline,
            |this, answer, _| {
                if let Ok(entries) = answer {
                    this.timeline = Some(entries);
                }
            },
        );
    }

    fn load_versus(&mut self, cx: &mut Context<Self>) {
        let turn = self.versus_reads.start();
        let overview = cx
            .global::<AppCore>()
            .request(calls::GameLibraryOverview {});
        kchess_ui_app::loading::fetch(cx, "friends", overview, move |this, overview, _| {
            if this.versus_reads.is_current(turn) {
                this.versus = overview.versus;
            }
        });
    }

    fn load_profiles(
        &mut self,
        #[cfg_attr(not(any(test, feature = "test-support")), expect(unused_variables))]
        cause: &'static str,
        cx: &mut Context<Self>,
    ) {
        #[cfg(any(test, feature = "test-support"))]
        let read = {
            let read = text::friends::page_read(
                &cx.entity_id(),
                READS_STARTED.replace(READS_STARTED.get() + 1),
            );
            note(format!("{read}: {cause}"));
            read
        };
        let names: Vec<String> = Self::friends(cx)
            .into_iter()
            .map(|friend| friend.username)
            .collect();
        if names.is_empty() {
            return;
        }
        let everyone = self
            .profiles_asked
            .is_none_or(|asked| asked.elapsed() >= PROFILES_EVERY)
            || (self.loading && self.profiles_everyone);
        self.profiles_everyone = everyone;
        if everyone {
            self.profiles_asked = Some(std::time::Instant::now());
        }
        self.loading = true;
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        self.profiles_work = Some(cx.spawn(async move |this, cx| {
            let mut fresh = HashSet::new();
            for name in &names {
                #[cfg(any(test, feature = "test-support"))]
                note(text::friends::asks_for_the_saved_profile_of(&read, name));
                if let Some(saved) = core
                    .request(calls::build(|| {
                        Ok(calls::CachedProfile {
                            username: Username::new(name.clone())?,
                        })
                    }))
                    .await
                    .warn_on_err()
                    && let Some(profile) = saved.profile
                {
                    let recent = saved.profile_fetched_at.is_some_and(|at| {
                        kchess_games::now_ms() as f64 - (at as f64) < PROFILE_FRESH_MS
                    });
                    if recent && !everyone {
                        fresh.insert(key(name));
                    }
                    this.update(cx, |this, cx| {
                        this.profiles.entry(key(name)).or_insert(profile);
                        cx.notify();
                    })
                    .ok();
                }
            }
            let stale: Vec<String> = names
                .iter()
                .filter(|name| !fresh.contains(&key(name)))
                .cloned()
                .collect();
            for chunk in stale.chunks(PROFILES_CHUNK) {
                #[cfg(any(test, feature = "test-support"))]
                note(text::friends::asks_lichess_for(&read, format!("{chunk:?}")));
                if let Some(users) = core
                    .request(calls::build(|| {
                        Ok(calls::Profiles {
                            usernames: FriendList::new(chunk.to_vec())?,
                        })
                    }))
                    .await
                    .warn_on_err()
                {
                    this.update(cx, |this, cx| {
                        for user in users.into_iter().filter(|user| !user.username.is_empty()) {
                            this.profiles.insert(key(&user.username), user);
                        }
                        cx.notify();
                    })
                    .ok();
                }
            }
            #[cfg(any(test, feature = "test-support"))]
            note(text::friends::ends(&read));
            this.update(cx, |this, cx| {
                this.loading = false;
                accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
                cx.notify();
            })
            .ok();
        }));
    }

    fn refresh_status(&mut self, cx: &mut Context<Self>) {
        let names: Vec<String> = Self::friends(cx)
            .into_iter()
            .map(|friend| friend.username)
            .collect();
        let core = cx.global::<AppCore>().clone();
        let turn = self.presence_polls.start();
        for chunk in names.chunks(PRESENCE_CHUNK) {
            let presence = core.request(calls::build(|| {
                Ok(calls::Presence {
                    usernames: PresenceUsers::new(chunk.to_vec())?,
                })
            }));
            kchess_ui_app::loading::fetch(cx, "friends", presence, move |this, report, cx| {
                if this.presence_polls.is_current(turn) {
                    this.presence_arrived(report.users, cx);
                }
            });
        }
    }

    pub(crate) fn presence_arrived(
        &mut self,
        users: impl IntoIterator<Item = (String, UserPresence)>,
        cx: &mut Context<Self>,
    ) {
        for (name, presence) in users {
            self.status.insert(key(&name), presence);
        }
        if self.order.is_none() {
            self.sort(cx);
        }
    }

    fn sort(&mut self, cx: &App) {
        let mut friends = Self::friends(cx);
        friends.sort_by_key(|friend| rank(&friend.username, &self.status));
        self.order = Some(friends.iter().map(|friend| key(&friend.username)).collect());
    }

    fn search_names(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        self.names
            .search(&typed, None, |page: &mut Self| &mut page.names, cx);
    }

    fn pick(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.names.clear();
        self.input
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.follow(window, cx);
        cx.notify();
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.input.read(cx).value().trim().to_string();
        if name.is_empty() || accounts::handle(cx).read(cx).busy {
            return;
        }
        let input = self.input.clone();
        let page = cx.entity().downgrade();
        accounts::handle(cx).update(cx, |accounts, cx| {
            accounts.follow(name, window, cx, move |added, window, cx| {
                if added {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                    page.update(cx, |page, cx| {
                        page.load_profiles(text::friends::A_FOLLOW_ENDED.as_str(), cx);
                        page.refresh_status(cx);
                    })
                    .ok();
                }
            })
        });
    }

    fn ask_remove(name: String, games: f64, stored: f64, window: &mut Window, cx: &mut App) {
        let account = accounts::handle(cx).read(cx).active(cx);
        let (count, size) = (text::Count::of(games), widgets::format_bytes(stored));
        let description = match account.as_ref() {
            Some(account) => {
                text::friends::remove_description_unfollow(&name, count, &size, account)
            }
            None => text::friends::remove_description(&name, count, &size),
        };
        widgets::confirm_danger(
            window,
            cx,
            text::friends::STOP_FOLLOWING_THIS_PLAYER,
            description,
            text::friends::REMOVE,
            move |window, cx| {
                let name = name.clone();
                accounts::handle(cx).update(cx, |accounts, cx| accounts.remove(name, window, cx));
            },
        );
    }

    fn ask_clear(name: String, games: f64, stored: f64, window: &mut Window, cx: &mut App) {
        let description = text::friends::deletes_s_stored_games_and_cached(
            &name,
            widgets::format_count(games),
            widgets::format_bytes(stored),
        );
        widgets::confirm_danger(
            window,
            cx,
            text::friends::CLEAR_THIS_PLAYERS_SYNCED_DATA,
            description,
            text::friends::CLEAR_DATA,
            move |window, cx| {
                let name = name.clone();
                accounts::handle(cx)
                    .update(cx, |accounts, cx| accounts.clear_data(name, window, cx));
            },
        );
    }

    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::Follow => self.follow(window, cx),
            Action::Import => self.open_import(window, cx),
            Action::Sync => sync_all(window, cx),
        }
    }

    fn open_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = cx.new(|cx| ImportDialog::new(window, cx));
        self.importer = Some(dialog.clone());
        widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title(text::friends::IMPORT_FOLLOWED_PLAYERS_FROM_LICHESS)
                .w(DialogSize::Medium)
                .child(dialog.clone())
        });
    }

    fn row(
        &self,
        friend: &Account,
        accounts: &Accounts,
        index: usize,
        palette: &Palette,
    ) -> AnyElement {
        let name = friend.username.clone();
        let profile = self.profiles.get(&key(&name)).cloned().unwrap_or_default();
        let presence = self.status.get(&key(&name)).cloned();
        let (games, stored) = accounts.stored(&name);
        let rating = |perf: &str| {
            profile
                .perfs
                .get(perf)
                .and_then(|perf| perf.rating)
                .map_or_else(|| "—".to_string(), |rating| rating.to_string())
        };
        let versus = self
            .versus
            .get(&key(&name))
            .map(|versus| format!("{}W {}L {}D", versus.win, versus.loss, versus.draw));
        let playing = presence.as_ref().is_some_and(|presence| presence.playing);
        let synced = friend.last_synced_at.map(|at| at as f64);
        let new_badge = profile.has_games_since(friend.synced_play_time).then(|| {
            div()
                .id(("friend-new-games", index))
                .test_support()
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(
                        text::friends::NEW_GAMES_TO_SYNC.text(),
                    )
                    .build(window, cx)
                })
                .child(widgets::badge(text::friends::NEW, Look::Primary, palette))
        });
        let cell = |width: f32| div().w(px(width)).text_center();
        h_flex()
            .id(("friend", index))
            .gap(space::M)
            .px(space::M)
            .py(space::S)
            .border_t_1()
            .border_color(palette.border)
            .text_size(font::BODY)
            .child(self.render_identity(&name, index, palette))
            .child(
                cell(60.)
                    .text_color(palette.text_muted)
                    .child(rating("bullet")),
            )
            .child(cell(60.).child(rating("blitz")))
            .child(cell(60.).child(rating("rapid")))
            .child(
                cell(70.)
                    .text_color(palette.text_muted)
                    .child(rating("classical")),
            )
            .child(cell(100.).child(versus.unwrap_or_else(|| "—".into())))
            .child(synced_column(
                games,
                stored,
                synced,
                new_badge.map(IntoElement::into_any_element),
                palette,
            ))
            .child(friend_actions(
                friend,
                index,
                playing,
                (games, stored),
                accounts.syncing(),
            ))
            .into_any_element()
    }

    fn render_identity(&self, name: &str, index: usize, palette: &Palette) -> Div {
        let profile = self.profiles.get(&key(name)).cloned().unwrap_or_default();
        let presence = self.status.get(&key(name)).cloned();
        let (label, dot) = match &presence {
            None => (text::friends::STATUS_UNKNOWN, palette.text_muted),
            Some(presence) if presence.playing => (text::friends::PLAYING_NOW, palette.success),
            Some(presence) if presence.online => (text::friends::ONLINE, palette.success),
            Some(_) => (text::OFFLINE, palette.border_accented),
        };
        let seen = presence
            .as_ref()
            .filter(|presence| !presence.online)
            .and(profile.seen_at)
            .map(|seen| text::friends::seen(ago(seen as f64)));
        h_flex()
            .flex_1()
            .min_w(px(180.))
            .gap(space::S)
            .child(widgets::initials(name, 30., palette))
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap(space::S)
                            .child(
                                div()
                                    .id(("friend-name", index))
                                    .test_support()
                                    .role(Role::Link)
                                    .keyboard_focus(palette.primary)
                                    .aria_label(format!("@{name}"))
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .cursor_pointer()
                                    .pressable_link()
                                    .on_click({
                                        let name = name.to_string();
                                        move |_, window, cx| {
                                            player_search::open_player(&name, window, cx)
                                        }
                                    })
                                    .child(format!("@{name}")),
                            )
                            .children(
                                profile
                                    .title
                                    .clone()
                                    .map(|title| widgets::badge(title, Look::Primary, palette)),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap(space::S)
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .child(div().size(px(7.)).rounded_full().bg(dot))
                            .child(label)
                            .children(seen),
                    ),
            )
    }
}

fn synced_column(
    games: f64,
    stored: f64,
    synced: Option<f64>,
    mut new_badge: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    v_flex()
        .w(px(130.))
        .when(games > 0., |column| {
            column
                .child(
                    h_flex()
                        .gap(space::S_NUDGE)
                        .child(text::games_count(text::Count::of(games)))
                        .children(new_badge.take()),
                )
                .child(widgets::caption(
                    match synced {
                        Some(at) => format!("{} · {}", widgets::format_bytes(stored), ago(at)),
                        None => widgets::format_bytes(stored),
                    },
                    palette,
                ))
        })
        .when(games <= 0., |column| match synced {
            Some(at) => column
                .child(
                    h_flex()
                        .gap(space::S_NUDGE)
                        .child(text::friends::NO_GAMES)
                        .children(new_badge.take()),
                )
                .child(widgets::caption(ago(at), palette)),
            None => column.child(widgets::caption(text::friends::NOT_SYNCED, palette)),
        })
}

fn friend_actions(
    friend: &Account,
    index: usize,
    playing: bool,
    (games, stored): (f64, f64),
    syncing: bool,
) -> Div {
    let name = friend.username.clone();
    let (watched, challenge_name, games_name, more_name) =
        (name.clone(), name.clone(), name.clone(), name.clone());
    h_flex()
        .w(px(218.))
        .justify_row_end()
        .gap(space::XS)
        .when(playing, |row| {
            row.child(
                Button::new(("friend-watch", index))
                    .small()
                    .outline()
                    .icon(icon("tv"))
                    .label(text::PAGE_WATCH)
                    .on_click(move |_, window, cx| {
                        follow(Link::WatchPlayer(watched.clone()), window, cx)
                    }),
            )
        })
        .child({
            let (name, on) = (name.clone(), friend.game_alerts);
            Button::new(("friend-alerts", index))
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .ghost()
                .icon(icon(if on { "bell-ring" } else { "bell" }))
                .accessibility_label(if on {
                    text::friends::STOP_ALERTS_WHEN_THEY_PLAY
                } else {
                    text::friends::ALERT_ME_WHEN_THEY_PLAY
                })
                .on_click(move |_, window, cx| {
                    let name = name.clone();
                    accounts::handle(cx).update(cx, |accounts, cx| {
                        accounts.set_game_alerts(name, !on, window, cx)
                    })
                })
        })
        .child(
            Button::new(("friend-challenge", index))
                .small()
                .ghost()
                .icon(icon("swords"))
                .label(text::friends::CHALLENGE)
                .on_click(move |_, window, cx| {
                    follow(Link::ChallengePlayer(challenge_name.clone()), window, cx)
                }),
        )
        .child(
            Button::new(("friend-games", index))
                .small()
                .ghost()
                .icon(icon("history"))
                .label(text::GAMES)
                .disabled(games <= 0.)
                .on_click(move |_, window, cx| {
                    follow(Link::LichessAccount(games_name.clone()), window, cx)
                }),
        )
        .child(
            Button::new(("friend-more", index))
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .ghost()
                .icon(icon("ellipsis"))
                .accessibility_label(text::friends::MORE_ACTIONS)
                .dropdown_menu(move |menu, _, _| {
                    more_menu(menu, &more_name, (games, stored), syncing)
                }),
        )
}

fn more_menu(menu: PopupMenu, name: &str, (games, stored): (f64, f64), syncing: bool) -> PopupMenu {
    let (sync_name, clear_name, remove_name) =
        (name.to_string(), name.to_string(), name.to_string());
    menu.item(
        PopupMenuItem::new(text::friends::SYNC)
            .icon(icon("refresh-cw"))
            .disabled(syncing)
            .on_click(move |_, window, cx| {
                let name = sync_name.clone();
                accounts::handle(cx)
                    .update(cx, |accounts, cx| accounts.sync(Some(name), window, cx))
            }),
    )
    .item(
        PopupMenuItem::new(text::friends::CLEAR_DATA)
            .icon(icon("eraser"))
            .disabled(games <= 0. && stored <= 0.)
            .on_click(move |_, window, cx| {
                FriendsPage::ask_clear(clear_name.clone(), games, stored, window, cx)
            }),
    )
    .separator()
    .item(
        PopupMenuItem::new(text::friends::REMOVE)
            .icon(icon("user-minus"))
            .on_click(move |_, window, cx| {
                FriendsPage::ask_remove(remove_name.clone(), games, stored, window, cx)
            }),
    )
}

impl FriendsPage {
    fn header_actions(
        &self,
        friends: &[Account],
        accounts: &Accounts,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let syncing = accounts.syncing();
        let new_games = friends
            .iter()
            .filter(|friend| {
                self.profiles
                    .get(&key(&friend.username))
                    .is_some_and(|profile| profile.has_games_since(friend.synced_play_time))
            })
            .count();
        let has_connected = !accounts.connected().is_empty();
        let mut actions = Vec::new();
        if has_connected {
            actions.push(
                Button::new("friends-import")
                    .outline()
                    .icon(icon("download"))
                    .label(text::friends::IMPORT_FROM_LICHESS)
                    .tooltip(text::friends::ADDS_PLAYERS_WITHOUT_DOWNLOADING_THEIR_GAMES)
                    .on_click(cx.listener(|this, _, window, cx| this.open_import(window, cx)))
                    .into_any_element(),
            );
        }
        if !friends.is_empty() {
            actions.push(
                Button::new("friends-sync")
                    .outline()
                    .icon(icon("refresh-cw"))
                    .label(match new_games {
                        0 => text::friends::SYNC_ALL.to_string(),
                        count => text::friends::sync_all_new(count),
                    })
                    .when(new_games > 0, |button| {
                        button.tooltip(match new_games {
                            1 => text::friends::N1_PLAYER_HAS_NEW_GAMES.to_string(),
                            count => text::friends::players_have_new_games(count),
                        })
                    })
                    .loading(syncing)
                    .disabled(syncing)
                    .on_click(|_, window, cx| sync_all(window, cx))
                    .into_any_element(),
            );
        }
        actions
    }

    fn render_list_top(
        &self,
        friends: &[Account],
        accounts: &Accounts,
        palette: &Palette,
    ) -> AnyElement {
        let online_count = friends
            .iter()
            .filter(|friend| rank(&friend.username, &self.status) < 2)
            .count();
        let (stored, downloaded) = friends
            .iter()
            .fold((0., 0.), |(stored, downloaded), friend| {
                let name = friend.username.as_str();
                (
                    stored + accounts.stored(name).1,
                    downloaded + accounts.downloaded(name),
                )
            });
        let head_cell =
            |text: &'static str, width: f32| div().w(px(width)).text_center().child(text);
        v_flex()
            .gap(space::S)
            .child(
                h_flex()
                    .gap(space::S)
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(text::friends::players_summary(
                        text::Count::from(friends.len()),
                        online_count,
                        widgets::format_bytes(stored),
                        widgets::format_bytes(downloaded),
                    ))
                    .when(self.loading, |row| {
                        row.child(widgets::spinner(widgets::SpinnerSize::BesideText))
                    }),
            )
            .child(
                widgets::card_part(widgets::CardPart::Top, palette)
                    .p_0()
                    .child(
                        h_flex()
                            .gap(space::M)
                            .px(space::M)
                            .py(space::S)
                            .text_size(font::SMALL)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.text_muted)
                            .border_b_1()
                            .border_color(palette.border)
                            .child(div().flex_1().min_w(px(180.)).child(text::friends::PLAYER))
                            .child(head_cell(text::SPEED_BULLET.as_str(), 60.))
                            .child(head_cell(text::SPEED_BLITZ.as_str(), 60.))
                            .child(head_cell(text::SPEED_RAPID.as_str(), 60.))
                            .child(head_cell(text::SPEED_CLASSICAL.as_str(), 70.))
                            .child(head_cell(text::friends::YOU_VS_THEM.as_str(), 100.))
                            .child(div().w(px(130.)).child(text::friends::SYNCED))
                            .child(div().w(px(218.))),
                    ),
            )
            .into_any_element()
    }

    fn sorted_friends(&self, cx: &App) -> Vec<Account> {
        let mut friends = cx.global::<AccountsHandle>().0.read(cx).tracked();
        friends.sort_by_key(|friend| {
            let name = key(&friend.username);
            let at = self
                .order
                .as_ref()
                .and_then(|order| order.iter().position(|kept| *kept == name));
            (
                at.unwrap_or(usize::MAX),
                rank(&friend.username, &self.status),
            )
        });
        friends
    }

    fn render_item(
        &mut self,
        listed: &[Account],
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let sides = side_padding(window);
        if index == 0 {
            return div()
                .pt(PAGE_TOP)
                .px(sides)
                .child(self.render_head(listed, cx, &palette))
                .into_any_element();
        }
        if index > listed.len() {
            let shown = !listed.is_empty();
            return div()
                .pb(PAGE_BOTTOM)
                .px(sides)
                .child(
                    v_flex()
                        .gap(space::XL)
                        .when(shown, |foot| {
                            foot.child(
                                widgets::card_part(widgets::CardPart::Bottom, &palette)
                                    .p_0()
                                    .pb(space::XS),
                            )
                        })
                        .children(self.timeline_card(window, cx, &palette)),
                )
                .into_any_element();
        }
        let handle = cx.global::<AccountsHandle>().0.clone();
        let accounts = handle.read(cx);
        let row = listed
            .get(index - 1)
            .map(|friend| self.row(friend, accounts, index - 1, &palette));
        div()
            .px(sides)
            .child(
                widgets::card_part(widgets::CardPart::Middle, &palette)
                    .p_0()
                    .children(row),
            )
            .into_any_element()
    }
}

impl Render for FriendsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let listed = std::rc::Rc::new(self.sorted_friends(cx));
        widgets::fit_long_list(&self.rows, listed.len());
        let page = cx.entity();
        div()
            .id("friends-page")
            .track_focus(&self.focus)
            .size_full()
            .child(
                list(self.rows.clone(), move |index, window, cx| {
                    page.update(cx, |page, cx| page.render_item(&listed, index, window, cx))
                })
                .size_full(),
            )
    }
}

impl FriendsPage {
    fn render_head(
        &mut self,
        friends: &[Account],
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let busy = accounts::handle(cx).read(cx).busy;
        let typed_name = self.input.read(cx).value().to_string();
        let search = player_search::name_search(
            player_search::NameSearch {
                id: "friends-match",
                field: widgets::search_input(
                    &self.input,
                    text::friends::LICHESS_USERNAME_TO_FOLLOW,
                )
                .when(busy, |field| {
                    field.suffix(widgets::spinner(widgets::SpinnerSize::BesideText))
                })
                .into_any_element(),
                typed: &typed_name,
                typed_hint: Some(text::friends::FOLLOW.as_str()),
                known: vec![player_search::NameGroup::new(
                    text::friends::RECENT.as_str(),
                    "friends-recent",
                    player_search::recent(kchess_contracts::types::GameSite::Lichess, cx),
                )],
                shown: None,
            },
            &self.names,
            |page: &mut Self| &mut page.names,
            |page, name, window, cx| page.pick(name, window, cx),
            palette,
            cx,
        );
        let handle = cx.global::<AccountsHandle>().0.clone();
        let accounts = handle.read(cx);
        let actions = self.header_actions(friends, accounts, cx);
        let header = v_flex()
            .gap(space::M)
            .child(player_search::centred_search(search, None))
            .when(!actions.is_empty(), |header| {
                header.child(h_flex().justify_row_end().gap(space::S).children(actions))
            });
        let body = if friends.is_empty() {
            widgets::card(palette)
                .child(widgets::empty_state(
                    icon("users"),
                    text::friends::FOLLOW_YOUR_FIRST_PLAYER,
                    text::friends::SEE_WHEN_THE_PLAYERS_YOU_FOLLOW,
                    palette,
                ))
                .into_any_element()
        } else {
            self.render_list_top(friends, accounts, palette)
        };
        v_flex().gap(space::XL).child(header).child(body)
    }
}

impl FriendsPage {
    fn timeline_card(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<Div> {
        if Self::friends(cx).is_empty() || !network::online(cx) {
            return None;
        }
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::friends::TIMELINE, palette));
        Some(match (self.timeline_loading.error(), &self.timeline) {
            (Some(error), _) => {
                let page = cx.entity().downgrade();
                card.child(widgets::retry_line(
                    "friends-timeline-retry",
                    error.clone(),
                    palette.error,
                    move |_, _, cx| {
                        page.update(cx, |page, cx| page.load_timeline(cx)).ok();
                    },
                ))
            }
            (None, None) => card.child(widgets::loading_rows(
                "friends-timeline-loading",
                text::friends::LOADING,
                4,
                palette,
            )),
            (None, Some(entries)) if entries.is_empty() => {
                card.child(widgets::hint(text::friends::NOTHING_NEW, palette))
            }
            (None, Some(entries)) => card
                .child(activity::activity_list(
                    "friends-timeline",
                    &activity::timeline_groups(&entries[..entries.len().min(self.timeline_shown)]),
                    kchess_ui_nav::size_class::SizeClass::of_page(window).is_compact(),
                    palette,
                ))
                .when(entries.len() > self.timeline_shown, |card| {
                    card.child(
                        h_flex().child(
                            widgets::text_button("friends-timeline-more")
                                .label(text::friends::SHOW_MORE)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.timeline_shown += TIMELINE_MORE;
                                    cx.notify();
                                })),
                        ),
                    )
                }),
        })
    }
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        match self {
            Action::Follow => ActionInfo::new(
                "following:follow",
                text::friends::FOLLOW_PLAYER,
                "plus",
                "friend add",
            ),
            Action::Import => ActionInfo::new(
                "following:import",
                text::friends::IMPORT_FROM_LICHESS,
                "download",
                "followed players",
            ),
            Action::Sync => ActionInfo::new(
                "following:sync",
                text::friends::SYNC_ALL,
                "refresh-cw",
                "games download",
            ),
        }
    }
}

impl PageView for FriendsPage {
    const PAGE: Page = Page::Friends;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        FriendsPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, again: bool, _window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |friends, cx| friends.shown(cx));
        }
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        let accounts = accounts::handle(cx).read(cx);
        let mut actions = Vec::new();
        if !self.input.read(cx).value().trim().is_empty() && !accounts.busy {
            actions.push(Action::Follow);
        }
        if !accounts.connected().is_empty() {
            actions.push(Action::Import);
        }
        if !accounts.tracked().is_empty() && !accounts.syncing() {
            actions.push(Action::Sync);
        }
        actions
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        this.update(cx, |page, cx| page.act(action, window, cx));
    }
}
