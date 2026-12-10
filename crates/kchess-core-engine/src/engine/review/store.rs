//! The reviews in `kchess.db`: reading, saving and the synced games still to review.

use std::sync::Arc;

use serde_json::Value;

use super::{GameToReview, ReviewUpdate, StoredReview};
use crate::store::{Database, StoreContext, reviews};
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};

/// The automatic reviews look at most this many games per pass.
const REVIEW_LIMIT: usize = 300;

/// The reviews in `kchess.db`, through the one shared connection.
#[derive(Clone)]
#[doc(hidden)]
pub struct ReviewStore(Arc<Database>);

pub(crate) fn parse<T: serde::de::DeserializeOwned>(value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_READ_THE_REVIEW, cause)
    })
}

impl ReviewStore {
    pub fn new(database: Arc<Database>) -> ReviewStore {
        ReviewStore(database)
    }

    /// The review stored under `key`.
    pub(crate) async fn read_review(&self, key: &str) -> Result<Option<StoredReview>> {
        let key = key.to_string();
        self.0
            .read_async(move |ctx| reviews::read_review(ctx.host, ctx.db, &key))
            .await
    }

    /// Saves `review` unless a better one is stored (a Lichess review beats a local one, a
    /// finished one beats one in progress), links its game, and returns what is stored with its
    /// summary. Nothing is written, and None returned, when `current` no longer holds once the
    /// database admits the write.
    pub(crate) async fn write_review_if(
        &self,
        review: StoredReview,
        current: &(dyn Fn() -> bool + Sync),
    ) -> Result<Option<ReviewUpdate>> {
        self.0
            .write_admitted(|| {
                let wanted = current();
                Ok(move |ctx: &StoreContext| {
                    wanted
                        .then(|| reviews::write_review(ctx.host, ctx.db, review))
                        .transpose()
                })
            })
            .await
    }

    /// Whether the account is still on this device.
    pub(crate) async fn has_account(&self, username: &str) -> Result<bool> {
        let username = username.to_string();
        self.0
            .read_async(move |ctx| reviews::has_account(ctx.db, &username))
            .await
    }

    /// Marks these games as looked up on Lichess, unless `current` no longer holds once the
    /// database admits the write. Whether they were marked.
    #[doc(hidden)]
    pub async fn mark_checked_if(
        &self,
        ids: &[String],
        current: &(dyn Fn() -> bool + Sync),
    ) -> Result<bool> {
        let ids = ids.to_vec();
        self.0
            .write_admitted(|| {
                let wanted = current();
                let at = now_ms() as f64;
                Ok(move |ctx: &StoreContext| {
                    if wanted {
                        reviews::mark_checked(ctx.db, &ids, at)?;
                    }
                    Ok(wanted)
                })
            })
            .await
    }

    /// Finished games of these accounts with no finished review, newest first, played after
    /// `since` (ms).
    #[doc(hidden)]
    pub async fn games_to_review(
        &self,
        accounts: &[String],
        since: i64,
    ) -> Result<Vec<GameToReview>> {
        let accounts = accounts.to_vec();
        let value = self
            .0
            .read_async(move |ctx| {
                reviews::games_to_review(ctx.db, &accounts, since as f64, REVIEW_LIMIT as f64)
            })
            .await?;
        parse(value)
    }
}
