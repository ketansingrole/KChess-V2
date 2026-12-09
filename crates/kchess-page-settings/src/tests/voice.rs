//! Settings → Voice input: its switches, and the voice history: what it lists, Show more, and
//! Clear, which asks first.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use kchess_contracts::calls;
use kchess_contracts::types::{
    VoiceAttempt, VoiceAttemptInput, VoiceOutcome, VoiceSource, VoiceWord,
};

use super::{Section, open_with};

/// `count` phrases, the newest first.
pub(super) fn phrases(count: i64) -> Vec<VoiceAttempt> {
    (0..count)
        .map(|id| VoiceAttempt {
            id,
            at: 1_700_000_000_000 - id * 60_000,
            input: VoiceAttemptInput {
                source: VoiceSource::Coordinates,
                heard: "b four".into(),
                confidence: 0.5,
                words: vec![
                    VoiceWord {
                        word: "b".into(),
                        conf: 0.4,
                    },
                    VoiceWord {
                        word: "four".into(),
                        conf: 0.9,
                    },
                ],
                outcome: if id % 2 == 0 {
                    VoiceOutcome::Wrong
                } else {
                    VoiceOutcome::Correct
                },
                parsed: Some("b4".into()),
                expected: Some("e4".into()),
                fen: None,
                retry_of: (id % 3 == 0).then_some(id + 1),
            },
        })
        .collect()
}

