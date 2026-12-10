//! The computer's moves: what the rules ask for, and the engine's or the human-like opponent's
//! search that answers it.

use super::*;
use kchess_contracts::types::{BestMoveOptions, LookupOptionsFields};
use kchess_ui::text;

impl ComputerPage {
    /// Carry out what a transition asks, in order.
    pub(crate) fn perform(
        &mut self,
        effects: Result<Vec<Effect>, kchess_contracts::said::Said>,
        cx: &mut Context<Self>,
    ) {
        let effects = match effects {
            Ok(effects) => effects,
            Err(cause) => {
                self.log_warn(&cause.english());
                return;
            }
        };
        for effect in effects {
            match effect {
                Effect::StopEngine => {
                    let stop = cx.global::<AppCore>().request(calls::StopEngine {});
                    cx.background_executor()
                        .spawn(async move {
                            if let Err(cause) = stop.await {
                                crate::log::write(
                                    Level::Warn,
                                    "computer-game",
                                    &format!("Could not stop engine: {}", cause.message),
                                );
                            }
                        })
                        .detach();
                }
                Effect::ComputerTurn => {
                    // The player acted (a move, a takeback, a new game): search afresh.
                    self.retried = false;
                    self.stalled = false;
                    self.computer_turn(cx)
                }
                Effect::Moved { san, computer } => {
                    crate::sound::move_sound_in(&san, self.game.setup().variant, cx);
                    // Settings decide whether this reaches the player, and how.
                    if computer {
                        kchess_ui_app::notifications::announce(
                            kchess_ui_app::notifications::Announcement {
                                kind: kchess_contracts::types::NotificationKind::ComputerMove,
                                title: text::computer::moved(self.opponent_name()),
                                body: text::computer::your_move(&san),
                                link: kchess_contracts::types::NotificationLink::ComputerGame,
                                key: None,
                            },
                            cx,
                        );
                    }
                }
                Effect::Flagged => crate::sound::play(crate::sound::Sound::LowTime, cx),
                // The check resumes the game once the engine answers ready, which searches again;
                // a second failure in a row waits for Try again, or an engine that reports ready
                // but keeps failing is searched forever.
                Effect::Failed => {
                    self.stalled = self.retried;
                    self.retried = true;
                    self.check_engine(cx);
                }
                Effect::Cancelled => {}
            }
        }
    }

    /// Start the engine's search when it is the engine's turn.
    pub(crate) fn computer_turn(&mut self, cx: &mut Context<Self>) {
        // The saved game comes first; loading it takes the computer's turn.
        if !self.saver.loaded() || self.stalled {
            return;
        }
        let host = self.host();
        let request = match self.game.search_start(&host) {
            Ok(Some(request)) => request,
            Ok(None) => return,
            Err(cause) => return self.log_warn(&cause.english()),
        };
        let opening = self.game.setup().is_standard_start()
            && self.out_of_games.is_none_or(|at| request.count < at);
        match self.game.opponent() {
            Opponent::Player(sparring) if opening => self.move_from_games(request, sparring, cx),
            Opponent::People(band) if opening && request.count < human::OPENING_PLIES => {
                self.move_from_explorer(request, band, cx)
            }
            Opponent::People(band) => self.human_search(request, band, cx),
            Opponent::Player(_) | Opponent::Engine => self.engine_search(request, cx),
        }
    }

    /// The position the computer is to move in, as a FEN.
    fn search_fen(&self, request: &SearchRequest) -> Result<Fen, kchess_contracts::CoreError> {
        Fen::new(
            self.position_at(request.count)
                .as_ref()
                .map(kchess_domain::rules::make_fen)
                .unwrap_or_default(),
        )
    }

    /// A move people of `band` played here on Lichess, drawn as often as they played it; the
    /// search plays once their games are too few. When the explorer cannot answer (refused,
    /// offline, no login), the search plays for the rest of the game.
    fn move_from_explorer(&mut self, request: SearchRequest, band: u32, cx: &mut Context<Self>) {
        let lookup = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PositionLookup {
                kind: PositionLookupKind::Opening,
                fen: self.search_fen(&request)?,
                options: Some(LookupOptions::new(LookupOptionsFields {
                    speeds: Some(vec![Speed::Blitz, Speed::Rapid, Speed::Classical]),
                    ratings: Some(vec![band]),
                    ..LookupOptionsFields::default()
                })?),
            })
        }));
        cx.notify();
        self.search = Some(cx.spawn(async move |this, cx| {
            let found = lookup.await.warn_on_err();
            this.update(cx, |this, cx| {
                let Some(found) = found else {
                    this.out_of_games = Some(0);
                    return this.human_search(request, band, cx);
                };
                let roll = kchess_games::random_unit().warn_on_err().unwrap_or(0.0);
                match human::from_games(&played_counts(found), roll) {
                    Some(uci) => this.search_finished(&request, Ok(uci), cx),
                    None => {
                        this.out_of_games = Some(request.count);
                        this.human_search(request, band, cx);
                    }
                }
            })
            .ok();
        }));
    }

    /// The move people of `band` would play here, from the engine's lines.
    fn human_search(&mut self, request: SearchRequest, band: u32, cx: &mut Context<Self>) {
        let search = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::HumanMove {
                moves: Moves::new(request.moves.clone())?,
                rating: Bounded::new(u64::from(band))?,
                options: Some(BestMoveOptions::new((&request.options).into())?),
            })
        }));
        cx.notify();
        self.search = Some(cx.spawn(async move |this, cx| {
            let reply = search.await;
            this.update(cx, |this, cx| this.search_finished(&request, reply, cx))
                .ok();
        }));
    }

    /// The imitated player's move here, drawn from their games as often as they played it; the
    /// engine searches instead when they have none.
    fn move_from_games(
        &mut self,
        request: SearchRequest,
        sparring: Sparring,
        cx: &mut Context<Self>,
    ) {
        let lookup = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PositionLookup {
                kind: PositionLookupKind::Database,
                fen: self.search_fen(&request)?,
                options: Some(LookupOptions::new(LookupOptionsFields {
                    database: Some(sparring.database),
                    player: Some(sparring.player),
                    color: Some(!self.user_color()),
                    ..LookupOptionsFields::default()
                })?),
            })
        }));
        cx.notify();
        self.search = Some(cx.spawn(async move |this, cx| {
            let found = lookup.await.warn_on_err();
            this.update(cx, |this, cx| {
                let moves = found.map(played_counts).unwrap_or_default();
                let roll = kchess_games::random_unit().warn_on_err().unwrap_or(0.0);
                match computer::pick_from_games(&moves, roll) {
                    Some(uci) => this.search_finished(&request, Ok(uci), cx),
                    None => {
                        this.out_of_games = Some(request.count);
                        this.engine_search(request, cx);
                    }
                }
            })
            .ok();
        }));
    }

    /// The engine's search for the computer's move.
    fn engine_search(&mut self, request: SearchRequest, cx: &mut Context<Self>) {
        let search = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::BestMove {
                moves: Moves::new(request.moves.clone())?,
                level: request.level,
                options: Some(BestMoveOptions::new((&request.options).into())?),
            })
        }));
        cx.notify();
        self.search = Some(cx.spawn(async move |this, cx| {
            let reply = search.await;
            this.update(cx, |this, cx| this.search_finished(&request, reply, cx))
                .ok();
        }));
    }

    fn search_finished(
        &mut self,
        request: &SearchRequest,
        reply: Result<String, kchess_contracts::CoreError>,
        cx: &mut Context<Self>,
    ) {
        let host = self.host();
        let effects = match reply {
            Ok(reply) => {
                self.error = None;
                self.retried = false;
                self.game.search_reply(request, &reply, &host)
            }
            Err(cause) => {
                if !cause.aborted {
                    self.log_warn(&text::computer::engine_operation_failed(&cause.message));
                    self.error = Some(cause.said);
                }
                self.game.search_failed(request)
            }
        };
        self.perform(Ok(effects), cx);
        self.changed(cx);
    }
}

/// Each move a lookup lists, with how many of its games played it.
fn played_counts(lookup: PositionLookup) -> Vec<(String, u64)> {
    lookup
        .saved
        .moves
        .into_iter()
        .map(|played| {
            let games = [played.white, played.draws, played.black]
                .into_iter()
                .flatten()
                .sum::<i64>();
            (played.uci, u64::try_from(games).unwrap_or(0))
        })
        .collect()
}
