use serde::Deserialize;
use serde_json::Value;

use super::accounts::{Lichess, Reply, path_segment};
use super::client::Lane;
use super::decode::Loose;
use super::online::requests::game_body;
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{GameLinks, OnlineBot, OnlineOptions, UsageKind};

const BOTS_LISTED: usize = 50;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenChallengeRaw {
    id: String,
    url: String,
    url_white: String,
    url_black: String,
}

#[derive(Default, Deserialize)]
struct PerfRaw {
    #[serde(default)]
    rating: Loose<u32>,
}

#[derive(Default, Deserialize)]
struct PerfsRaw {
    #[serde(default)]
    blitz: Loose<PerfRaw>,
    #[serde(default)]
    rapid: Loose<PerfRaw>,
    #[serde(default)]
    classical: Loose<PerfRaw>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BotRaw {
    username: String,
    #[serde(default)]
    title: Loose<String>,
    #[serde(default)]
    perfs: Loose<PerfsRaw>,
    #[serde(default)]
    disabled: Loose<bool>,
    #[serde(default)]
    tos_violation: Loose<bool>,
}

fn rating(perf: &Loose<PerfRaw>) -> Option<u32> {
    perf.0.as_ref().and_then(|perf| perf.rating.0)
}

impl Lichess {
    pub async fn create_game_link(
        &self,
        account: &str,
        options: &OnlineOptions,
    ) -> CoreResult<Reply<GameLinks>> {
        if options.target.is_some() || options.ai_level.is_some() {
            return Err(CoreError::new(
                kchess_contracts::said::A_GAME_LINK_HAS_NO_OPPONENT,
            ));
        }
        let mut form: Vec<(&'static str, String)> = match options.days {
            Some(days) => vec![("days", days.to_string())],
            None => vec![
                ("clock.limit", (options.minutes * 60).to_string()),
                ("clock.increment", options.increment.to_string()),
            ],
        };
        form.extend(
            game_body(options)
                .into_iter()
                .filter(|(key, _)| *key != "color"),
        );
        self.as_account(account, UsageKind::Play, |auth| async move {
            let raw: OpenChallengeRaw = self
                .client()
                .post("/api/challenge/open", &auth)
                .form(&form)
                .read_json()
                .await?;
            Ok(GameLinks {
                id: raw.id,
                url: raw.url,
                url_white: raw.url_white,
                url_black: raw.url_black,
            })
        })
        .await
    }

    pub async fn cancel_game_link(&self, account: &str, id: &str) -> CoreResult<Reply<bool>> {
        self.as_account(account, UsageKind::Play, |auth| async move {
            self.client()
                .post(
                    &format!("/api/challenge/{}/cancel", path_segment(id)),
                    &auth,
                )
                .form::<&str, &str>(&[])
                .read_json::<Value>()
                .await
                .map(|_| true)
                .or_else(|cause| match cause.kind {
                    Some(ErrorKind::NotFound) => Ok(false),
                    _ => Err(cause),
                })
        })
        .await
    }

    pub async fn show_challenge(&self, account: &str, id: &str) -> CoreResult<Reply<Value>> {
        self.as_account(account, UsageKind::Play, |auth| async move {
            self.client()
                .get(&format!("/api/challenge/{}/show", path_segment(id)), &auth)
                .read_json::<Value>()
                .await
        })
        .await
    }

    pub async fn online_bots(&self) -> CoreResult<Vec<OnlineBot>> {
        self.client()
            .get("/api/bot/online", &self.anonymous(UsageKind::Play))
            .query(&[("nb", BOTS_LISTED.to_string())])
            .lane(Lane::Feed)
            .records("bot", BOTS_LISTED, |raw: BotRaw| {
                if raw.disabled.0 == Some(true) || raw.tos_violation.0 == Some(true) {
                    return None;
                }
                let perfs = raw.perfs.0.unwrap_or_default();
                Some(OnlineBot {
                    username: raw.username,
                    title: raw.title.0.filter(|title| !title.is_empty()),
                    blitz: rating(&perfs.blitz),
                    rapid: rating(&perfs.rapid),
                    classical: rating(&perfs.classical),
                })
            })
            .await
    }
}
