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

/// The history lists the newest phrases, more on Show more; Clear asks first, then empties it.
#[gpui_kit::test]
fn the_voice_history_lists_phrases_and_clears_once_asked(cx: &mut gpui_kit::TestAppContext) {
    let cleared = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (read, clear) = (cleared.clone(), cleared.clone());
        script
            .on::<calls::VoiceHistory>(move |_| {
                Ok(if read.load(Ordering::SeqCst) {
                    Vec::new()
                } else {
                    phrases(45)
                })
            })
            .on::<calls::ClearVoiceHistory>(move |_| {
                clear.store(true, Ordering::SeqCst);
                Ok(())
            });
    });
    settings.show(Section::Voice);
    assert!(settings.enabled("voice-history-export"));
    assert!(settings.shows("voice-history-more"), "40 of 45 shown");
    // Scrolled down to it.
    let page = settings.page.clone();
    settings.app.cx().update(|cx| {
        let scroll = page.read(cx).scroll.clone();
        let bottom = scroll.max_offset().y;
        scroll.set_offset(gpui_kit::point(gpui_kit::px(0.), -bottom));
    });
    settings.click("voice-history-more");
    assert!(!settings.shows("voice-history-more"));
    settings.app.cx().update(|cx| {
        page.read(cx)
            .scroll
            .set_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)))
    });
    settings.click("voice-history-clear");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::ClearVoiceHistory>(), 0);
    assert!(settings.enabled("voice-history-clear"));
    settings.click("voice-history-clear");
    settings.confirm("Clear");
    assert_eq!(settings.script.count::<calls::ClearVoiceHistory>(), 1);
    assert!(!settings.enabled("voice-history-clear"), "nothing left");
    assert!(!settings.enabled("voice-history-export"));
}

/// Refresh reads the history again.
#[gpui_kit::test]
fn refresh_reads_the_history_again(cx: &mut gpui_kit::TestAppContext) {
    let logged = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let read = logged.clone();
        script.on::<calls::VoiceHistory>(move |_| {
            Ok(phrases(if read.load(Ordering::SeqCst) { 2 } else { 0 }))
        });
    });
    settings.show(Section::Voice);
    assert!(!settings.enabled("voice-history-clear"));
    logged.store(true, Ordering::SeqCst);
    settings.click("voice-history-refresh");
    assert!(settings.enabled("voice-history-clear"));
}

/// Voice input's switches change their settings.
#[gpui_kit::test]
fn voice_switches_change_their_settings(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |_| {});
    settings.show(Section::Voice);
    let before = settings.settings();
    settings.click("voice-history");
    assert_eq!(
        settings.settings().core.voice_history,
        !before.core.voice_history
    );
    settings.click("voice-push-to-talk");
    assert_ne!(settings.settings().frontend, before.frontend);
}
