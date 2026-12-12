//! Lichess TV and broadcasts.

use kchess_contracts::check::{
    BroadcastPageNumber, BroadcastPlayerId, BroadcastQuery, GameId, GameIds, LichessId,
    LichessPictureUrl, PgnText, StreamUsers, TvChannelKey, Username, WatchSession,
};
use kchess_contracts::core_api::SpectateApi;
use kchess_contracts::types::{
    BroadcastAlert, BroadcastForm, BroadcastPage, BroadcastPlayer, BroadcastPlayerDetail,
    BroadcastPushed, BroadcastRoundForm, BroadcastRoundPlace, BroadcastRoundRef, BroadcastSummary,
    BroadcastTeam, BroadcastTourDetail, ChatLine, LichessPicture, LiveGame, LiveStreamer,
    MyBroadcastRound, PlayerGame, Reply, Simul, TvChannel, WatchTarget,
};

use crate::core::Core;
use crate::lichess::watch;
use crate::store::library;
use kchess_contracts::error::{CoreError, Result};

impl Core {
    fn refuse_watch_while_playing(&self) -> Result<()> {
        if self.services.online().playing() {
            return Err(CoreError::new(
                kchess_contracts::said::FINISH_YOUR_GAME_BEFORE_WATCHING_ANOTHER,
            ));
        }
        Ok(())
    }
}

impl SpectateApi for Core {
    async fn tv_channels(&self) -> Result<Vec<TvChannel>> {
        watch::tv_channels(self.services.lichess()).await
    }

    async fn watch(&self, target: WatchTarget) -> Result<u64> {
        self.refuse_watch_while_playing()?;
        Ok(self.services.spectator().mine().watch(target))
    }

    async fn watch_broadcast(&self, round_id: LichessId) -> Result<u64> {
        self.refuse_watch_while_playing()?;
        Ok(self
            .services
            .spectator()
            .mine()
            .watch_round(round_id.as_str()))
    }

    async fn stop_watching(&self, session: Option<WatchSession>) -> Result<()> {
        let session = session.map(|session| session.get());
        self.services.spectator().stop_mine(session);
        Ok(())
    }

    async fn current_game(&self, username: Username) -> Result<PlayerGame> {
        watch::current_game(self.services.lichess(), username.as_str()).await
    }

    async fn game_chat(&self, id: GameId) -> Result<Vec<ChatLine>> {
        watch::game_chat(self.services.lichess(), id.as_str()).await
    }

    async fn tv_channel_games(&self, channel: TvChannelKey) -> Result<Vec<LiveGame>> {
        watch::tv_channel_games(self.services.lichess(), channel.as_str()).await
    }

    async fn live_streamers(&self) -> Result<Vec<LiveStreamer>> {
        watch::live_streamers(self.services.lichess()).await
    }

    async fn current_simuls(&self) -> Result<Vec<Simul>> {
        watch::current_simuls(self.services.lichess()).await
    }

    async fn lichess_picture(&self, url: LichessPictureUrl) -> Result<LichessPicture> {
        self.services.pictures().fetch(url.as_str()).await
    }

    async fn watch_players_games(&self, usernames: StreamUsers) -> Result<u64> {
        self.refuse_watch_while_playing()?;
        Ok(self
            .services
            .spectator()
            .games()
            .follow_players(usernames.into_vec()))
    }

    async fn watch_games(&self, ids: GameIds) -> Result<u64> {
        self.refuse_watch_while_playing()?;
        self.services
            .spectator()
            .games()
            .follow_boards(ids.into_vec())
    }

    async fn add_watched_games(&self, session: WatchSession, ids: GameIds) -> Result<()> {
        self.refuse_watch_while_playing()?;
        self.services
            .spectator()
            .games()
            .add_boards(session.get(), ids.into_vec())
            .await
    }

    async fn stop_games(&self, session: WatchSession) -> Result<()> {
        self.services.spectator().games().stop(session.get());
        Ok(())
    }

    async fn broadcasts(&self, query: Option<BroadcastQuery>) -> Result<Vec<BroadcastSummary>> {
        let query = query.as_ref().map(|query| query.as_str());
        watch::broadcasts(self.services.lichess(), query).await
    }

    async fn broadcast_tour(&self, id: LichessId) -> Result<BroadcastTourDetail> {
        watch::broadcast_tour(self.services.lichess(), id.as_str()).await
    }

    async fn broadcast_round(&self, id: LichessId) -> Result<BroadcastRoundPlace> {
        watch::broadcast_round(self.services.lichess(), id.as_str()).await
    }

    async fn broadcast_alerts(&self) -> Result<Vec<BroadcastAlert>> {
        self.database
            .read_async(|ctx| library::broadcast_alerts(ctx.host, ctx.db))
            .await
    }

    async fn set_broadcast_alert(
        &self,
        tour_id: LichessId,
        on: bool,
        round_id: Option<LichessId>,
    ) -> Result<Vec<BroadcastAlert>> {
        let (tour, round) = (
            tour_id.into_string(),
            round_id.map(|round| round.into_string()),
        );
        // Turning one on, or one round of a whole tournament's off, needs its rounds as they are.
        let detail = if on || round.is_some() {
            Some(watch::broadcast_tour(self.services.lichess(), &tour).await?)
        } else {
            None
        };
        let alerts = self
            .database
            .write_async(move |ctx| {
                library::change_broadcast_alerts(ctx.host, ctx.db, |alerts| {
                    watch::alerts::set(alerts, &tour, round.as_deref(), on, detail.as_ref())
                })
            })
            .await?;
        self.broadcast_alerts.wake();
        Ok(alerts)
    }

    async fn official_broadcasts(&self) -> Result<Vec<BroadcastSummary>> {
        watch::official_broadcasts(self.services.lichess()).await
    }

    async fn user_broadcasts(
        &self,
        username: Username,
        page: Option<BroadcastPageNumber>,
    ) -> Result<BroadcastPage> {
        let page = page.map_or(1, |page| page.get());
        watch::user_broadcasts(self.services.lichess(), username.as_str(), page).await
    }

    async fn my_broadcast_rounds(&self, account: Username) -> Result<Reply<Vec<MyBroadcastRound>>> {
        watch::my_broadcast_rounds(self.services.lichess(), account.as_str()).await
    }

    async fn broadcast_players(&self, tour_id: LichessId) -> Result<Vec<BroadcastPlayer>> {
        watch::broadcast_players(self.services.lichess(), tour_id.as_str()).await
    }

    async fn broadcast_player_games(
        &self,
        tour_id: LichessId,
        player: BroadcastPlayerId,
    ) -> Result<BroadcastPlayerDetail> {
        watch::broadcast_player_games(self.services.lichess(), tour_id.as_str(), player.as_str())
            .await
    }

    async fn broadcast_teams(&self, tour_id: LichessId) -> Result<Vec<BroadcastTeam>> {
        watch::broadcast_teams(self.services.lichess(), tour_id.as_str()).await
    }

    async fn watch_broadcast_tour(
        &self,
        tour_id: LichessId,
        group_id: Option<LichessId>,
    ) -> Result<u64> {
        self.refuse_watch_while_playing()?;
        let group = group_id.as_ref().map(|group| group.as_str());
        Ok(self
            .services
            .spectator()
            .mine()
            .watch_tour(tour_id.as_str(), group))
    }

    async fn create_broadcast(
        &self,
        account: Username,
        form: BroadcastForm,
    ) -> Result<Reply<BroadcastTourDetail>> {
        watch::create_broadcast(self.services.lichess(), account.as_str(), &form).await
    }

    async fn update_broadcast(
        &self,
        account: Username,
        tour_id: LichessId,
        form: BroadcastForm,
    ) -> Result<Reply<bool>> {
        watch::update_broadcast(
            self.services.lichess(),
            account.as_str(),
            tour_id.as_str(),
            &form,
        )
        .await
    }

    async fn create_broadcast_round(
        &self,
        account: Username,
        tour_id: LichessId,
        round: BroadcastRoundForm,
    ) -> Result<Reply<BroadcastRoundRef>> {
        watch::create_broadcast_round(
            self.services.lichess(),
            account.as_str(),
            tour_id.as_str(),
            &round,
        )
        .await
    }

    async fn update_broadcast_round(
        &self,
        account: Username,
        round_id: LichessId,
        round: BroadcastRoundForm,
    ) -> Result<Reply<BroadcastRoundRef>> {
        watch::update_broadcast_round(
            self.services.lichess(),
            account.as_str(),
            round_id.as_str(),
            &round,
        )
        .await
    }

    async fn reset_broadcast_round(
        &self,
        account: Username,
        round_id: LichessId,
    ) -> Result<Reply<bool>> {
        watch::reset_broadcast_round(self.services.lichess(), account.as_str(), round_id.as_str())
            .await
    }

    async fn push_broadcast_round(
        &self,
        account: Username,
        round_id: LichessId,
        pgn: PgnText,
    ) -> Result<Reply<BroadcastPushed>> {
        watch::push_broadcast_round(
            self.services.lichess(),
            account.as_str(),
            round_id.as_str(),
            pgn.as_str(),
        )
        .await
    }
}
