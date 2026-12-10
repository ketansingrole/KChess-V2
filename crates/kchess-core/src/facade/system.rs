//! Network usage and the user's themes.

use std::sync::Arc;

use kchess_contracts::core_api::{AiApi as _, SystemApi};
use kchess_contracts::types::{CustomThemeReport, NetworkState, UsageReport};

use crate::core::Core;
use crate::host::Level;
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

    async fn delete_all_data(&self) -> Result<()> {
        self.claim.ask_to_erase()?;
        if let Err(cause) = self.sign_out(None).await {
            self.host.log(
                Level::Warn,
                "privacy",
                &format!(
                    "Signing out before deleting all data failed: {}",
                    cause.message
                ),
            );
        }
        if let Err(cause) = self.ai_disconnect().await {
            self.host.log(
                Level::Warn,
                "privacy",
                &format!(
                    "Disconnecting ChatGPT before deleting all data failed: {}",
                    cause.message
                ),
            );
        }
        self.capabilities.forget_credentials().await?;
        self.database.close_async().await;
        self.gamedb.close().await;
        crate::core::erase_keeping_the_mark(&self.claim, &*self.host);
        Ok(())
    }

    async fn custom_themes(&self) -> Result<CustomThemeReport> {
        let (host, data_dir) = (Arc::clone(&self.host), self.data_dir());
        tokio::task::spawn_blocking(move || crate::themes::custom_themes(&*host, &data_dir))
            .await
            .map_err(|_| CoreError::new("Custom themes could not be read."))?
    }

    async fn network(&self) -> Result<NetworkState> {
        let Some(connectivity) = self.host.connectivity() else {
            return Ok(NetworkState { online: true });
        };
        connectivity.watch(Arc::clone(&self.host));
        Ok(connectivity.state())
    }
}
