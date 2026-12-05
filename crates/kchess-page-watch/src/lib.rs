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
use kchess_ui_board::event_rows::channel_icon;
use kchess_ui_nav::page::{
    ActionInfo, NavGroup, Page, PageAction, PageCommand, PageInfo, PageTab, PageView, TabInfo,
};
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, PlayLayout, side_padding};

mod broadcast_engine;
mod broadcasts;
mod games;
mod lists;
mod live;
mod remote_image;

use broadcasts::Broadcasts;
use live::Live;

/// Clocks are looked at this often while something is being watched: slower than
/// `timer::TICK`, as a broadcast's tick redraws every board of the round.
const TICK: Duration = Duration::from_millis(500);
/// The tabs' row and the gap under it, above the board.
const HEADER: Pixels = px(48.);
/// Updates that arrive before the core says which session they belong to (kept, newest last).
const EARLY_KEPT: usize = 8;

/// Watch's tabs, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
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
            Tab::Tv => ("tv", "TV", "Lichess TV", "tv", "channels top rated"),
            Tab::Friends => (
                "friends",
                "Following",
                "Following games",
                "users",
                "friends players live",
            ),
            Tab::Streamers => (
                "streamers",
                "Streamers",
                "Streamers",
                "video-person",
                "streaming live stream twitch youtube",
            ),
            Tab::Simuls => (
                "simuls",
                "Simuls",
                "Simuls",
                "simul",
                "simul simultaneous exhibition host",
            ),
            Tab::Boards => (
                "boards",
                "Boards",
                "Boards side by side",
                "layout-grid",
                "multi board several games side by side",
            ),
            Tab::Broadcasts => (
                "broadcasts",
                "Broadcasts",
                "Broadcasts",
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

/// What is being watched: a TV channel or one game.
#[derive(Clone, PartialEq)]
enum Target {
    Channel(String),
    Game(String),
}

impl Target {
    fn contract(&self) -> WatchTarget {
        match self {
            Target::Channel(channel) => WatchTarget::Channel(channel.clone()),
            Target::Game(id) => WatchTarget::Game(id.clone()),
        }
    }
}

/// Which kind of answer is awaited, so its early updates are kept for it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    Watch,
    Round,
}

/// "GM Name (2800)": a player as Lichess labels them.
pub(crate) fn label(player: &WatchPlayer) -> String {
    player_label(player.title.as_deref(), &player.name, player.rating)
}

/// The player on `side` of a game.
fn player_of<'a>(white: &'a WatchPlayer, black: &'a WatchPlayer, side: Color) -> &'a WatchPlayer {
    match side {
        Color::White => white,
        Color::Black => black,
    }
}

/// A watched game's players, as the analysis board names them.
fn origin_of(white: &WatchPlayer, black: &WatchPlayer) -> crate::game::played::GameOrigin {
    crate::game::played::GameOrigin {
        white: Some(white.name.clone()),
        black: Some(black.name.clone()),
        ..Default::default()
    }
}

/// "GM Carlsen (2850)": a player's title, name and rating.
fn player_label(title: Option<&str>, name: &str, rating: Option<f64>) -> String {
    let mut text = String::new();
    if let Some(title) = title {
        text.push_str(title);
        text.push(' ');
    }
    text.push_str(name);
    if let Some(rating) = rating {
        text.push_str(&format!(" ({rating})"));
    }
    text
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

impl WatchPage {
    /// What the page follows: downloads into a database, the core's watch and analysis
    /// events, the player's own game, the accounts and the covers.
    fn subscribe(window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let events = cx.global::<AppCore>().events.clone();
        let online = cx.global::<LiveGameHandle>().0.clone();
        let accounts = crate::accounts::handle(cx);
        let covers = crate::remote_image::handle(cx);
        let databases = cx
            .global::<kchess_ui_board::game_db::GameDbHandle>()
            .0
            .clone();
        vec![
            // A broadcast's games, downloaded into a database from here.
            cx.subscribe_in(
                &databases,
                window,
                |_, _, event: &kchess_ui_board::game_db::GameDbEvent, window, cx| {
                    if let kchess_ui_board::game_db::GameDbEvent::BroadcastDownloaded {
                        database,
                        added,
                    } = event
                    {
                        use gpui_kit::component::WindowExt as _;
                        window.push_notification(
                            gpui_kit::component::notification::Notification::success(format!(
                                "{} saved to {}",
                                widgets::format_counted(*added as f64, "game", "games"),
                                database.name
                            )),
                            cx,
                        );
                    }
                },
            ),
            cx.subscribe_in(
                &events,
                window,
                |this, _, event: &ClientEvent, window, cx| match event {
                    ClientEvent::Event(
                        event @ (CoreEvent::WatchFrame(_)
                        | CoreEvent::WatchState(_)
                        | CoreEvent::WatchBroadcast(_)),
                    ) => this.receive(event.clone(), cx),
                    ClientEvent::Event(CoreEvent::WatchGames(update)) => {
                        this.receive_games(update.clone(), cx)
                    }
                    ClientEvent::Event(CoreEvent::Analysis(update)) => {
                        this.engine_update(update, cx)
                    }
                    // A round went live: its alert may have ended.
                    ClientEvent::Event(CoreEvent::BroadcastRoundStarted(_)) => this.load_alerts(cx),
                    ClientEvent::Reconnected => this.reconnected(window, cx),
                    _ => {}
                },
            ),
            // The player's own game pauses the engine and leaves an explored line.
            cx.observe(&online, |this, online, cx| {
                if !online.read(cx).assistance_allowed() {
                    this.broadcasts.return_to_game();
                }
                this.engine_changed(cx);
                // The lists offer games to watch only while none of one's own is on.
                cx.notify();
            }),
            cx.observe(&accounts, |_, _, cx| cx.notify()),
            // A broadcast's cover arrived.
            cx.observe(&covers, |_, _, cx| cx.notify()),
        ]
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> WatchPage {
        let subscriptions = Self::subscribe(window, cx);
        let tab = Tab::stored(cx);
        WatchPage {
            tab,
            channels: Vec::new(),
            target: None,
            phase: None,
            failure: None,
            error: None,
            channels_error: None,
            channel_reads: Epoch::default(),
            session: None,
            round_session: None,
            pending: None,
            early: Vec::new(),
            epoch: Epoch::default(),
            feed_started: None,
            live: Live::new(cx),
            broadcasts: Broadcasts::new(window, cx),
            games: games::Games::default(),
            presence: std::collections::HashMap::new(),
            presence_error: None,
            presence_polls: Epoch::default(),
            live_panel: kchess_ui_nav::part::Part::panel(
                |this, window, cx| this.render_live_panel(window, cx),
                cx,
            ),
            live_list: kchess_ui_nav::part::Part::new(
                |this, window, cx| this.render_live_list(window, cx),
                cx,
            ),
            live_faces: [
                kchess_ui_nav::part::Part::new(
                    |this, _, cx| this.render_live_face(Color::White, cx),
                    cx,
                ),
                kchess_ui_nav::part::Part::new(
                    |this, _, cx| this.render_live_face(Color::Black, cx),
                    cx,
                ),
            ],
            live_faces_shown: Faces::default(),
            live_clocks: Faces::default(),
            layout: PlayLayout::default(),
            shown: false,
            focus: cx.focus_handle(),
            wheel: Default::default(),
            _tick: None,
            _subscriptions: subscriptions,
        }
    }

    fn playing_own_game(cx: &App) -> bool {
        cx.global::<LiveGameHandle>().0.read(cx).busy_with_game()
    }

    /// The page was shown: channels, presence and broadcasts afresh, and the feed again.
    pub(crate) fn shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = true;
        self.load_channels(cx);
        self.refresh_presence(cx);
        self.load_broadcasts(cx);
        self.load_alerts(cx);
        self.resume(window, cx);
        self.start_boards(cx);
        self.start_ticking(cx);
        self.read_engine_status(cx);
    }

    /// The page was left: nothing downloads for a board no one sees.
    pub(crate) fn hidden(&mut self, cx: &mut Context<Self>) {
        self.shown = false;
        self._tick = None;
        self.stop(cx);
        self.stop_following(cx);
        self.stop_boards(cx);
        self.engine_changed(cx);
    }

    fn start_ticking(&mut self, cx: &mut Context<Self>) {
        self._tick = Some(crate::timer::every(TICK, cx, |this, cx| {
            if this.broadcasts.ticking() {
                cx.notify();
            } else if this.live.frame.is_some() {
                this.redraw_faces_if_ticked(cx);
            }
            true
        }));
    }

    /// A tick redraws a live clock face only when it shows something else, and only that face;
    /// the page when a clock comes or goes.
    fn redraw_faces_if_ticked(&mut self, cx: &mut Context<Self>) {
        let connected = self.phase == Some(WatchPhase::Connected);
        let shown = [Color::White, Color::Black].map(|color| self.live.clock(color, connected));
        let clocks = shown.each_ref().map(Option::is_some);
        let changed = self.live_faces_shown.each_changed(shown);
        if self.live_clocks.changed(clocks) {
            cx.notify();
            return;
        }
        for (face, changed) in self.live_faces.iter().zip(changed) {
            if changed {
                face.update(cx, |_, cx| cx.notify());
            }
        }
    }

    /// The stream on a lost connection ended with it: what is watched streams again.
    fn reconnected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The engine's search ended with the connection too.
        self.broadcasts.engine.engine.retry(
            |page: &mut WatchPage| &mut page.broadcasts.engine.engine,
            cx,
        );
        // The lists' streams ended with it too.
        if self.tab == Tab::Friends {
            self.follow_players_games(cx);
        }
        self.start_boards(cx);
        if let (Some(target), Some(_)) = (self.target.clone(), self.session) {
            self.watch(target, cx);
        } else if self.round_session.is_some()
            && let Some(round) = self.broadcasts.resumable()
        {
            let game = self.broadcasts.selected.clone();
            self.open_round(round, game, window, cx);
        }
    }

    /// What the tab shows when it opens: TV's last channel, an open tournament's round.
    fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab == Tab::Streamers {
            self.load_streamers(cx);
        }
        if self.tab == Tab::Simuls {
            self.load_simuls(cx);
        }
        if Self::playing_own_game(cx) {
            return;
        }
        match self.tab {
            Tab::Friends => self.follow_players_games(cx),
            Tab::Tv if self.target.is_none() => {
                let channel = crate::prefs::get(cx)
                    .watch_channel
                    .clone()
                    .unwrap_or_else(|| "best".into());
                let known = self.channels.is_empty()
                    || channel == kchess_contracts::types::FEATURED_CHANNEL
                    || self.channels.iter().any(|c| c.key == channel);
                self.watch_channel(if known { channel } else { "best".into() }, cx);
            }
            Tab::Broadcasts => {
                if let Some(round) = self.broadcasts.resumable() {
                    let game = self.broadcasts.selected.clone();
                    self.open_round(round, game, window, cx);
                }
            }
            _ => {}
        }
    }

    /// Show a tab, as its pill does.
    pub fn show_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_tab(tab, window, cx);
    }

    fn choose_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if tab == self.tab {
            return;
        }
        if self.tab == Tab::Friends {
            self.stop_following(cx);
        }
        self.tab = tab;
        crate::prefs::set(cx, ViewPreference::WatchTab(Some(tab.key().to_string())));
        // A failure belongs to the tab it happened on.
        self.error = None;
        self.stop(cx);
        self.resume(window, cx);
        self.engine_changed(cx);
        cx.notify();
    }

    /// Open a Lichess broadcast link on the Broadcasts tab: its tournament, or its round (and
    /// board), found by asking Lichess which tournament the round is in.
    pub fn open_broadcast(
        &mut self,
        link: crate::game::BroadcastLink,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab != Tab::Broadcasts {
            self.tab = Tab::Broadcasts;
            crate::prefs::set(
                cx,
                ViewPreference::WatchTab(Some(Tab::Broadcasts.key().to_string())),
            );
            self.engine_changed(cx);
        }
        let (round, game) = match link {
            crate::game::BroadcastLink::Tour(tour) => {
                return self.open_tour_at(tour, None, String::new(), window, cx);
            }
            crate::game::BroadcastLink::Round { round, game } => (round, game),
        };
        self.stop(cx);
        self.error = None;
        let epoch = self.epoch.current();
        let found = cx.global::<AppCore>().request(calls::BroadcastRound {
            id: LichessId(round.clone()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = found.await;
            this.update_in(cx, |this, window, cx| {
                if !this.epoch.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(found) => {
                        this.open_tour_at(found.tour_id, Some(round), game, window, cx);
                    }
                    Err(cause) => {
                        this.error = Some(kchess_ui_app::loading::failure("watch", &cause).into())
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Watch a Lichess TV channel, as its link names it, on the TV tab.
    pub(crate) fn open_channel(
        &mut self,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::prefs::set(cx, ViewPreference::WatchChannel(Some(channel.clone())));
        if self.tab != Tab::Tv {
            self.choose_tab(Tab::Tv, window, cx);
        } else if !Self::playing_own_game(cx) {
            self.watch_channel(channel, cx);
        }
    }

    /// The live game being watched, if one is.
    pub fn watched_game(&self) -> Option<&str> {
        match &self.target {
            Some(Target::Game(id)) => Some(id),
            _ => None,
        }
    }

    /// Watch a live game: the Following tab, streaming it.
    pub(crate) fn watch_game(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.tab != Tab::Friends {
            self.tab = Tab::Friends;
            crate::prefs::set(cx, ViewPreference::WatchTab(Some("friends".to_string())));
            self.refresh_presence(cx);
            self.follow_players_games(cx);
        }
        self.watch(Target::Game(id.to_string()), cx);
    }

    fn load_channels(&mut self, cx: &mut Context<Self>) {
        let read = self.channel_reads.start();
        let channels = cx.global::<AppCore>().request(calls::TvChannels {});
        cx.spawn(async move |this, cx| {
            let answer = channels.await;
            this.update(cx, |this, cx| {
                if !this.channel_reads.is_current(read) {
                    return;
                }
                match answer {
                    Ok(channels) => {
                        this.channels_error = None;
                        this.channels = channels
                    }
                    Err(cause) => {
                        this.channels_error =
                            Some(kchess_ui_app::loading::failure("watch", &cause).into())
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn watch_channel(&mut self, channel: String, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::WatchChannel(Some(channel.clone())));
        self.load_more_games(&channel, cx);
        self.watch(Target::Channel(channel), cx);
    }

    /// `watch`: stream a channel or a game; its updates carry the session the core answers.
    fn watch(&mut self, target: Target, cx: &mut Context<Self>) {
        self.forget_player_lookup();
        self.target = Some(target.clone());
        self.start_feed(
            Pending::Watch,
            move |core| {
                core.request(calls::Watch {
                    target: target.contract(),
                })
            },
            |this, session, cx| {
                this.session = Some(session);
                this.replay_early(cx);
            },
            |this| this.target = None,
            cx,
        );
    }

    /// Follow the feed `call` asks the core for, as `pending`, once the one asked for before has
    /// started (`next_feed`): `started` keeps its session. A failure is shown, once `failed` takes
    /// back what asking for the feed showed.
    fn start_feed<F>(
        &mut self,
        pending: Pending,
        call: impl FnOnce(&AppCore) -> F + 'static,
        started: impl FnOnce(&mut Self, u64, &mut Context<Self>) + 'static,
        failed: impl FnOnce(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) where
        F: std::future::Future<Output = Result<u64, kchess_contracts::CoreError>> + 'static,
    {
        let epoch = self.epoch.start();
        self.early.clear();
        self.session = None;
        self.round_session = None;
        self.phase = None;
        self.error = None;
        self.live.clear();
        self.pending = Some(pending);
        cx.notify();
        let (before, answered) = self.next_feed();
        cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let Ok(asked) = this.update(cx, |_, cx| call(cx.global::<AppCore>())) else {
                return;
            };
            let answer = asked.await;
            drop(answered);
            this.update(cx, |this, cx| {
                if !this.epoch.is_current(epoch) {
                    // The page moved on while the core started it: that feed ends now.
                    // gpui-lints: allow(dropped_failure) a superseded start's failure is nobody's
                    if let Ok(session) = answer {
                        stop_watching(Some(session), cx);
                    }
                    return;
                }
                match answer {
                    Ok(session) => started(this, session, cx),
                    Err(cause) => {
                        this.pending = None;
                        this.early.clear();
                        this.error = Some(kchess_ui_app::loading::failure("watch", &cause).into());
                        failed(this);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Wait for the feed asked for before to have started, then ask for the next: the core
    /// follows one feed at a time (a channel, a game or a broadcast round), and two requests sent
    /// together could reach it in either order. Under load the older one then started last,
    /// replacing the feed the page waited for, and was stopped as stale, leaving none.
    /// `started` is to be dropped once the core has answered.
    fn next_feed(&mut self) -> (Option<FeedStarted>, futures::channel::oneshot::Sender<()>) {
        use futures::FutureExt as _;
        let (started, answered) = futures::channel::oneshot::channel::<()>();
        let before = self
            .feed_started
            .replace(answered.map(|_| ()).boxed().shared());
        (before, started)
    }

    /// `stop`: no feed, no frame.
    fn stop(&mut self, cx: &mut Context<Self>) {
        self.epoch.invalidate();
        self.early.clear();
        self.pending = None;
        // Only the watches this page knows: a bare stop handled after a newer watch began would
        // end that one instead. One still starting is stopped when its answer comes.
        stop_watching(self.session.take(), cx);
        stop_watching(self.round_session.take(), cx);
        self.phase = None;
        self.target = None;
        self.live.clear();
        self.clear_chat();
        self.broadcasts.pause_clocks();
        cx.notify();
    }

    fn replay_early(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        for event in std::mem::take(&mut self.early) {
            self.receive(event, cx);
        }
    }

    /// A feed's update: a frame, the connection's state, or a broadcast round's games.
    fn receive(&mut self, event: CoreEvent, cx: &mut Context<Self>) {
        let round = matches!(event, CoreEvent::WatchBroadcast(_));
        if self.pending
            == Some(if round {
                Pending::Round
            } else {
                Pending::Watch
            })
        {
            self.early.push(event);
            if self.early.len() > EARLY_KEPT {
                self.early.remove(0);
            }
            return;
        }
        match event {
            CoreEvent::WatchFrame(frame) if Some(frame.session) == self.session => {
                self.phase = Some(WatchPhase::Connected);
                self.live.set_frame(*frame, cx);
                self.read_chat(cx);
            }
            CoreEvent::WatchState(state) if Some(state.session) == self.session => {
                let connected = Some(WatchPhase::Connected);
                if Some(state.phase) != connected && self.phase == connected {
                    self.live.freeze_clock();
                }
                if let Some(message) = state.message {
                    self.error = Some(message.into());
                }
                self.failure = state.kind;
                self.phase = Some(state.phase);
            }
            CoreEvent::WatchBroadcast(update) if Some(update.session) == self.round_session => {
                if let Some(error) = self.broadcasts.update(&update) {
                    self.error = Some(error.into());
                }
                self.engine_games_changed(cx);
            }
            _ => return,
        }
        cx.notify();
    }

    /// Who the friends tab lists: followed players' presence, fifty names a request.
    fn refresh_presence(&mut self, cx: &mut Context<Self>) {
        let names: Vec<String> = crate::accounts::handle(cx)
            .read(cx)
            .tracked()
            .into_iter()
            .map(|friend| friend.username)
            .collect();
        let core = cx.global::<AppCore>().clone();
        self.presence_error = None;
        // Every chunk of one read is the same turn.
        let turn = self.presence_polls.start();
        for chunk in names.chunks(50) {
            let presence = core.request(calls::Presence {
                usernames: PresenceUsers(chunk.to_vec()),
            });
            cx.spawn(async move |this, cx| {
                let answer = presence.await;
                this.update(cx, |this, cx| {
                    if !this.presence_polls.is_current(turn) {
                        return;
                    }
                    match answer {
                        Ok(report) => {
                            for (name, entry) in report.users {
                                this.presence.insert(name.to_lowercase(), entry);
                            }
                        }
                        Err(cause) => {
                            this.presence_error =
                                Some(kchess_ui_app::loading::failure("watch", &cause).into())
                        }
                    }
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// Whether the friends tab counts `name` online, for the end-to-end tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn online(&self, name: &str) -> bool {
        self.presence
            .get(&name.to_lowercase())
            .is_some_and(|presence| presence.online)
    }

    /// The game on the board, for the end-to-end tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn board_game(&self) -> Option<String> {
        self.live.frame.as_ref().map(|frame| frame.game_id.clone())
    }

    /// The channel list as Lichess would answer it, for the end-to-end tests: the fake Lichess
    /// leaves the list unanswered, which TV's unreachable state needs, and every test shares it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn show_channels(&mut self, channels: Vec<TvChannel>, cx: &mut Context<Self>) {
        self.channels = channels;
        cx.notify();
    }

    /// The TV channels Quick Pick can switch to, by key and name: all but the one on the TV tab,
    /// and none while your own game is on.
    pub(crate) fn other_channels(&self, cx: &App) -> Vec<(String, String)> {
        if Self::playing_own_game(cx) {
            return Vec::new();
        }
        let current = match (&self.target, self.tab) {
            (Some(Target::Channel(channel)), Tab::Tv) => Some(channel.as_str()),
            _ => None,
        };
        self.channels
            .iter()
            .filter(|channel| current != Some(channel.key.as_str()))
            .map(|channel| (channel.key.clone(), channel.label.clone()))
            .collect()
    }

    fn notices(&self, cx: &mut Context<Self>, palette: &Palette) -> Vec<AnyElement> {
        let mut notices = Vec::new();
        if Self::playing_own_game(cx) {
            notices.push(
                widgets::StatusBanner::new(
                    widgets::Tone::Alert,
                    icon("swords"),
                    "You are in a game".into(),
                )
                .detail("Watching is paused while your game uses the connection".into())
                .into_any_element(),
            );
        }
        // TV with no channels and no game says it once, in its place.
        if self.tv_unreachable() {
            return notices;
        }
        // A finished game's feed ends with it: there is nothing to retry.
        let over = self.live.frame.as_ref().is_some_and(|frame| frame.finished);
        // A retry helps a feed that dropped, not one Lichess refused or has no game for.
        let failed = match self.phase {
            Some(WatchPhase::Error) => !matches!(
                self.failure,
                Some(ErrorKind::Refused | ErrorKind::NotFound | ErrorKind::Login)
            ),
            Some(WatchPhase::Ended) => !over,
            _ => false,
        };
        let retry = self.target.clone().filter(|_| failed).map(|target| {
            cx.listener(move |this, _: &ClickEvent, _, cx| this.watch(target.clone(), cx))
        });
        // Try again goes beside what went wrong, as on every card that failed to load.
        match (self.error.clone(), retry) {
            (Some(error), Some(retry)) => notices.push(
                widgets::retry_line("watch-retry", error, palette.error, retry)
                    .id("watch-error")
                    .test_support()
                    .into_any_element(),
            ),
            (Some(error), None) => notices.push(
                div()
                    .id("watch-error")
                    .test_support()
                    .text_size(px(13.))
                    .text_color(palette.error)
                    .child(error)
                    .into_any_element(),
            ),
            (None, Some(retry)) => notices.push(
                h_flex()
                    .child(
                        widgets::text_button("watch-retry")
                            .icon(icon("rotate-cw"))
                            .label("Try again")
                            .on_click(retry),
                    )
                    .into_any_element(),
            ),
            (None, None) => {}
        }
        notices
    }
}

impl Render for WatchPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let selected = self.tab.index();
        let page = cx.entity().downgrade();
        let choose = move |index: usize, window: &mut Window, cx: &mut App| {
            let tab = Tab::ALL[index];
            page.update(cx, |page, cx| page.choose_tab(tab, window, cx))
                .ok();
        };
        // An open tournament's toolbar takes a row of its own under the tabs: beside them, the
        // five tabs left it too little room, and its menu was drawn under them.
        let header = v_flex()
            .gap(px(12.))
            .child(widgets::header_pills(
                "watch-tabs",
                Tab::pills(),
                selected,
                choose,
                &palette,
            ))
            .children(
                (self.tab == Tab::Broadcasts)
                    .then(|| self.broadcasts_toolbar(cx, &palette))
                    .flatten(),
            );
        let notices = self.notices(cx, &palette);
        let body = match self.tab {
            Tab::Tv if self.tv_unreachable() => self.tv_error(cx, &palette),
            Tab::Tv | Tab::Friends | Tab::Streamers | Tab::Simuls => {
                self.live_layout(window, cx, &palette)
            }
            Tab::Boards => self.boards_body(window, cx, &palette),
            Tab::Broadcasts => self.broadcasts_body(window, cx, &palette),
        };
        let more = self.more_games(cx, &palette);
        crate::game::surface::keys(div().id("watch-page"), &self.focus, cx)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .relative()
            .overflow_y_scroll()
            .child(self.layout_probe(cx))
            .child(
                v_flex()
                    .gap(px(16.))
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(header)
                    .children(notices)
                    .child(body)
                    .children(more)
                    .when(self.tab == Tab::Tv, |page| {
                        page.children(self.live.past_games(cx, &palette))
                    }),
            )
    }
}

impl WatchPage {
    /// TV could reach neither its channels nor a game: nothing to show but the failure.
    fn tv_unreachable(&self) -> bool {
        self.tab == Tab::Tv
            && self.channels.is_empty()
            && (self.error.is_some() || self.channels_error.is_some())
            && self.live.frame.is_none()
    }

    fn tv_error(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let message = self
            .error
            .clone()
            .or_else(|| self.channels_error.clone())
            .unwrap_or_default();
        widgets::card(palette)
            .child(
                widgets::empty_state(icon("triangle-alert"), message, None, palette).child(
                    h_flex().justify_center().mt(px(8.)).child(
                        crate::widgets::try_again("watch-try-again").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.error = None;
                                this.channels_error = None;
                                this.load_channels(cx);
                                this.stop(cx);
                                this.resume(window, cx);
                            },
                        )),
                    ),
                ),
            )
            .into_any_element()
    }

    fn layout_probe(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.layout.probe(cx)
    }

    /// Escape steps back out of a broadcast, and L turns its engine on or off; the arrows step
    /// through the shown game (`surface::keys`).
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        // Escape steps back, one board to all boards to all broadcasts, while no text field has
        // the keys.
        if key == "escape"
            && self.tab == Tab::Broadcasts
            && self.broadcasts.tour.is_some()
            && crate::board::page_has_keys(&self.focus, window, cx)
        {
            if self.broadcasts.current().is_some() {
                self.all_boards(cx);
            } else {
                self.leave_tour(cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.tab == Tab::Broadcasts && key == "l" && self.toggle_broadcast_engine(cx) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn load_broadcasts(&mut self, cx: &mut Context<Self>) {
        self.broadcasts.load(cx);
    }
}

/// The page's badge for a live game.
fn live_badge(palette: &Palette) -> Div {
    widgets::badge("Live", Look::Error, palette)
        .gap(px(4.))
        .child(icon("radio").size(px(12.)))
}

/// Settles once the core has answered a feed's request.
type FeedStarted = futures::future::Shared<futures::future::BoxFuture<'static, ()>>;

/// `stopWatching` for `session` alone, if there is one.
pub(crate) fn stop_watching(session: Option<u64>, cx: &mut App) {
    let Some(session) = session else {
        return;
    };
    let stopping = cx.global::<AppCore>().request(calls::StopWatching {
        session: Some(Bounded(session)),
    });
    cx.background_spawn(async move {
        if let Err(cause) = stopping.await {
            crate::log::write(
                kchess_contracts::Level::Warn,
                "watch",
                &format!("stopping watch failed: {}", cause.message),
            );
        }
    })
    .detach();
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
                    live::Action::AllBoards => {
                        ("all-boards", "All boards", "layout-grid", "round broadcast")
                    }
                    live::Action::Analyse => ("analyse", "Analyse", "microscope", "analysis"),
                    live::Action::Stop => ("stop", "Stop watching", "square", "close end"),
                };
                ActionInfo::new(format!("watch:{id}"), label, glyph, keywords)
            }
            Action::Channel(key, name) => ActionInfo::new(
                format!("watch:channel:{key}"),
                format!("Watch {name}"),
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
    const INFO: PageInfo = PageInfo {
        page: Page::Watch,
        label: "Watch",
        short: "Watch",
        icon: "tv",
        group: Some(NavGroup::Lichess),
        keywords: "tv broadcast",
    };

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

/// Watch the game a Lichess player is playing, as Lichess finds it: what a page that names
/// no other page asks for with `Link::WatchPlayer`.
pub fn watch_player(name: &str, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::link::follow(
        kchess_ui_nav::link::Link::WatchPlayer(name.to_string()),
        window,
        cx,
    );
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

#[cfg(test)]
mod tests {
    use super::{Tab, ViewPreference, WatchPage};
    use kchess_ui_nav::page::{PageTab as _, PageView as _};

    /// Other pages open Watch at what they asked for: a TV channel, a game being played (on
    /// Following, or by a link to it) and a broadcast (on Broadcasts); each asks the shell to open
    /// Watch. The command palette offers each tab.
    #[gpui_kit::test]
    fn other_pages_open_watch_at_what_they_asked(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let (page, shell) = app.with_window(|window, cx| {
            let page = cx.new(|cx| WatchPage::new(window, cx));
            let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
            cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
            (page, shell)
        });
        let channel = app.with_window(|window, cx| {
            super::open_channel("blitz".into(), window, cx);
            crate::prefs::get(cx)
                .watch_channel
                .clone()
                .unwrap_or_default()
        });
        assert_eq!(channel, "blitz");
        let tab = app.with_window(|window, cx| {
            super::watch_game("g1", window, cx);
            page.read(cx).tab
        });
        assert_eq!(tab, Tab::Friends);
        let tab = app.with_window(|window, cx| {
            let link = crate::game::BroadcastLink::Tour("abcdEFGH".into());
            super::open_broadcast(link, window, cx);
            page.read(cx).tab
        });
        assert_eq!(tab, Tab::Broadcasts);
        assert_eq!(*shell.opened.borrow(), ["Watch"; 3]);
        // A page that names no other, as Tournaments' top game does, links to the game instead.
        let tab = app.with_window(|window, cx| {
            let link = kchess_ui_nav::link::Link::WatchGame("g2".into());
            kchess_ui_nav::link::follow(link, window, cx);
            page.read(cx).tab
        });
        assert_eq!(tab, Tab::Friends);
        assert_eq!(
            shell.opened.borrow().last().map(String::as_str),
            Some(r#"Watch:WatchGame("g2")"#)
        );
        let places = app.with_window(|_, cx| WatchPage::places(cx).len());
        assert_eq!(places, Tab::ALL.len());
    }

    /// A stand-in Lichess: broadcasts answer (a search finds one tournament with one round); the
    /// listing and everything else fail.
    fn lichess() -> kchess_testkit::Server {
        kchess_testkit::Server::start(|request, out| match request.path() {
            "/api/broadcast/search" => kchess_testkit::json(
                out,
                200,
                &serde_json::json!({ "currentPageResults": [
                    { "tour": { "id": "tourid01", "name": "Open" }, "round": null }
                ] }),
            ),
            "/api/broadcast/tourid01" => kchess_testkit::json(
                out,
                200,
                &serde_json::json!({
                    "tour": { "id": "tourid01", "name": "Open" },
                    "rounds": [{ "id": "roundid1", "name": "Round 1", "finished": true }],
                    "defaultRoundId": "roundid1"
                }),
            ),
            _ => kchess_testkit::respond(out, 500, "text/plain", b""),
        })
        .expect("a stand-in Lichess")
    }

    /// A feed that dropped offers Try again beside what went wrong, as every card that failed to
    /// load does: it stood alone under the message, a bordered button of its own.
    #[gpui_kit::test]
    fn a_dropped_feed_offers_try_again_beside_why(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use gpui_kit::test::TestWindowExt as _;
        let mut app = kchess_ui_board::testing::Started::new(cx);
        let window = app.cx().add_window(WatchPage::new);
        window
            .update(app.cx(), |page, _, cx| {
                page.tab = Tab::Friends;
                page.target = Some(super::Target::Game("g1".into()));
                page.phase = Some(super::WatchPhase::Error);
                page.error = Some("The game's feed stopped.".into());
                cx.notify();
            })
            .expect("the window");
        let (message, retry) = app
            .cx()
            .update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                (
                    window.find("watch-error").bounds(),
                    window.find("watch-retry").bounds(),
                )
            })
            .expect("the window");
        assert!(
            retry.top() >= message.top() && retry.bottom() <= message.bottom(),
            "Try again {retry:?} is not on the message's line {message:?}"
        );
    }

    /// When the core cannot list TV's channels, the TV tab shows why and the failure is logged.
    #[gpui_kit::test]
    fn channels_that_fail_to_load_show_and_log_why(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let server = lichess();
        let mut app =
            kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
        let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
        let before = kchess_ui_app::tests::logged_in("watch");
        app.with_window(|_, cx| page.update(cx, |page, cx| page.load_channels(cx)));
        app.wait_for("the failure logged", |_, _| {
            kchess_ui_app::tests::logged_in("watch") > before
        });
        app.wait_for("the failure shown", |_, cx| {
            page.read(cx).channels_error.is_some()
        });
    }

    /// TV's channels, read each time the page shows, list who is on each one. The core answers
    /// each read on its own threads: an earlier read's answer, arriving last, listed the players
    /// from before. (In this crate, not the app's end-to-end tests: their stand-in Lichess, which
    /// every test shares, never lists the channels, as TV out of reach needs.)
    #[gpui_kit::test]
    fn an_earlier_channel_list_does_not_replace_a_later_one(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let asked = Arc::new(AtomicUsize::new(0));
        let server = {
            let asked = Arc::clone(&asked);
            kchess_testkit::Server::start(move |request, out| match request.path() {
                // The first list has Old on Blitz; every later one, New.
                "/api/tv/channels" => {
                    let name = if asked.fetch_add(1, Ordering::SeqCst) == 0 {
                        "Old"
                    } else {
                        "New"
                    };
                    kchess_testkit::json(
                        out,
                        200,
                        &serde_json::json!({ "blitz": { "user": { "name": name } } }),
                    )
                }
                _ => kchess_testkit::respond(out, 500, "text/plain", b""),
            })
            .expect("a stand-in Lichess")
        };
        let mut app =
            kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
        let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
        let early = app.with_window(|_, cx| {
            cx.global::<super::AppCore>()
                .bridge
                .hold(<super::calls::TvChannels as kchess_contracts::calls::CoreCall>::METHOD)
        });
        app.with_window(|_, cx| page.update(cx, |page, cx| page.load_channels(cx)));
        app.wait_for("the first list asked for", |_, _| {
            early.held() == 1 && asked.load(Ordering::SeqCst) == 1
        });
        early.stop_holding();
        app.with_window(|_, cx| page.update(cx, |page, cx| page.load_channels(cx)));
        let blitz = |cx: &gpui_kit::App| {
            page.read(cx)
                .channels
                .iter()
                .find(|channel| channel.key == "blitz")
                .and_then(|channel| channel.player.as_ref())
                .map(|player| player.name.clone())
        };
        app.wait_for("the later list", |_, cx| {
            blitz(cx).as_deref() == Some("New")
        });
        let waiting = |cx: &gpui_kit::App| cx.global::<super::AppCore>().bridge.waiting();
        let before = app.with_window(|_, cx| waiting(cx));
        early.release();
        // Every frame until the earlier answer is taken, and once after.
        let mut broke = false;
        app.wait_for("the earlier list's answer", |_, cx| {
            broke |= blitz(cx).as_deref() != Some("New");
            broke || waiting(cx) < before
        });
        let shown = app.with_window(|_, cx| blitz(cx));
        assert!(
            !broke && shown.as_deref() == Some("New"),
            "the earlier list was shown"
        );
    }

    /// Watching a game or channel points the page at it and waits for the feed.
    #[gpui_kit::test]
    fn watching_a_game_points_the_page_at_it(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let server = lichess();
        let mut app =
            kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
        let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
        let (target, pending) = app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.watch(super::Target::Game("g1".into()), cx);
                (
                    matches!(&page.target, Some(super::Target::Game(id)) if id == "g1"),
                    page.pending == Some(super::Pending::Watch),
                )
            })
        });
        assert!(target && pending);
    }

    /// A followed player's presence that cannot be read shows why and is logged.
    #[gpui_kit::test]
    fn presence_that_fails_to_load_shows_and_logs_why(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let server = lichess();
        let mut app =
            kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
        app.with_account("bob", false);
        let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
        let before = kchess_ui_app::tests::logged_in("watch");
        app.with_window(|_, cx| page.update(cx, |page, cx| page.refresh_presence(cx)));
        app.wait_for("the failure logged", |_, _| {
            kchess_ui_app::tests::logged_in("watch") > before
        });
        app.wait_for("the failure shown", |_, cx| {
            page.read(cx).presence_error.is_some()
        });
    }

    /// The broadcasts list that fails to load shows and logs why; a search's answer shows its
    /// results; a tournament opens at its default round.
    #[gpui_kit::test]
    fn broadcasts_load_search_and_open(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let server = lichess();
        let mut app =
            kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
        let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
        let before = kchess_ui_app::tests::logged_in("watch");
        app.with_window(|_, cx| page.update(cx, |page, cx| page.broadcasts.load(cx)));
        app.wait_for("the failure logged", |_, _| {
            kchess_ui_app::tests::logged_in("watch") > before
        });
        app.wait_for("the failure shown", |_, cx| {
            page.read(cx).broadcasts.loading.error().is_some()
        });

        app.with_window(|window, cx| {
            let query = page.read(cx).broadcasts.query.clone();
            query.update(cx, |query, cx| query.set_value("open", window, cx));
            page.update(cx, |page, cx| page.search(cx));
        });
        app.wait_for("the results shown", |_, cx| {
            page.read(cx).broadcasts.results.len() == 1
        });

        app.with_window(|window, cx| {
            page.update(cx, |page, cx| {
                page.open_tour_at("tourid01".into(), None, String::new(), window, cx)
            })
        });
        app.wait_for("the round opened", |_, cx| {
            page.read(cx).broadcast_round() == "roundid1"
        });
        let tour = app.with_window(|_, cx| page.read(cx).broadcasts.tour.is_some());
        assert!(tour);
        let toolbar = app.with_window(|_, cx| {
            let palette = *cx.global::<crate::theme::Palette>();
            page.update(cx, |page, cx| {
                page.broadcasts_toolbar(cx, &palette).is_some()
            })
        });
        assert!(toolbar, "an open tour has its toolbar");
    }

    /// Broadcasts show their covers. Lichess names them on `image.lichess.org`, which the core
    /// dropped (it kept only `image.lichess1.org`); the old host now sends to the new one, which
    /// the app refused to follow. A cover Lichess refuses leaves its placeholder and is logged.
    #[gpui_kit::test]
    fn broadcasts_show_their_covers(cx: &mut gpui_kit::TestAppContext) {
        const NEW: &str = "https://image.lichess.org/display?fmt=webp&h=400&op=thumbnail&path=new.png&w=800&sig=0f0e";
        const OLD: &str =
            "https://image.lichess1.org/display?h=400&op=thumbnail&path=old.png&w=800&sig=9ff3";
        const REFUSED: &str = "https://image.lichess.org/display?path=refused.png";
        /// A 1×1 PNG.
        const PNG: &[u8] = &[
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
        ];
        let tour = |id: &str, image: &str| {
            serde_json::json!({
                "tour": { "id": id, "name": format!("Open {id}"), "image": image },
                "round": { "id": "roundid1", "name": "Round 1", "ongoing": true }
            })
        };
        let listing = serde_json::json!({
            "active": [tour("tourid01", NEW), tour("tourid02", OLD), tour("tourid03", REFUSED)],
            "upcoming": [],
            "past": { "currentPageResults": [] }
        });
        let server = kchess_testkit::Server::start(move |request, out| {
            match (request.path(), request.query("path").as_deref()) {
                ("/api/broadcast/top", _) => kchess_testkit::json(out, 200, &listing),
                ("/display", Some("new.png")) => {
                    kchess_testkit::respond(out, 200, "image/png", PNG)
                }
                // As image.lichess1.org answers now.
                ("/display", Some("old.png")) => {
                    let head = kchess_testkit::sized_head(
                        301,
                        &[(
                            "Location",
                            "https://image.lichess.org/display?h=400&op=thumbnail&path=new.png&w=800&sig=9ff3",
                        )],
                        0,
                    );
                    std::io::Write::write_all(out, head.as_bytes())
                }
                // A challenge page in place of the picture.
                ("/display", Some("refused.png")) => kchess_testkit::respond(
                    out,
                    403,
                    "text/html; charset=UTF-8",
                    b"<!DOCTYPE html><html></html>",
                ),
                _ => kchess_testkit::respond(out, 404, "text/plain", b""),
            }
        })
        .expect("a stand-in Lichess");
        let mut app =
            kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
        let before = kchess_ui_app::tests::logged_in("app");
        let window = app.cx().add_window(WatchPage::new);
        window
            .update(app.cx(), |page, _, cx| {
                page.tab = Tab::Broadcasts;
                page.broadcasts.load(cx);
            })
            .expect("the window");
        let covers = app.with_window(|_, cx| crate::remote_image::handle(cx));
        // The list asks for its covers as it comes; each frame draws those arrived.
        app.wait_for("the covers", |_, cx| {
            window.update(cx, |_, window, _| window.refresh()).ok();
            let covers = covers.read(cx);
            use crate::remote_image::probe::{arrived, failed};
            arrived(covers, NEW) && arrived(covers, OLD) && failed(covers, REFUSED)
        });
        app.wait_for("the refusal logged", |_, _| {
            kchess_ui_app::tests::logged_in("app") > before
        });
    }

    /// Watch follows the live game: engine help (the engine's arrows, the grid's evaluation bars)
    /// only while it is allowed, and its own feed stops while a game holds the connection.
    #[gpui_kit::test]
    fn watch_follows_the_live_game(cx: &mut gpui_kit::TestAppContext) {
        let mut app = kchess_ui_board::testing::Started::new(cx);
        app.wait_for_engine_help();
        let read = |app: &mut kchess_ui_board::testing::Started| {
            app.with_window(|_, cx| {
                (
                    crate::broadcast_engine::assistance(cx),
                    crate::broadcasts::grid_evaluations(cx),
                    WatchPage::playing_own_game(cx),
                )
            })
        };
        let live = |app: &mut kchess_ui_board::testing::Started, allowed: bool, busy: bool| {
            app.with_window(|_, cx| {
                kchess_ui_board::live_game::handle(cx).update(cx, |live, cx| {
                    live.set(
                        (!allowed).then_some(kchess_ui_board::live_game::Pause::LiveGame),
                        busy,
                        cx,
                    )
                })
            })
        };
        assert_eq!(read(&mut app), (true, true, false), "no live game");
        app.with_window(|_, cx| {
            crate::prefs::init(cx);
            crate::prefs::set(cx, ViewPreference::BroadcastGridEvaluations(Some(false)));
        });
        assert_eq!(read(&mut app), (true, false, false), "the bars turned off");
        app.with_window(|_, cx| {
            crate::prefs::set(cx, ViewPreference::BroadcastGridEvaluations(Some(true)))
        });
        live(&mut app, false, true);
        assert_eq!(read(&mut app), (false, false, true), "a live game");
    }
}
