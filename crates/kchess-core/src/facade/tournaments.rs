//! Lichess tournaments.

use kchess_contracts::check::{
    DatabaseName, GameId, LeaderCount, LichessId, OptionalAccount, ResultCount, RoundDate,
    StandingPage, TeamId, TeamIds, TournamentId, TournamentPassword, Username,
};
use kchess_contracts::core_api::TournamentsApi;
use kchess_contracts::done_or_reconnect;
use kchess_contracts::types::JoinedTournament;
use kchess_contracts::types::{
    BulkPairing, GameDbSaved, NewArena, NewBulkPairing, NewSwiss, PlayedTournament, Reply,
    TeamStanding, TournamentDetail, TournamentList, TournamentStanding, TournamentStatus,
    TournamentSummary, TournamentSystem,
};

use crate::core::Core;
use crate::host::Level;
use crate::lichess::online::OnlineSession;
use crate::lichess::online::session::RETRY;
use crate::lichess::tournaments;
use crate::store::Database;
use crate::store::library;
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// How many times each tournament's memberships changed in this core, for the whole event and
/// for each account. A lookup or a join reads its account's count as it begins, and its write
/// applies only when the count is the same: an answer from before a join, a leave or both
/// meanwhile is older than what is kept. Another account's join is not: it once made the
/// second of two accounts joining one event remember nothing.
#[derive(Default)]
pub(crate) struct MembershipChanges(Mutex<HashMap<String, u64>>);

impl MembershipChanges {
    fn key(system: TournamentSystem, id: &str, account: Option<&str>) -> String {
        match account {
            Some(account) => format!("{system:?}/{id}/{}", account.to_ascii_lowercase()),
            None => format!("{system:?}/{id}"),
        }
    }

    /// The count now of the account's membership: the event's changes and its own. Both only
    /// grow, so their sum is the same only while neither changed.
    fn seen(&self, system: TournamentSystem, id: &str, account: &str) -> u64 {
        let counts = crate::tasks::lock(&self.0);
        let count = |account| {
            counts
                .get(&Self::key(system, id, account))
                .copied()
                .unwrap_or(0)
        };
        count(None) + count(Some(account))
    }

    /// Whether the account's count is still `seen`.
    fn unchanged(&self, system: TournamentSystem, id: &str, account: &str, seen: u64) -> bool {
        self.seen(system, id, account) == seen
    }

    /// One account's membership changed, or every account's without one.
    fn changed(&self, system: TournamentSystem, id: &str, account: Option<&str>) {
        *crate::tasks::lock(&self.0)
            .entry(Self::key(system, id, account))
            .or_default() += 1;
    }
}

impl Core {
    /// Hands the arenas the accounts are in now to the online session, which locks help while
    /// there is one (`lichess/online/session/arenas.rs`). Called after every change to the
    /// memberships, and as the core starts.
    pub(crate) async fn sync_arenas(&self) -> Result<()> {
        arenas_now(&self.database, self.services.online()).await
    }

    /// `sync_arenas` in the background, for what cannot wait for it: its failure is logged.
    pub(crate) fn sync_arenas_later(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (database, online) = (Arc::clone(&self.database), self.services.online().clone());
        let host = Arc::clone(&self.host);
        crate::tasks::spawn_on(&runtime, async move {
            if let Err(cause) = arenas_now(&database, &online).await {
                host.log(
                    Level::Warn,
                    "tournaments",
                    &format!("The joined arenas could not be read: {}", cause.message),
                );
            }
        });
    }

    /// The joined event's details could not be read: they are asked again while the failure is
    /// one for now (`RETRY`), and its end, once known, replaces the day it was kept for. Kept a
    /// day, an arena that ended unseen locked help that long (2026-12-03, `simulation::tournaments`).
    fn learn_end_later(&self, entry: JoinedTournament) {
        let (system, id, account) = (entry.system, entry.id.clone(), entry.account.clone());
        let seen = self.memberships.seen(system, &id, &account);
        let lichess = Arc::clone(self.services.lichess());
        let (database, memberships) = (Arc::clone(&self.database), Arc::clone(&self.memberships));
        let (online, host) = (self.services.online().clone(), Arc::clone(&self.host));
        crate::tasks::spawn(async move {
            let read = RETRY
                .run_after_a_failure(CoreError::is_transient, || {
                    tournaments::tournament(&lichess, system, &id, &account, 1)
                })
                .await;
            let Ok(detail) = read else {
                return;
            };
            let Some(until) = detail.summary.finishes_at else {
                return;
            };
            let entry = JoinedTournament {
                name: detail.summary.name,
                until: until as f64,
                ..entry
            };
            let written = database
                .write_async(move |ctx| {
                    // A leave, a join again or a sign-out meanwhile is newer: it stays as it is.
                    if !memberships.unchanged(system, &entry.id, &entry.account, seen) {
                        return Ok(());
                    }
                    let now = now_ms() as f64;
                    let still = library::joined_tournaments(ctx.host, ctx.db, now)?
                        .iter()
                        .any(|kept| {
                            kept.system == system
                                && kept.id == entry.id
                                && kept.joined_by(&entry.account)
                        });
                    if still {
                        library::remember_tournament(ctx.host, ctx.db, &entry, now)?;
                    }
                    Ok(())
                })
                .await;
            if let Err(cause) = async {
                written?;
                arenas_now(&database, &online).await
            }
            .await
            {
                host.log(
                    Level::Warn,
                    "tournaments",
                    &format!(
                        "The joined event's end could not be kept: {}",
                        cause.message
                    ),
                );
            }
        });
    }

    /// Forgets one account's membership of a tournament, or every account's without one; with
    /// `unchanged_since`, only when its memberships did not change after that count was read.
    /// A `Change` counts as one (a leave, the event finished): a join under way then keeps
    /// nothing. A lookup's forget does not: its answer is never newer than a join's success,
    /// and counted, it made a join under way keep nothing although Lichess had it entered.
    async fn forget_tournament(
        &self,
        system: TournamentSystem,
        id: &str,
        account: Option<&str>,
        unchanged_since: Option<u64>,
        counted: Forget,
    ) -> Result<()> {
        let id = id.to_owned();
        let account = account.map(str::to_owned);
        let memberships = Arc::clone(&self.memberships);
        self.database
            .write_async(move |ctx| {
                let unchanged = |seen| {
                    // Only an account's own lookup or leave asks: its count is that account's.
                    let account = account.as_deref().unwrap_or_default();
                    memberships.unchanged(system, &id, account, seen)
                };
                if unchanged_since.is_some_and(|seen| !unchanged(seen)) {
                    return Ok(());
                }
                library::forget_tournament(ctx.host, ctx.db, system, &id, account.as_deref())?;
                if counted == Forget::Change {
                    memberships.changed(system, &id, account.as_deref());
                }
                Ok(())
            })
            .await?;
        self.sync_arenas().await
    }
}

/// The arenas the accounts are in now, handed to `online` (`Core::sync_arenas`).
async fn arenas_now(database: &Arc<Database>, online: &OnlineSession) -> Result<()> {
    let read = online.arenas_reading();
    let now = now_ms() as f64;
    let joined = database
        .read_async(move |ctx| library::joined_tournaments(ctx.host, ctx.db, now))
        .await?;
    let arenas = joined
        .into_iter()
        .filter(|entry| entry.system == TournamentSystem::Arena)
        .map(|entry| entry.until)
        .collect();
    online.set_arenas(read, arenas);
    Ok(())
}

/// Whether a forget is a change a join under way must yield to (`forget_tournament`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Forget {
    Change,
    Lookup,
}

/// A call's `Reply<()>` as the facade answers it: `true` once done.
fn done<E: Into<kchess_contracts::error::CoreError>>(
    reply: std::result::Result<Reply<()>, E>,
) -> Result<Reply<bool>> {
    Ok(reply.map_err(Into::into)?.map(|()| true))
}

impl TournamentsApi for Core {
    async fn tournaments(&self, account: OptionalAccount) -> Result<TournamentList> {
        tournaments::tournaments(self.services.lichess(), account.as_str()).await
    }

    async fn tournament(
        &self,
        system: TournamentSystem,
        id: TournamentId,
        account: OptionalAccount,
        page: Option<StandingPage>,
    ) -> Result<TournamentDetail> {
        let page = page.map_or(1, |page| page.get() as u32);
        let lichess = self.services.lichess();
        // Whether the account's membership was kept as the lookup began, and the count of changes
        // then: one a join kept meanwhile (another window), or a leave and a join again, is newer
        // than this answer, which an answer from before them erased, and pairings stopped keeping
        // the account's stream open.
        let changes = self.memberships.seen(system, id.as_str(), account.as_str());
        let was_kept = if system == TournamentSystem::Arena && !account.is_empty() {
            let (tournament, name) = (id.as_str().to_owned(), account.as_str().to_owned());
            let now = now_ms() as f64;
            self.database
                .read_async(move |ctx| library::joined_tournaments(ctx.host, ctx.db, now))
                .await?
                .iter()
                .any(|entry| {
                    entry.system == system && entry.id == tournament && entry.joined_by(&name)
                })
        } else {
            false
        };
        let (detail, signed) =
            tournaments::tournament_signed(lichess, system, id.as_str(), account.as_str(), page)
                .await?;
        // An event that is over is over for every account. A finished Swiss event's was kept
        // for good (2026-12-03, `simulation::tournaments`), its account's stream open for it.
        if detail.summary.status == TournamentStatus::Finished {
            self.forget_tournament(system, id.as_str(), None, None, Forget::Change)
                .await?;
        } else if system == TournamentSystem::Arena
            && was_kept
            // An anonymous answer (the login unreadable) has no place for anyone.
            && signed
            && detail.me.as_ref().is_none_or(|me| me.withdraw)
        {
            // `me` is the looked-up account's place only: another account's stays. A Swiss
            // event's detail says nothing of the account's place.
            self.forget_tournament(
                system,
                id.as_str(),
                Some(account.as_str()),
                Some(changes),
                Forget::Lookup,
            )
            .await?;
        }
        Ok(detail)
    }

    async fn join_tournament(
        &self,
        system: TournamentSystem,
        id: TournamentId,
        account: Username,
        password: Option<TournamentPassword>,
        team: Option<TeamId>,
    ) -> Result<Reply<bool>> {
        let (id, name) = (id.into_string(), account.into_string());
        let password = password.as_ref().map(|password| password.as_str());
        let team = team.as_ref().map(|team| team.as_str());
        let lichess = self.services.lichess();
        // A logout or removal meanwhile ends the join's work: it keeps no stream open and
        // remembers no tournament for an account that is gone.
        let epoch = lichess.account_epoch(&name);
        let current = || lichess.account_epoch(&name) == epoch;
        // A leave (another window) while this join waits for the details is newer: the join
        // remembers nothing then. It once wrote the membership back after the leave forgot it,
        // and the account's stream stayed open for a tournament it had left.
        let changes = self.memberships.seen(system, &id, &name);
        let result =
            done(tournaments::join_tournament(lichess, system, &id, &name, password, team).await)?;
        if result != Reply::Done(true) || !current() {
            return Ok(result);
        }
        // Pairings arrive on the event stream: keep it open while in the tournament.
        self.services.online().stay_connected(&name);
        let now = now_ms();
        // Arenas end at `finishesAt`; Swiss events have no fixed end, so allow a day.
        let mut entry = JoinedTournament {
            system,
            id: id.clone(),
            account: name.clone(),
            name: id.clone(),
            until: (now + 86_400_000i64) as f64,
        };
        let unknown_end = match tournaments::tournament(lichess, system, &id, &name, 1).await {
            Ok(detail) => {
                entry.name = detail.summary.name;
                if let Some(finishes_at) = detail.summary.finishes_at {
                    entry.until = finishes_at as f64;
                }
                false
            }
            Err(cause) => {
                self.host.log(
                    Level::Warn,
                    "tournaments",
                    &format!(
                        "Joined tournament details are unavailable: id={id} {}",
                        cause.message
                    ),
                );
                cause.is_transient()
            }
        };
        if !current() {
            return Ok(result);
        }
        let memberships = Arc::clone(&self.memberships);
        let kept = entry.clone();
        self.database
            .write_async(move |ctx| {
                if !memberships.unchanged(system, &entry.id, &entry.account, changes) {
                    return Ok(());
                }
                library::remember_tournament(ctx.host, ctx.db, &entry, now as f64)?;
                memberships.changed(system, &entry.id, Some(&entry.account));
                Ok(())
            })
            .await?;
        self.sync_arenas().await?;
        if unknown_end {
            self.learn_end_later(kept);
        }
        Ok(result)
    }

    async fn leave_tournament(
        &self,
        system: TournamentSystem,
        id: TournamentId,
        account: Username,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        // A join (another window) kept while this leave waited for Lichess may be the newer:
        // its place stays. Forgotten, the account's stream closed while Lichess had it entered.
        let changes = self.memberships.seen(system, id.as_str(), account.as_str());
        let left =
            tournaments::leave_tournament(lichess, system, id.as_str(), account.as_str()).await;
        let result = done(left)?;
        if result == Reply::Done(true) {
            self.forget_tournament(
                system,
                id.as_str(),
                Some(account.as_str()),
                Some(changes),
                Forget::Change,
            )
            .await?;
        }
        Ok(result)
    }

    async fn create_tournament(
        &self,
        account: Username,
        arena: NewArena,
    ) -> Result<Reply<TournamentSummary>> {
        let lichess = self.services.lichess();
        tournaments::create_tournament(lichess, account.as_str(), &arena).await
    }

    async fn update_tournament(
        &self,
        account: Username,
        id: TournamentId,
        arena: NewArena,
    ) -> Result<Reply<TournamentSummary>> {
        let lichess = self.services.lichess();
        tournaments::update_tournament(lichess, account.as_str(), id.as_str(), &arena).await
    }

    async fn terminate_tournament(
        &self,
        system: TournamentSystem,
        id: TournamentId,
        account: Username,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        let result = done(
            tournaments::terminate_tournament(lichess, system, id.as_str(), account.as_str()).await,
        )?;
        if result == Reply::Done(true) {
            // An event that is over is over for every account that joined it.
            self.forget_tournament(system, id.as_str(), None, None, Forget::Change)
                .await?;
        }
        Ok(result)
    }

    async fn update_team_battle(
        &self,
        account: Username,
        id: TournamentId,
        teams: TeamIds,
        leaders: LeaderCount,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        done(
            tournaments::update_team_battle(
                lichess,
                account.as_str(),
                id.as_str(),
                teams.as_slice(),
                leaders.get(),
            )
            .await,
        )
    }

    async fn tournament_results(
        &self,
        id: TournamentId,
        nb: Option<ResultCount>,
    ) -> Result<Vec<TournamentStanding>> {
        let nb = nb.map_or(100, |nb| nb.get());
        tournaments::tournament_results(self.services.lichess(), id.as_str(), nb).await
    }

    async fn tournament_teams(&self, id: TournamentId) -> Result<Vec<TeamStanding>> {
        tournaments::tournament_teams(self.services.lichess(), id.as_str()).await
    }

    async fn created_tournaments(&self, username: Username) -> Result<Vec<TournamentSummary>> {
        tournaments::created_tournaments(self.services.lichess(), username.as_str()).await
    }

    async fn played_tournaments(&self, username: Username) -> Result<Vec<PlayedTournament>> {
        tournaments::played_tournaments(self.services.lichess(), username.as_str()).await
    }

    async fn create_swiss(
        &self,
        account: Username,
        team: TeamId,
        swiss: NewSwiss,
    ) -> Result<Reply<TournamentSummary>> {
        let lichess = self.services.lichess();
        tournaments::create_swiss(lichess, account.as_str(), team.as_str(), &swiss).await
    }

    async fn update_swiss(
        &self,
        account: Username,
        id: TournamentId,
        swiss: NewSwiss,
    ) -> Result<Reply<TournamentSummary>> {
        let lichess = self.services.lichess();
        tournaments::update_swiss(lichess, account.as_str(), id.as_str(), &swiss).await
    }

    async fn schedule_swiss_round(
        &self,
        account: Username,
        id: TournamentId,
        date: RoundDate,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        done(
            tournaments::schedule_swiss_round(lichess, account.as_str(), id.as_str(), date.get())
                .await,
        )
    }

    async fn swiss_trf(&self, id: TournamentId) -> Result<String> {
        tournaments::swiss_trf(self.services.lichess(), id.as_str()).await
    }

    async fn bulk_pairings(&self, account: Username) -> Result<Reply<Vec<BulkPairing>>> {
        self.services
            .lichess()
            .bulk_pairings(account.as_str())
            .await
    }

    async fn bulk_pairing(&self, account: Username, id: LichessId) -> Result<Reply<BulkPairing>> {
        self.services
            .lichess()
            .bulk_pairing(account.as_str(), id.as_str())
            .await
    }

    async fn create_bulk_pairing(
        &self,
        account: Username,
        pairing: NewBulkPairing,
    ) -> Result<Reply<BulkPairing>> {
        self.services
            .lichess()
            .create_bulk_pairing(account.as_str(), &pairing)
            .await
    }

    async fn cancel_bulk_pairing(&self, account: Username, id: LichessId) -> Result<Reply<bool>> {
        self.services
            .lichess()
            .cancel_bulk_pairing(account.as_str(), id.as_str())
            .await
    }

    async fn start_bulk_pairing_clocks(
        &self,
        account: Username,
        id: LichessId,
    ) -> Result<Reply<bool>> {
        self.services
            .lichess()
            .start_bulk_pairing_clocks(account.as_str(), id.as_str())
            .await
    }

    async fn bulk_pairing_games(
        &self,
        account: Username,
        id: LichessId,
        name: DatabaseName,
    ) -> Result<Reply<GameDbSaved>> {
        let pgn = done_or_reconnect!(
            self.services
                .lichess()
                .bulk_pairing_games(account.as_str(), id.as_str())
                .await?
        );
        if pgn.trim().is_empty() {
            return Err(kchess_contracts::error::CoreError::new(
                kchess_contracts::said::THIS_BULK_PAIRING_HAS_NO_GAMES_YET,
            ));
        }
        let saved = self
            .gamedb
            .add_games(crate::gamedb::edit::Into::New(name.into_string()), pgn)
            .await?;
        Ok(Reply::Done(saved))
    }

    async fn start_game_clocks(
        &self,
        game: GameId,
        white: Username,
        black: Username,
    ) -> Result<Reply<bool>> {
        self.services
            .lichess()
            .start_game_clocks(game.as_str(), white.as_str(), black.as_str())
            .await
    }
}
