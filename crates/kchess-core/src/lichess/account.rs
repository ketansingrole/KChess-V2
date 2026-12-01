//! An account's own settings on Lichess: the preferences KChess has settings for, its email
//! address, and kid mode.

use serde::Deserialize;
use serde::de::IgnoredAny;

use super::accounts::{Lichess, Reply};
use super::decode::Loose;
use kchess_contracts::error::Result as CoreResult;
use kchess_contracts::types::{LichessPreferences, UsageKind};

/// `GET /api/account/preferences`: `{ prefs: {…}, language }`.
#[derive(Deserialize, Default)]
struct PreferencesAnswer {
    #[serde(default)]
    prefs: Loose<PrefsRaw>,
}

/// The preferences read; Lichess sends some as numbers, others as booleans, and changed a few
/// from one to the other over the years, so each is read loosely.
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

/// A yes or no that Lichess sends as `true` or as `1`.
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
struct EmailAnswer {
    #[serde(default)]
    email: Loose<String>,
}

#[derive(Deserialize, Default)]
struct KidAnswer {
    #[serde(default)]
    kid: Loose<bool>,
}

impl Lichess {
    /// `account`'s preferences that KChess has settings for. Needs `preference:read`.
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

    /// `account`'s email address. Needs `email:read`.
    pub async fn account_email(&self, account: &str) -> CoreResult<Reply<String>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            let answer: EmailAnswer = self
                .client()
                .get("/api/account/email", &auth)
                .read_json()
                .await?;
            Ok(answer.email.0.unwrap_or_default())
        })
        .await
    }

    /// Whether `account` is in kid mode. Needs `preference:read`.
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

    /// Turn `account`'s kid mode on or off. Needs `preference:write`.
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
