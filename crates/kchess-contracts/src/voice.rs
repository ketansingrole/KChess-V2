//! Offline speech recognition as the core answers it (`voiceAccept`, `voiceFinish`), and its
//! model as the core reports it (`voiceModelStatus`, `voiceModelInstall` and
//! `voicemodel:progress`).

use serde::{Deserialize, Serialize};

/// What the preparation is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "VoiceModelPhase")]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Checking,
    Downloading,
    Preparing,
}

/// How far the preparation is (`VoiceModelProgress`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: Phase,
    pub received: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

/// What the profile holds (`VoiceModelStatus`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "VoiceModelStatus")]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub installed: bool,
    pub bytes: u64,
    pub busy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
}

/// What one request heard: the words of the utterance so far, or the finished utterance.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Heard {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partial: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Utterance>,
}

/// A finished utterance: the recognizer's text and each word with its confidence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Utterance {
    pub text: String,
    pub words: Vec<crate::types::VoiceWord>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

}
