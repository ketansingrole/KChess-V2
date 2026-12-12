# 0600. The core keeps one voice helper, started on demand, and drops it when a request goes wrong

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The core reaches Vosk through the `kchess-voice` helper process. Each request is answered with
exactly one JSON line, so the core must never read an answer meant for an earlier request. Loading
the model reads about 40 MB, and a slow disk can take a long time; taking a grammar compiles it into
the recognizer's graph and is part of starting. A 100 ms chunk of audio, by contrast, is recognized
in milliseconds. The helper accepts sample rates from 8 kHz to 192 kHz.

## Decision
`VoiceRecognizer` holds at most one helper. `start` launches it when none is running (the first
`voiceStart`) and sends the grammar; the helper is kept while voice input is in use and dropped on
`voiceStop` (`stop`), on a failure, or on close, which ends the process (`kill_on_drop`) and
releases the model's memory. A new grammar discards any utterance in progress.

Calls are serialized under one lock, so audio reaches the recognizer in the order it was sent.
`exchange` takes the helper out of its slot until its answer is read: a call cancelled after
sending would otherwise leave its answer in the pipe and put every later request one answer behind.
Dropped instead, the helper ends, and the next `start` launches a new one. A broken pipe, a timeout
or an unreadable answer likewise ends the helper; an `{"error":...}` answer keeps it.

Starting the helper and sending a grammar share a 60 s bound (`STARTUP_DEADLINE`): a new helper's
first request and a large grammar take longer than a chunk of audio, and a helper that is merely
slow to set up has not hung. Each audio chunk and the final request get 10 s
(`REQUEST_DEADLINE`); anything that slow has hung. The sample rate is sent as `f32`, which is exact
for every rate the helper accepts.

## Consequences
Any new request must go through `exchange`, or a cancelled call can leave the pipe out of step. A
grammar must not be bounded by the per-chunk deadline. A recovering helper costs a fresh model
load.

## Where
- `crates/kchess-core-voice/src/voice/recognizer.rs`: module docs
- `crates/kchess-core-voice/src/voice/recognizer.rs`: `STARTUP_DEADLINE`
- `crates/kchess-core-voice/src/voice/recognizer.rs`: `REQUEST_DEADLINE`
- `crates/kchess-core-voice/src/voice/recognizer.rs`: `Helper`
- `crates/kchess-core-voice/src/voice/recognizer.rs`: `VoiceRecognizer::exchange`
- `crates/kchess-core-voice/src/voice/recognizer.rs`: `VoiceRecognizer::start`
- `crates/kchess-core-voice/src/voice/recognizer.rs`: `VoiceRecognizer::stop`
