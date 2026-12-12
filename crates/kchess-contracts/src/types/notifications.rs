use super::*;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NotificationLink {
    #[default]
    None,
    Challenge {
        id: String,
    },
    Correspondence {
        account: String,
        game: String,
    },
    LiveGame,
    ComputerGame,
    BroadcastRound {
        round: String,
        #[serde(default)]
        game: String,
    },
    Watch {
        game: String,
    },
    Update {
        version: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "NotificationInput")]
pub struct NotificationInputFields {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub link: NotificationLink,
    #[serde(default)]
    pub read: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct NotificationInput(pub(crate) NotificationInputFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationEntry {
    pub id: String,
    #[serde(with = "js_number")]
    #[schemars(with = "f64")]
    pub at: f64,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub link: NotificationLink,
    #[serde(default)]
    pub read: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

impl NotificationEntry {
    pub fn says(&self, input: &NotificationInputFields) -> bool {
        self.title == input.title && self.body == input.body && self.link == input.link
    }
}
