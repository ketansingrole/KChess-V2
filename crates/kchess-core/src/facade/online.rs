//! Online play and challenges.

use kchess_contracts::check::{ChatText, FullFen, GameId, PresenceUsers, Uci, Username};
use kchess_contracts::core_api::OnlineApi;
use kchess_contracts::types::{
    Assistance, ChallengeInfo, ChatLine, ChatRoom, DeclineReason, GameLinks, OngoingGame,
    OnlineAction, OnlineBot, OnlineOptions, PresenceReport, Reply, Resumed, StartResult,
};

use crate::core::Core;
use kchess_contracts::error::{CoreError, Result};

impl Core {
    /// The open challenge `id`, or the error it is no longer open.
    fn known_challenge(&self, id: &str) -> Result<ChallengeInfo> {
        let found = self.services.online().challenges().get(id);
        found.ok_or_else(|| CoreError::new("That challenge is no longer open."))
    }
}

impl OnlineApi for Core {
    async fn start_online(&self, options: OnlineOptions) -> Result<StartResult> {
        self.services.online().start(&options).await
    }

    async fn resume_online(&self) -> Result<Option<Resumed>> {
        self.services.online().resume().await
    }

    async fn assistance_status(&self) -> Result<Assistance> {
        Ok(self.services.online().assistance())
    }

    async fn cancel_online(&self) -> Result<()> {
        self.services.online().cancel();
        Ok(())
    }

    async fn play_online(&self, id: GameId, r#move: Uci) -> Result<()> {
        self.services.online().move_uci(&id.0, &r#move.0).await
    }

    async fn correspondence_turn(
        &self,
        account: Username,
        id: GameId,
        fen: FullFen,
    ) -> Result<u32> {
        let online = self.services.online();
        online.correspondence_turn(&account.0, &id.0, &fen.0).await
    }

    async fn play_correspondence(
        &self,
        account: Username,
        id: GameId,
        fen: FullFen,
        plies: u32,
        r#move: Uci,
    ) -> Result<()> {
        let online = self.services.online();
        online
            .move_correspondence(&account.0, &id.0, &fen.0, plies, &r#move.0)
            .await
    }

    async fn online_action(&self, id: GameId, action: OnlineAction) -> Result<()> {
        self.services.online().action(&id.0, action).await
    }

    async fn online_chat(&self, id: GameId) -> Result<Vec<ChatLine>> {
        self.services.online().chat(&id.0).await
    }

    async fn send_chat(&self, id: GameId, room: ChatRoom, text: ChatText) -> Result<()> {
        let online = self.services.online();
        online.send_chat(&id.0, room.as_str(), &text.0).await
    }

    async fn presence(&self, usernames: PresenceUsers) -> Result<PresenceReport> {
        self.services.online().presence(&usernames.0).await
    }

    async fn challenges(&self) -> Result<Vec<ChallengeInfo>> {
        Ok(self.services.online().challenges().list())
    }

    async fn accept_challenge(&self, id: GameId) -> Result<()> {
        let challenge = self.known_challenge(&id.0)?;
        if challenge.direction != kchess_contracts::types::ChallengeDirection::In
            || !challenge.playable
        {
            let problem = challenge
                .problem
                .as_deref()
                .unwrap_or("Only challenges sent to you can be accepted.");
            return Err(CoreError::new(problem));
        }
        self.services.online().accept_challenge(&challenge).await?;
        self.services.online().challenges().remove(&id.0);
        Ok(())
    }

    async fn decline_challenge(&self, id: GameId, reason: DeclineReason) -> Result<()> {
        let challenge = self.known_challenge(&id.0)?;
        if challenge.direction != kchess_contracts::types::ChallengeDirection::In {
            return Err(CoreError::new("Withdraw your own challenge instead."));
        }
        let online = self.services.online();
        online
            .decline_challenge(&challenge, reason.as_str())
            .await?;
        online.challenges().remove(&id.0);
        Ok(())
    }

    async fn cancel_challenge(&self, id: GameId) -> Result<()> {
        let challenge = self.known_challenge(&id.0)?;
        if challenge.direction != kchess_contracts::types::ChallengeDirection::Out {
            return Err(CoreError::new("Decline a challenge sent to you instead."));
        }
        self.services
            .online()
            .withdraw_challenge(&challenge)
            .await?;
        self.services.online().challenges().remove(&id.0);
        Ok(())
    }

    async fn create_game_link(&self, options: OnlineOptions) -> Result<Reply<GameLinks>> {
        let account = match options.account.clone() {
            Some(account) => account,
            None => self
                .services
                .lichess()
                .connected_accounts()
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| CoreError::new("Connect your Lichess account in Settings first."))?,
        };
        let lichess = self.services.lichess();
        lichess.create_game_link(&account, &options).await
    }

    async fn cancel_game_link(&self, account: Username, id: GameId) -> Result<Reply<bool>> {
        self.services
            .lichess()
            .cancel_game_link(&account.0, &id.0)
            .await
    }

    async fn show_challenge(&self, account: Username, id: GameId) -> Result<Reply<ChallengeInfo>> {
        let shown = self
            .services
            .lichess()
            .show_challenge(&account.0, &id.0)
            .await?;
        Ok(match shown {
            Reply::Done(raw) => Reply::Done(
                self.services
                    .online()
                    .challenges()
                    .shown(&account.0, &raw)?,
            ),
            Reply::NeedsReconnect => Reply::NeedsReconnect,
        })
    }

    async fn online_bots(&self) -> Result<Vec<OnlineBot>> {
        self.services.lichess().online_bots().await
    }

    async fn ongoing_games(&self) -> Result<Vec<OngoingGame>> {
        self.services.online().ongoing().await
    }

    async fn open_game(&self, account: Username, id: GameId) -> Result<()> {
        self.services.online().open(&account.0, &id.0).await
    }
}
