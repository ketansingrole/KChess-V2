//! The feed: one TV channel, game or broadcast round streamed at a time, TV's channels and
//! who is online.

use super::*;

/// Updates that arrive before the core says which session they belong to (kept, newest last).
const EARLY_KEPT: usize = 8;

/// What is being watched: a TV channel or one game.
#[derive(Clone, PartialEq)]
pub(crate) enum Target {
    Channel(String),
    Game(String),
}

impl Target {
    fn contract(&self) -> Result<WatchTarget, kchess_contracts::CoreError> {
        WatchTarget::new(match self {
            Target::Channel(channel) => WatchTargetFields::Channel(channel.clone()),
            Target::Game(id) => WatchTargetFields::Game(id.clone()),
        })
    }
}

/// Which kind of answer is awaited, so its early updates are kept for it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pending {
    Watch,
    Round,
}

impl WatchPage {
    pub(crate) fn load_channels(&mut self, cx: &mut Context<Self>) {
        let read = self.channel_reads.start();
        let channels = cx.global::<AppCore>().lookup(calls::TvChannels {});
        let task = cx.spawn(async move |this, cx| {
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
                        this.channels_error = Some(kchess_ui_app::loading::failed("watch", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.channel_reads.hold(task);
    }

    pub(crate) fn watch_channel(&mut self, channel: String, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::WatchChannel(Some(channel.clone())));
        self.load_more_games(&channel, cx);
        self.watch(Target::Channel(channel), cx);
    }

    /// `watch`: stream a channel or a game; its updates carry the session the core answers.
    pub(crate) fn watch(&mut self, target: Target, cx: &mut Context<Self>) {
        self.forget_player_lookup();
        if self.target.as_ref() != Some(&target) {
            self.games.expanded = false;
        }
        self.target = Some(target.clone());
        self.start_feed(
            Pending::Watch,
            move |core| {
                core.request(calls::build(|| {
                    Ok(calls::Watch {
                        target: target.contract()?,
                    })
                }))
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
    pub(crate) fn start_feed<F>(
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
                        this.error = Some(kchess_ui_app::loading::failed("watch", &cause));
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
    pub(crate) fn stop(&mut self, cx: &mut Context<Self>) {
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

    pub(crate) fn replay_early(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        for event in std::mem::take(&mut self.early) {
            self.receive(event, cx);
        }
    }

    /// A feed's update: a frame, the connection's state, or a broadcast round's games.
    pub(crate) fn receive(&mut self, event: CoreEvent, cx: &mut Context<Self>) {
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
                    self.error = Some(message);
                }
                self.failure = state.kind;
                self.phase = Some(state.phase);
            }
            CoreEvent::WatchBroadcast(update) if Some(update.session) == self.round_session => {
                if let Some(error) = self.broadcasts.update(&update) {
                    self.error = Some(error);
                }
                self.engine_games_changed(cx);
            }
            _ => return,
        }
        cx.notify();
    }

    /// Who the friends tab lists: followed players' presence, fifty names a request.
    pub(crate) fn refresh_presence(&mut self, cx: &mut Context<Self>) {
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
            let presence = core.lookup(calls::build(|| {
                Ok(calls::Presence {
                    usernames: PresenceUsers::new(chunk.to_vec())?,
                })
            }));
            let task = cx.spawn(async move |this, cx| {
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
                                Some(kchess_ui_app::loading::failed("watch", &cause))
                        }
                    }
                    cx.notify();
                })
                .ok();
            });
            self.presence_polls.hold(task);
        }
    }
}

/// Settles once the core has answered a feed's request.
pub(crate) type FeedStarted = futures::future::Shared<futures::future::BoxFuture<'static, ()>>;

/// `stopWatching` for `session` alone, if there is one.
pub(crate) fn stop_watching(session: Option<u64>, cx: &mut App) {
    let Some(session) = session else {
        return;
    };
    let stopping = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::StopWatching {
            session: Some(Bounded::new(session)?),
        })
    }));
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
