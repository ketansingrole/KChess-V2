//! What each account downloaded and keeps.

use kchess_contracts::types::UsageReport;

use super::Accounts;
use crate::loading::Turn;
use crate::log::ResultExt as _;

impl Accounts {
    /// The bytes downloaded for `username`.
    pub fn downloaded(&self, username: &str) -> f64 {
        self.usage
            .accounts
            .get(&username.to_lowercase())
            .map_or(0.0, |account| account.total.bytes_in as f64)
    }

    /// Games kept, and their bytes with the account's cache.
    pub fn stored(&self, username: &str) -> (f64, f64) {
        let storage = self
            .usage
            .storage
            .get(&username.to_lowercase())
            .copied()
            .unwrap_or_default();
        (
            storage.games as f64,
            (storage.bytes + storage.cache_bytes) as f64,
        )
    }

    /// Show the usage the read `turn` answered with, unless a later read started.
    pub(super) fn adopt_usage(
        &mut self,
        turn: Turn,
        usage: Result<UsageReport, kchess_contracts::CoreError>,
    ) {
        if self.usage_reads.is_current(turn)
            && let Some(usage) = usage.warn_on_err()
        {
            self.usage = usage;
        }
    }

    pub(super) fn total_downloaded(&self) -> f64 {
        self.usage
            .accounts
            .iter()
            .map(|(_, account)| account.total.bytes_in as f64)
            .sum()
    }
}
