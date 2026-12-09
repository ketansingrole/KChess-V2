//! The recognizer's side of the `kchess-voice` protocol, against a scripted helper
//! (`tests/support/fake_voice.rs`): startup, ordering, results, and recovery from a helper that
//! refuses, crashes or hangs.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use kchess_core_base::test_host::TestHost;
use kchess_core_voice::voice::recognizer::{Heard, Utterance, VoiceRecognizer, VoiceWord};

fn helper() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_kchess-fake-voice"))
}

fn model(mode: &str) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("model folder");
    fs::write(folder.path().join("mode"), mode).expect("mode");
    folder
}

fn recognizer(folder: &Path) -> (VoiceRecognizer, Arc<TestHost>) {
    let logs = TestHost::new();
    let recognizer = VoiceRecognizer::new(logs.clone(), Some(helper()), folder.to_path_buf())
        // A healthy answer is a pipe round trip; a second is ample even on a loaded runner, and
        // still short enough that the hung-helper case stays quick.
        .with_deadlines(Duration::from_secs(10), Duration::from_secs(1));
    (recognizer, logs)
}

fn requests(folder: &Path) -> String {
    fs::read_to_string(folder.join("log"))
        .unwrap_or_default()
        .split_whitespace()
        .collect()
}

fn pcm(samples: &[i16]) -> String {
    STANDARD.encode(
        samples
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect::<Vec<u8>>(),
    )
}

fn grammar() -> Vec<String> {
    vec!["e four".into(), "[unk]".into()]
}

#[tokio::test]
async fn recognizes_in_order_and_reuses_one_helper() {
    let folder = model("normal");
    let (voice, _) = recognizer(folder.path());
    voice.start(&grammar(), 16_000.0).await.expect("start");
    let silence = voice.accept(&pcm(&[0; 160])).await.expect("silence");
    crate::wire::assert_wire("voiceAccept.partial", &silence);
    assert_eq!(
        silence,
        Heard {
            partial: Some("e".into()),
            result: None
        }
    );
    let speech = voice.accept(&pcm(&[0, 1200, -800])).await.expect("speech");
    crate::wire::assert_wire("voiceAccept.result", &speech);
    assert_eq!(
        speech,
        Heard {
            partial: None,
            result: Some(Utterance {
                text: "e four".into(),
                words: vec![
                    VoiceWord {
                        word: "e".into(),
                        conf: 0.9
                    },
                    VoiceWord {
                        word: "four".into(),
                        conf: 0.8
                    },
                ],
            }),
        }
    );
    let finished = voice.finish().await.expect("finish");
    crate::wire::assert_wire("voiceFinish.empty", &finished);
    assert_eq!(
        finished.result.map(|result| result.text),
        Some(String::new())
    );
    // A new grammar goes to the same helper.
    voice.start(&grammar(), 16_000.0).await.expect("restart");
    assert_eq!(requests(folder.path()), "GAAFG");
}

