//! The Watch page: Lichess TV by channel, the games followed players are playing, who is
//! streaming, games side by side and tournament broadcasts. One feed streams at a time, besides
//! the lists of games, and only while the page is shown: leaving it stops the streams.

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

// The app's services, the design system and the board, under the names this page's modules use.
// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

use kchess_ui::text;
use kchess_ui::{dates, theme};
use kchess_ui_app::prefs::{ViewPreference, ViewPreferences};
use kchess_ui_app::{accounts, core, loading, log, prefs, settings, timer};
use kchess_ui_board::{board, engine_view, game, live_game, notation, position_engine, widgets};

use crate::loading::Epoch;
use kchess_contracts::ErrorKind;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, LichessId, PresenceUsers};
use kchess_contracts::types::{TvChannel, UserPresence, WatchPhase, WatchPlayer, WatchTarget};
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use shakmaty::Color;

use crate::core::{AppCore, ClientEvent, CoreEvent};
use crate::game::surface::{Faces, Steps};
use crate::live_game::LiveGameHandle;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{KeyboardFocus as _, Look};
use kchess_ui::icon;
use kchess_ui_data::event_rows::channel_icon;
use kchess_ui_nav::page::{ActionInfo, Page, PageAction, PageCommand, PageTab, PageView, TabInfo};
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, PlayLayout, side_padding};

mod broadcast_engine;
mod broadcasts;
mod draw;
mod feed;
mod games;
mod lists;
mod live;
mod page;
mod players;
mod remote_image;

#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod tests;

use broadcasts::Broadcasts;
use draw::live_badge;
use feed::{FeedStarted, Pending, Target};
use live::Live;
use players::{label, origin_of, player_label, player_of};

/// The tabs' row and the gap under it, above the board.
const HEADER: Pixels = px(48.);

/// Watch's tabs, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[doc(hidden)]
pub enum Tab {
    Tv,
    Friends,
    Streamers,
    Simuls,
    Boards,
    Broadcasts,
}

impl Tab {
    fn key(self) -> &'static str {
        self.info().key
    }
}

impl PageTab for Tab {
    const ALL: &'static [Tab] = &[
        Tab::Tv,
        Tab::Friends,
        Tab::Streamers,
        Tab::Simuls,
        Tab::Boards,
        Tab::Broadcasts,
    ];
    const KEPT: fn(&ViewPreferences) -> Option<&String> = |prefs| prefs.watch_tab.as_ref();
    const KEEP: fn(Option<String>) -> ViewPreference = ViewPreference::WatchTab;

    fn info(self) -> TabInfo {
        let (key, label, title, icon, keywords) = match self {
            Tab::Tv => (
                "tv",
                text::watch::TV,
                text::watch::LICHESS_TV,
                "tv",
                "channels top rated",
            ),
            Tab::Friends => (
                "friends",
                text::PAGE_FRIENDS,
                text::watch::FOLLOWING_GAMES,
                "users",
                "friends players live",
            ),
            Tab::Streamers => (
                "streamers",
                text::watch::STREAMERS,
                text::watch::STREAMERS,
                "video-person",
                "streaming live stream twitch youtube",
            ),
            Tab::Simuls => (
                "simuls",
                text::watch::SIMULS,
                text::watch::SIMULS,
                "simul",
                "simul simultaneous exhibition host",
            ),
            Tab::Boards => (
                "boards",
                text::watch::BOARDS,
                text::watch::BOARDS_SIDE_BY_SIDE,
                "layout-grid",
                "multi board several games side by side",
            ),
            Tab::Broadcasts => (
                "broadcasts",
                text::watch::BROADCASTS,
                text::watch::BROADCASTS,
                "radio",
                "over the board events rounds",
            ),
        };
        TabInfo {
            key,
            label,
            title,
            icon,
            keywords,
        }
    }
}

pub struct WatchPage {
    tab: Tab,
    channels: Vec<TvChannel>,
    target: Option<Target>,
    /// The connection to the feed (`WatchState`), once known.
    phase: Option<WatchPhase>,
    /// The kind of failure the feed's last state reported.
    failure: Option<ErrorKind>,
    error: Option<SharedString>,
    /// Why TV's channel list did not load, shown on the TV tab only.
    channels_error: Option<SharedString>,
    /// The channel list's reads, one each time the page shows: the core answers them on its own
    /// threads, so only the latest read's answer is shown. An earlier one's could come after it
    /// and list who was on each channel before.
    channel_reads: Epoch,
    session: Option<u64>,
    round_session: Option<u64>,
    pending: Option<Pending>,
    early: Vec<CoreEvent>,
    /// Each request; answers to an older one are dropped.
    epoch: Epoch,
    /// Settles once the core has answered the last feed asked of it (`next_feed`).
    feed_started: Option<FeedStarted>,
    live: Live,
    broadcasts: Broadcasts,
    /// The lists of live games: Following's, TV's other games, streamers, the boards side by
    /// side and the watched game's chat.
    games: games::Games,
    /// Followed players' presence by lowercase name.
    presence: std::collections::HashMap<String, UserPresence>,
    presence_error: Option<SharedString>,
    /// The presence reads: the core answers them on its own threads, in any order, so only the
    /// latest read's answers are shown. An earlier one's could come after it, and a player who
    /// had come online counted offline again.
    presence_polls: Epoch,
    /// The live game's panel beside the board, drawn as a cached view of its own
    /// (`render_live_panel`), so a sliding move redraws the page around the board alone.
    live_panel: Entity<kchess_ui_nav::part::Part<WatchPage>>,
    /// The channels or players beside the live game, drawn as a cached view of its own.
    live_list: Entity<kchess_ui_nav::part::Part<WatchPage>>,
    /// White's and Black's clock faces (`render_live_face`): a tick redraws only these.
    live_faces: [Entity<kchess_ui_nav::part::Part<WatchPage>>; 2],
    /// What the clock faces showed at the last tick, and whether each had a clock.
    live_faces_shown: Faces<[Option<(String, bool)>; 2]>,
    live_clocks: Faces<[bool; 2]>,
    layout: PlayLayout,
    shown: bool,
    focus: FocusHandle,
    /// The mouse wheel over the board, which steps through the moves.
    wheel: crate::game::view::Wheel,
    _tick: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for WatchPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Watch's actions: the watched game's, as its panel's buttons offer them, and the other TV
/// channels.
#[derive(Clone, PartialEq, Debug)]
pub enum Action {
    Live(live::Action),
    /// A channel's key and name.
    Channel(String, String),
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        match self {
            Action::Live(action) => {
                let (id, label, glyph, keywords) = match action {
                    live::Action::Flip => return ActionInfo::flip("watch:flip"),
                    live::Action::AllBoards => (
                        "all-boards",
                        text::watch::ALL_BOARDS,
                        "layout-grid",
                        "round broadcast",
                    ),
                    live::Action::Analyse => {
                        ("analyse", text::watch::ANALYSE, "microscope", "analysis")
                    }
                    live::Action::Stop => {
                        ("stop", text::watch::STOP_WATCHING, "square", "close end")
                    }
                };
                ActionInfo::new(format!("watch:{id}"), label, glyph, keywords)
            }
            Action::Channel(key, name) => ActionInfo::new(
                format!("watch:channel:{key}"),
                text::watch::watch_3(name),
                "tv",
                "tv channel",
            ),
        }
    }
}

impl Steps for WatchPage {
    fn steps(&self, _: &App) -> Option<(usize, usize)> {
        match self.tab {
            Tab::Broadcasts => self.broadcasts.steps(),
            Tab::Tv | Tab::Friends | Tab::Streamers | Tab::Simuls => self.live.steps(),
            Tab::Boards => None,
        }
    }

    fn step_to(&mut self, ply: usize, _: &mut Window, cx: &mut Context<Self>) {
        match self.tab {
            Tab::Broadcasts => {
                self.broadcasts.go_to(ply, cx);
                self.engine_changed(cx);
            }
            Tab::Tv | Tab::Friends | Tab::Streamers | Tab::Simuls => self.live.go_to(ply, cx),
            Tab::Boards => {}
        }
        cx.notify();
    }

    fn wheel(&mut self) -> &mut crate::game::view::Wheel {
        &mut self.wheel
    }
}

impl PageView for WatchPage {
    const PAGE: Page = Page::Watch;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        WatchPage::new(window, cx)
    }

    /// Watching streams only while Watch is shown.
    fn shown(this: &Entity<Self>, again: bool, window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |watch, cx| watch.shown(window, cx));
        }
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.update(cx, |watch, cx| watch.hidden(cx));
    }

    /// Another page's Watch button: the game a player is playing.
    fn follow(&mut self, link: kchess_ui_nav::link::Link, _: &mut Window, cx: &mut Context<Self>) {
        match link {
            kchess_ui_nav::link::Link::WatchPlayer(name) => self.watch_player(&name, cx),
            kchess_ui_nav::link::Link::WatchGame(id) => self.watch_game(&id, cx),
            _ => {}
        }
    }

    fn can_step(&self, direction: kchess_ui_nav::swipe::Direction, _cx: &App) -> bool {
        WatchPage::can_step(self, direction)
    }

    fn location(&self, _cx: &App) -> Option<SharedString> {
        Some(self.tab.info().label.into())
    }

    fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        WatchPage::step(self, direction, window, cx);
    }

    fn search_fields(&self) -> Vec<Entity<gpui_kit::component::input::InputState>> {
        vec![self.broadcasts.query.clone()]
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        WatchPage::actions(self)
            .into_iter()
            .map(Action::Live)
            .chain(
                self.other_channels(cx)
                    .into_iter()
                    .map(|(key, name)| Action::Channel(key, name)),
            )
            .collect()
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        match action {
            Action::Live(action) => this.update(cx, |watch, cx| watch.act(action, window, cx)),
            Action::Channel(key, _) => open_channel(key, window, cx),
        }
    }

    fn places(_: &App) -> Vec<PageCommand> {
        kchess_ui_nav::page::tab_places::<Self, Tab>("watch", WatchPage::show_tab)
    }
}

/// Watch a Lichess TV channel.
pub fn open_channel(channel: String, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<WatchPage>(window, cx, move |watch, window, cx| {
        watch.open_channel(channel, window, cx)
    });
}

/// Watch a game being played on Lichess.
pub fn watch_game(id: &str, window: &mut Window, cx: &mut App) {
    let id = id.to_string();
    kchess_ui_nav::shell::show::<WatchPage>(window, cx, move |watch, _, cx| {
        watch.watch_game(&id, cx)
    });
}

/// Open a Lichess broadcast link on Watch → Broadcasts.
pub fn open_broadcast(link: crate::game::BroadcastLink, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::shell::show::<WatchPage>(window, cx, move |watch, window, cx| {
        watch.open_broadcast(link, window, cx)
    });
}

/// How many broadcast covers have arrived, for the end-to-end tests.
#[cfg(any(test, feature = "test-support"))]
pub fn covers_shown(cx: &mut App) -> usize {
    remote_image::handle(cx).read(cx).arrived_count()
}
