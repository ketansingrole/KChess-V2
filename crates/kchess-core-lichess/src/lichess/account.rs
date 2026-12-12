use serde::Deserialize;
use serde::de::IgnoredAny;

use super::accounts::{Lichess, Reply};
use super::decode::Loose;
use kchess_contracts::error::Result as CoreResult;
use kchess_contracts::types::{LichessPreferences, UsageKind};

#[derive(Deserialize, Default)]
struct PreferencesAnswer {
    #[serde(default)]
    prefs: Loose<PrefsRaw>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct PrefsRaw {
    #[serde(default)]
    premove: Loose<Flag>,
    #[serde(default)]
    auto_queen: Loose<u8>,
    #[serde(default)]
    animation: Loose<u8>,
    #[serde(default)]
    coords: Loose<u8>,
    #[serde(default)]
    destination: Loose<Flag>,
    #[serde(default)]
    highlight: Loose<Flag>,
    #[serde(default)]
    zen: Loose<u8>,
    #[serde(default)]
    blindfold: Loose<u8>,
    #[serde(default)]
    piece_set: Loose<String>,
    #[serde(default)]
    theme: Loose<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Flag {
    Bool(bool),
    Number(u8),
}

impl Flag {
    fn on(self) -> bool {
        match self {
            Flag::Bool(on) => on,
            Flag::Number(number) => number != 0,
        }
    }
}

#[derive(Deserialize, Default)]
struct KidAnswer {
    #[serde(default)]
    kid: Loose<bool>,
}

impl Lichess {
    pub async fn account_preferences(
        &self,
        account: &str,
    ) -> CoreResult<Reply<LichessPreferences>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            let answer: PreferencesAnswer = self
                .client()
                .get("/api/account/preferences", &auth)
                .read_json()
                .await?;
            let prefs = answer.prefs.0.unwrap_or_default();
            let named = |name: Loose<String>| name.0.filter(|name| !name.is_empty());
            Ok(LichessPreferences {
                premove: prefs.premove.0.map(Flag::on),
                auto_queen: prefs.auto_queen.0,
                animation: prefs.animation.0,
                coords: prefs.coords.0,
                destination: prefs.destination.0.map(Flag::on),
                highlight: prefs.highlight.0.map(Flag::on),
                zen: prefs.zen.0,
                blindfold: prefs.blindfold.0,
                piece_set: named(prefs.piece_set),
                board_theme: named(prefs.theme),
            })
        })
        .await
    }

    pub async fn account_kid(&self, account: &str) -> CoreResult<Reply<bool>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            let answer: KidAnswer = self
                .client()
                .get("/api/account/kid", &auth)
                .read_json()
                .await?;
            Ok(answer.kid.0.unwrap_or(false))
        })
        .await
    }

    pub async fn set_account_kid(&self, account: &str, on: bool) -> CoreResult<Reply<bool>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            self.client()
                .post("/api/account/kid", &auth)
                .query(&[("v", if on { "true" } else { "false" })])
                .form::<&str, &str>(&[])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| true)
        })
        .await
    }
}
