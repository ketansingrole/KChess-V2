# 0072. Vosk runs in its own helper process, loading libvosk at run time

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Offline speech recognition uses Vosk, a native recognizer. A crash in it, or a bad model file,
must not take the core down.

## Decision
The core starts the `kchess-voice` helper (`kchess-voice <model folder> [--library <libvosk>]`) and
talks to it over its pipes. The helper loads libvosk from beside its executable (`LIBRARY`) unless
`--library` names it, and binds only the part of the Vosk C API (`vosk_api.h`) it uses. It keeps
one recognizer per process: a new grammar drops the old recognizer before creating the next.

## Consequences
The build never links libvosk; it ships beside the helper. Models and recognizers borrow the
loaded library, so neither outlives it.

## Where
- `crates/kchess-voice/src/main.rs`: module docs
- `crates/kchess-voice/src/main.rs`: `serve`
- `crates/kchess-voice/src/vosk.rs`: module docs
- `crates/kchess-core-voice/src/voice/recognizer.rs`: `VoiceRecognizer`, `Helper`
