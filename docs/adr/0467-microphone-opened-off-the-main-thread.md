# 0467. The microphone opens on its own thread, waited for off the main thread, and closes if it answers after the wait

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Opening the default microphone can block for a long time: a slow headset, or a system permission
prompt the player has not answered yet. Opening it on the main thread once froze every window
while it answered. Some platforms' cpal input streams cannot move between threads, so the stream
must stay on the thread that built it. A microphone that answers after the caller gave up must
not stay on for the rest of the session.

## Decision
- `start` returns an `Opening` at once. `listen` builds and plays the stream on a thread of its
  own and keeps it there until the `Capture` is dropped (its `Stopped` receiver ends).
- `Opening::wait` blocks for up to `OPEN_TIMEOUT` (10 s) in `await_open`, and is called off the
  main thread. On a timeout it answers `CaptureError::Busy`.
- When the waiting side has gone (timed out, or the `Opening` was dropped unopened), the late
  `ready` send in `listen` fails, and the thread returns, dropping the stream: the microphone
  closes as soon as it answers.
- Under the test switches, a WAV file (`KCHESS_TEST_VOICE_AUDIO`, set as `TestAudio`) is played
  by `play_file` in the microphone's place, in real time, in chunks of `CHUNK_TIME`, so the app
  can be driven without a microphone. After the recording it sends two seconds of silence, so the
  recognizer hears the utterance end, then silence until the capture is dropped.
- Settings' microphone test waits for `Opening::wait` on a background task
  (`SettingsPage::toggle_mic_test`), and counts an opening microphone as running, so Stop drops
  the opening before it answers.

## Consequences
Nothing may call `Opening::wait` on the main thread. A change to `listen` must keep the stream on
its thread and must return without waiting when `ready` cannot be sent. The test recording must
stay real-time and end in silence, or the recognizer never closes the utterance.

## Where
- `crates/kchess-ui-audio/src/voice/capture.rs`: `start`, `Opening`, `Opening::wait`, `listen`, `await_open`, `OPEN_TIMEOUT`, `Capture`, `play_file`, `TestAudio`
- `crates/kchess-page-settings/src/voice.rs`: `SettingsPage::toggle_mic_test`, `SettingsPage::voice`
