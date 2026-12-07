//! Network usage and the user's themes.

use std::sync::Arc;

use kchess_contracts::core_api::SystemApi;
use kchess_contracts::types::{CustomThemeReport, UsageReport};

use crate::core::Core;
use kchess_contracts::error::{CoreError, Result};

impl SystemApi for Core {
    async fn usage(&self) -> Result<UsageReport> {
        self.usage.report().await
    }

    async fn free_space(&self) -> Result<Option<u64>> {
        let data_dir = self.data_dir();
        Ok(
            tokio::task::spawn_blocking(move || crate::disk::free_bytes(&data_dir))
                .await
                .ok()
                .flatten(),
        )
    }

    async fn profile_size(&self) -> Result<u64> {
        let data_dir = self.data_dir();
        tokio::task::spawn_blocking(move || kchess_host::disk::folder_bytes(&data_dir))
            .await
            .map_err(|cause| CoreError::caused_by("The profile's size could not be read.", cause))
    }

    async fn leftover_size(&self) -> Result<u64> {
        let data_dir = self.data_dir();
        tokio::task::spawn_blocking(move || crate::leftovers::bytes(&data_dir))
            .await
            .map_err(|cause| {
                CoreError::caused_by("The earlier versions' files could not be measured.", cause)
            })
    }

    async fn remove_leftovers(&self) -> Result<()> {
        let data_dir = self.data_dir();
        tokio::task::spawn_blocking(move || crate::leftovers::remove(&data_dir))
            .await
            .map_err(|cause| {
                CoreError::caused_by("The earlier versions' files could not be removed.", cause)
            })?
            .map_err(|cause| {
                CoreError::caused_by("The earlier versions' files could not be removed.", cause)
            })
    }

    async fn reset_usage(&self) -> Result<()> {
        self.usage.reset().await
    }

    async fn custom_themes(&self) -> Result<CustomThemeReport> {
        let (host, data_dir) = (Arc::clone(&self.host), self.data_dir());
        tokio::task::spawn_blocking(move || crate::themes::custom_themes(&*host, &data_dir))
            .await
            .map_err(|_| CoreError::new("Custom themes could not be read."))?
    }
}
