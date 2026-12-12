# 0074. The voice helper answers framed requests on stdin with one JSON line each on stdout

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The helper, the core that runs it (`crates/kchess-core-voice`) and the core's scripted stand-in
for its tests all speak the same protocol, so it lives in the `kchess-voice` library.

## Decision
Requests arrive on stdin as frames: one tag byte, a little-endian `u32` payload length, then the
payload. Every request is answered with exactly one line of compact JSON on stdout.

| tag | payload | answer |
|-----|---------|--------|
| `G` | `{"sampleRate":16000,"grammar":["e four",...]}` | `{"ok":true}` |
| `A` | 16-bit little-endian mono PCM | `{"partial":...}` or `{"result":...}` |
| `F` | empty | `{"result":...}` |

At start the helper answers `{"ready":true}` once the model has loaded, or `{"error":...}` and
exits. A request that fails, including a complete frame that is too large (over `MAX_PAYLOAD`, 1 MiB:
far above a 100 ms chunk, far below anything harmful) or malformed, is answered with
`{"error":...}` and the helper keeps running: an oversized payload is skipped unread so the next
frame is still found (`Request::Invalid`). Only a truncated frame, which leaves the stream
unaligned, is reported and ends the helper. stdout belongs to the protocol, so Kaldi's logging is
silenced when libvosk is bound. A closed stdout means the core is gone, and the helper exits with
nobody left to tell. Serializing an answer cannot fail; `Answer::line` still writes `{}` rather than
panic.

The core API refuses what the helper would refuse, before it reaches the pipe: `VoiceAudio` is
base64 of at most one `MAX_PAYLOAD` frame (1 MiB, `HELPER_FRAME_BYTES`), and `VoiceGrammar` holds
1 to `MAX_PHRASES` (4,096) phrases of at most `MAX_PHRASE_CHARS` (200) characters each. A change to
the helper's limits changes these checks with it.

## Consequences
Nothing else may write to the helper's stdout. Every request must produce exactly one line, or the
core falls out of step.

## Where
- `crates/kchess-voice/src/lib.rs`: crate docs
- `crates/kchess-voice/src/protocol.rs`: module docs
- `crates/kchess-voice/src/protocol.rs`: `MAX_PAYLOAD`
- `crates/kchess-voice/src/protocol.rs`: `Request::Invalid`
- `crates/kchess-voice/src/protocol.rs`: `read_request`
- `crates/kchess-voice/src/protocol.rs`: `Answer::line`
- `crates/kchess-voice/src/main.rs`: `serve`
- `crates/kchess-voice/src/main.rs`: `main`
- `crates/kchess-voice/src/vosk.rs`: `Vosk::load`
<<<<<<< HEAD
- `crates/kchess-contracts/src/check/online.rs`: `VoiceAudio`, `VoiceGrammar`
=======
- `crates/kchess-core-voice/src/voice/recognizer.rs`: `VoiceRecognizer::accept`
>>>>>>> origin/main
