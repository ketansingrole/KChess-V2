# 0682. The scripted voice helper takes its behaviour from its model folder and logs each request in one write

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The recognizer's tests run against `kchess-fake-voice`, a helper that speaks the `kchess-voice`
pipe protocol (`kchess_voice::protocol`) without Vosk, and many run in parallel. Settings passed
through the process environment or a shared file would leak between tests. Opening the request
log for each request put a file open inside every request's deadline, and on Windows antivirus
scanning can hold a file open up. A helper that is starting while another stops can write to the
same log at once.

## Decision
- The helper's only argument is the model folder; the folder's `mode` file picks its behaviour
  (`normal` or no file, `refuse`, `crash-on-audio`, `hang-on-audio`, `slow-audio`,
  `slow-grammar`).
- `slow-audio` answers after half a second, so a test can give up on a request the helper has
  already been sent. `slow-grammar` acknowledges a grammar after two seconds: past the tests'
  per-request deadline of one second and within their startup deadline, as a new helper on a
  loaded machine can be.
- The folder's `log` file is opened once, before `ready`, and each request's tag is appended to
  it with one write per line before the request is answered.

## Consequences
A new behaviour is a new `mode` value, never an environment variable. A change to the tests'
deadlines in `recognizer` keeps the slow modes on the same side of them. Those deadlines are 10
seconds to start and 1 second per request: a healthy answer is a pipe round trip, so a second is
ample even on a loaded runner, and short enough that the hung-helper case stays quick. Each log
line stays one write.

## Where
- `crates/kchess-core-voice/tests/support/fake_voice.rs`: `main`
- `crates/kchess-core-voice/tests/voice/voice_recognizer.rs`: `model`, `recognizer`, `requests`
