use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    #[serde(skip)]
    pub data_dir: PathBuf,
    pub legacy_database_path: Option<PathBuf>,
    pub bundled_engine_path: Option<PathBuf>,
    pub variant_engine_path: Option<PathBuf>,
    pub managed_engine_dir: Option<PathBuf>,
    pub voice_helper_path: Option<PathBuf>,
    pub system_credentials: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub test: Option<TestSwitches>,
}

impl Config {
    pub fn new(data_dir: PathBuf) -> Config {
        Config {
            data_dir,
            ..Config::default()
        }
    }

    pub fn test_switches(&self) -> Option<&TestSwitches> {
        self.test.as_ref().filter(|_| crate::dev_overrides())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TestSwitches {
    pub lichess_origin: Option<String>,
    pub chesscom_origin: Option<String>,
    pub openai_origin: Option<String>,
    pub voice_model: Option<TestVoiceModel>,
    pub voice_audio: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestVoiceModel {
    pub archive: PathBuf,
    pub name: String,
    pub sha256: String,
}

impl TestSwitches {
    pub fn from_vars(honoured: bool, var: impl Fn(&str) -> Option<String>) -> Option<TestSwitches> {
        let var = |name: &str| var(name).filter(|value| !value.is_empty());
        if !honoured || var("KCHESS_STORE_DEBUG").as_deref() != Some("1") {
            return None;
        }
        let origin = |name: &str| var(name).map(|origin| origin.trim_end_matches('/').to_string());
        let voice_model = match (
            var("KCHESS_TEST_VOICE_ARCHIVE"),
            var("KCHESS_TEST_VOICE_NAME"),
            var("KCHESS_TEST_VOICE_SHA256"),
        ) {
            (Some(archive), Some(name), Some(sha256)) => Some(TestVoiceModel {
                archive: PathBuf::from(archive),
                name,
                sha256,
            }),
            _ => None,
        };
        Some(TestSwitches {
            lichess_origin: origin("KCHESS_TEST_LICHESS_BASE"),
            chesscom_origin: origin("KCHESS_TEST_CHESSCOM_BASE"),
            openai_origin: origin("KCHESS_TEST_OPENAI_BASE"),
            voice_model,
            voice_audio: var("KCHESS_TEST_VOICE_AUDIO").map(PathBuf::from),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        }
    }

    #[test]
    fn the_test_switches_need_the_store_debug_switch() {
        let set = vars(&[
            ("KCHESS_STORE_DEBUG", "1"),
            ("KCHESS_TEST_LICHESS_BASE", "http://127.0.0.1:9/"),
            ("KCHESS_TEST_VOICE_ARCHIVE", "/model.zip"),
            ("KCHESS_TEST_VOICE_NAME", "model"),
        ]);
        let switches = TestSwitches::from_vars(true, &set).expect("on");
        assert_eq!(
            switches.lichess_origin.as_deref(),
            Some("http://127.0.0.1:9")
        );
        assert_eq!(switches.chesscom_origin, None);
        assert_eq!(switches.voice_model, None, "a model needs all three");
        let all_three = vars(&[
            ("KCHESS_STORE_DEBUG", "1"),
            ("KCHESS_TEST_VOICE_ARCHIVE", "/model.zip"),
            ("KCHESS_TEST_VOICE_NAME", "model"),
            ("KCHESS_TEST_VOICE_SHA256", "abc"),
        ]);
        assert_eq!(
            TestSwitches::from_vars(true, all_three)
                .expect("on")
                .voice_model,
            Some(TestVoiceModel {
                archive: PathBuf::from("/model.zip"),
                name: "model".into(),
                sha256: "abc".into(),
            })
        );
        assert_eq!(TestSwitches::from_vars(false, &set), None);
        let off = vars(&[("KCHESS_TEST_LICHESS_BASE", "http://127.0.0.1:9")]);
        assert_eq!(TestSwitches::from_vars(true, off), None);
    }

    #[test]
    fn the_config_crosses_as_json_without_its_profile() {
        let config = Config {
            bundled_engine_path: Some(PathBuf::from("stockfish")),
            system_credentials: true,
            ..Config::new(PathBuf::from("profile"))
        };
        let text = serde_json::to_value(&config).expect("json");
        assert_eq!(
            text,
            serde_json::json!({
                "legacyDatabasePath": null,
                "bundledEnginePath": "stockfish",
                "variantEnginePath": null,
                "managedEngineDir": null,
                "voiceHelperPath": null,
                "systemCredentials": true,
            })
        );
        let back: Config = serde_json::from_value(text).expect("config");
        assert_eq!(
            back,
            Config {
                data_dir: PathBuf::new(),
                ..config
            }
        );
        let older: Config =
            serde_json::from_value(serde_json::json!({ "bundledEnginePath": "sf" })).expect("old");
        assert!(!older.system_credentials && older.test.is_none());
    }
}
