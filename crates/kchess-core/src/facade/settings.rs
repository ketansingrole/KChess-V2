//! The settings and the stored data.

use kchess_contracts::core_api::SettingsApi;
use kchess_contracts::setting_key::SettingKey;
use kchess_contracts::types::{AppData, CoreSettings, Settings};

use crate::core::Core;
use kchess_contracts::error::Result;

impl SettingsApi for Core {
    async fn load_data(&self) -> Result<AppData> {
        self.app_data().await
    }

    async fn stored_settings(&self) -> Result<CoreSettings> {
        Ok(self.get_settings().await?.core)
    }

    async fn desktop_settings(&self) -> Result<Settings> {
        self.get_settings().await
    }

    async fn save_settings(&self, settings: CoreSettings) -> Result<CoreSettings> {
        let _writing = self.settings_writes.lock().await;
        let mut merged = self.get_settings().await?;
        merged.core = settings;
        Ok(self.persist_settings(merged).await?.core)
    }

    // With `base`, the settings the window's edits started from, only what the window changed
    // is written: another window's changes to other settings stay.
    async fn save_desktop_settings(
        &self,
        settings: Settings,
        base: Option<Settings>,
    ) -> Result<Settings> {
        let _writing = self.settings_writes.lock().await;
        let settings = match base {
            Some(base) => {
                let mut merged = self.get_settings().await?;
                for key in SettingKey::ALL {
                    if !key.same(&settings, &base) {
                        key.copy(&settings, &mut merged);
                    }
                }
                merged
            }
            None => settings,
        };
        self.persist_settings(settings).await
    }
}
