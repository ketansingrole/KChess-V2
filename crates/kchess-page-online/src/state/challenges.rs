//! Challenges and games in progress: the account's challenges, the event stream kept open for
//! them, and the games waiting on a move.
use kchess_ui::text;

use super::*;

impl OnlineState {
    pub fn refresh_ongoing(&mut self, cx: &mut Context<Self>) {
        // A newer request either way: an answer still on its way (a poll overtaken by a change,
        // or from before signing out) must not bring back older games, or their notifications.
        if crate::accounts::handle(cx).read(cx).connected().is_empty() {
            self.ongoing_loading.stop();
            self.ongoing.clear();
            cx.notify();
            return;
        }
        let turn = self.ongoing_loading.start();
        let call = cx.global::<AppCore>().lookup(calls::OngoingGames {});
        let task = cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                if !this.ongoing_loading.settle(turn, "online-game", &answer) {
                    return;
                }
                if let Ok(games) = answer {
                    for game in &games {
                        let id = game.game_id.clone();
                        let mine = game.is_my_turn;
                        let before = this.turns.get(&id).copied();
                        if is_your_move_now(game, before, this.id()) {
                            crate::host::your_move(game, cx);
                        }
                        this.turns.insert(id, mine);
                    }
                    this.ongoing = games;
                }
                this.ongoing_loaded = true;
                cx.notify();
            })
            .ok();
        });
        self.ongoing_loading.hold(task);
    }

    /// The account whose event stream stays open while idle: one taking part in a tournament,
    /// else the active one when challenges are wanted.
    #[doc(hidden)]
    pub fn stay_connected(&mut self, cx: &mut Context<Self>) {
        let wanted = cx
            .try_global::<crate::settings::SettingsHandle>()
            .is_none_or(|settings| settings.0.read(cx).settings.core.receive_challenges);
        let turn = self.stay_connected_turns.start();
        let joined = cx.global::<AppCore>().request(calls::JoinedTournaments {});
        let active = crate::accounts::handle(cx)
            .read(cx)
            .active(cx)
            .unwrap_or_default();
        let core = cx.global::<AppCore>().clone();
        cx.spawn(async move |this, cx| {
            // Unknown tournaments leave the stream as it is: read as none, a player's tournament
            // stream would close.
            let Some(joined) = joined.await.warn_on_err() else {
                return;
            };
            // A later call names the account now: this one's would replace it.
            let current = this
                .update(cx, |this, _| this.stay_connected_turns.is_current(turn))
                .unwrap_or(false);
            if !current {
                return;
            }
            let now = kchess_games::now_ms() as f64;
            let current: Vec<_> = joined.iter().filter(|entry| entry.until > now).collect();
            let participant = current
                .iter()
                .find(|entry| entry.account == active)
                .or(current.last())
                .map(|entry| entry.account.clone());
            let account = participant.unwrap_or(if wanted { active } else { String::new() });
            if let Err(cause) = core
                .request(calls::build(|| {
                    Ok(calls::StayConnected {
                        account: OptionalAccount::new(account.clone())?,
                    })
                }))
                .await
            {
                log(&format!("staying connected failed: {cause:#}"));
            }
            if account.is_empty() {
                this.update(cx, |this, cx| {
                    this.lobby = None;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    #[doc(hidden)]
    pub fn load_challenges(&mut self, cx: &mut Context<Self>) {
        let read = self.challenge_reads.start();
        let call = cx.global::<AppCore>().lookup(calls::Challenges {});
        let task = cx.spawn(async move |this, cx| {
            if let Some(list) = call.await.warn_on_err() {
                this.update(cx, |this, cx| {
                    if !this.challenge_reads.is_current(read) {
                        return;
                    }
                    this.set_challenges(list);
                    cx.notify();
                })
                .ok();
            }
        });
        self.challenge_reads.hold(task);
    }

    /// The account's challenges as Lichess lists them, after those opened by their link.
    pub(crate) fn set_challenges(&mut self, mut list: Vec<ChallengeInfo>) {
        for opened in self.opened_challenges.iter().rev() {
            if !list.iter().any(|known| known.id == opened.id) {
                list.insert(0, opened.clone());
            }
        }
        self.challenges = list;
    }

    /// A challenge opened by its link: listed first until it is answered.
    pub(crate) fn open_challenge(&mut self, challenge: ChallengeInfo) {
        self.opened_challenges
            .retain(|known| known.id != challenge.id);
        self.opened_challenges.insert(0, challenge);
        let list = std::mem::take(&mut self.challenges);
        let list = list
            .into_iter()
            .filter(|known| {
                self.opened_challenges
                    .iter()
                    .all(|opened| opened.id != known.id)
            })
            .collect();
        self.set_challenges(list);
    }

    fn challenge_act(
        &mut self,
        id: String,
        call: impl Future<Output = Result<(), CoreError>> + 'static,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        self.busy_challenge = id.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                this.busy_challenge.clear();
                cx.notify();
                match answer {
                    Ok(_) => {
                        this.opened_challenges.retain(|opened| opened.id != id);
                        true
                    }
                    Err(cause) => {
                        notice(cx, kchess_ui_app::loading::failure("online-game", &cause));
                        false
                    }
                }
            })
            .unwrap_or(false)
        })
    }

    /// Accept a challenge: a live one opens on the board; a correspondence one joins the games.
    pub fn accept(&mut self, challenge: &ChallengeInfo, cx: &mut Context<Self>) -> Task<bool> {
        let id = challenge.id.clone();
        // A real-time game on the board stays there: the core refuses to open another, and the
        // board moved to the challenge meanwhile dropped that game's moves until it answered.
        let live = matches!(challenge.time_control, ChallengeTimeControl::Clock { .. });
        let prepare = live && !self.live_game_on();
        // The board's game before this one, put back if the core refuses the accept: the
        // board would otherwise follow a game that never started and drop the one still on.
        let before = prepare.then(|| {
            (
                self.model.online_account.clone(),
                self.model.online_id.clone(),
                self.model.online_status.clone(),
            )
        });
        if prepare {
            self.prepare_for_game(&challenge.account, &id);
        }
        let opponent = challenge.opponent.name.clone();
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AcceptChallenge {
                id: GameId::new(id.clone())?,
            })
        }));
        let done = self.challenge_act(id.clone(), call, cx);
        cx.spawn(async move |this, cx| {
            let done = done.await;
            if let (false, Some((account, previous, status))) = (done, before) {
                this.update(cx, |this, cx| {
                    if this.model.online_id == id {
                        this.model.online_account = account;
                        this.model.online_id = previous;
                        this.model.online_status = status;
                        cx.notify();
                    }
                })
                .ok();
            }
            if done && !live {
                this.update(cx, |this, cx| {
                    notice(
                        cx,
                        text::online::accepted_your_game_against_is_under(&opponent),
                    );
                    this.refresh_ongoing(cx);
                })
                .ok();
            }
            done && live
        })
    }

    pub fn decline(
        &mut self,
        challenge: &ChallengeInfo,
        reason: DeclineReason,
        cx: &mut Context<Self>,
    ) {
        let id = challenge.id.clone();
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::DeclineChallenge {
                id: GameId::new(id.clone())?,
                reason,
            })
        }));
        self.challenge_act(id, call, cx).detach();
    }

    pub(crate) fn withdraw(&mut self, challenge: &ChallengeInfo, cx: &mut Context<Self>) {
        let id = challenge.id.clone();
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::CancelChallenge {
                id: GameId::new(id.clone())?,
            })
        }));
        self.challenge_act(id, call, cx).detach();
    }

    /// The opponent's rematch offer for the game just finished.
    pub(crate) fn rematch_offer(&self) -> Option<ChallengeInfo> {
        let last = self.model.last_game.as_ref()?.id.as_str();
        self.challenges
            .iter()
            .find(|c| {
                c.direction == kchess_contracts::types::ChallengeDirection::In
                    && c.rematch_of.as_deref() == Some(last)
            })
            .cloned()
    }

    pub(super) fn start_polling_ongoing(&mut self, cx: &mut Context<Self>) {
        let minutes = cx
            .try_global::<crate::settings::SettingsHandle>()
            .map_or(5., |settings| {
                settings.0.read(cx).settings.core.correspondence_poll
            });
        if minutes <= 0. {
            self._ongoing_poll = None;
            return;
        }
        let every = Duration::from_secs_f64(minutes.max(1.) * 60.);
        self._ongoing_poll = Some(crate::timer::every(every, cx, |this, cx| {
            this.refresh_ongoing(cx);
            true
        }));
    }
}

/// A challenge's clock as its card and notice name it: "5+3", "2 days per move", "∞".
pub(crate) fn describe_control(control: &ChallengeTimeControl) -> String {
    match control {
        ChallengeTimeControl::Clock { limit, increment } => crate::widgets::time_control(
            limit.as_f64().unwrap_or_default() / 60.,
            increment.as_f64().unwrap_or_default(),
        ),
        ChallengeTimeControl::Correspondence { days } => {
            let days = days.as_f64().unwrap_or_default();
            kchess_ui::text::days_per_move(days.max(0.).round() as u64)
        }
        ChallengeTimeControl::Unlimited => "∞".into(),
    }
}

/// A challenge's notification: who sent it, then its clock, variant and whether it is rated
/// ("Alice (1800) challenges you", "5+3 · Standard · Rated").
pub fn challenge_alert(challenge: &ChallengeInfo) -> (String, String) {
    let opponent = &challenge.opponent;
    let name = &opponent.name;
    let title = match opponent
        .rating
        .as_ref()
        .and_then(serde_json::Number::as_f64)
    {
        Some(rating) => text::online::challenges_you(name, &rating),
        None => text::online::challenges_you_2(name),
    };
    let variant = &challenge.variant_name;
    let rated = if challenge.rated {
        text::online::RATED
    } else {
        text::online::CASUAL
    };
    let control = describe_control(&challenge.time_control);
    (title, format!("{control} · {variant} · {rated}"))
}
