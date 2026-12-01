//! Chess.com players: their games sync like Lichess games (`crate::chesscom`).

use kchess_contracts::check::ChesscomUsername;
use kchess_contracts::core_api::ChesscomApi;
use kchess_contracts::types::{ChesscomAccount, ChesscomPlayer};

use crate::core::Core;
use crate::store::chesscom;
use kchess_contracts::error::Result;

impl ChesscomApi for Core {
    async fn chesscom_accounts(&self) -> Result<Vec<ChesscomAccount>> {
        self.database
            .read_async(|ctx| chesscom::accounts(ctx.db))
            .await
    }

    async fn add_chesscom_account(
        &self,
        username: ChesscomUsername,
    ) -> Result<Vec<ChesscomAccount>> {
        self.chesscom.add(&username.0).await
    }

    async fn remove_chesscom_account(
        &self,
        username: ChesscomUsername,
    ) -> Result<Vec<ChesscomAccount>> {
        // A review running or queued for the player's games would write them back after the
        // removal deleted them.
        self.reviews
            .discard_account_reviews(&[kchess_domain::chesscom::account_of(&username.0)]);
        self.chesscom.remove(&username.0).await
    }

    async fn sync_chesscom_games(
        &self,
        username: Option<ChesscomUsername>,
    ) -> Result<Vec<ChesscomAccount>> {
        self.chesscom
            .sync(username.as_ref().map(|name| name.0.as_str()))
            .await
    }

    async fn chesscom_player(&self, username: ChesscomUsername) -> Result<ChesscomPlayer> {
        self.chesscom.profile(&username.0).await
    }
}
