# 0477. Each core method keeps one recorded call that must read back from its JSON unchanged

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A frontend and the core meet only through the JSON of a call: its arguments as the checks read
them (`check_arguments`) and its answer as the frontend reads it (`reread_answer`, the method's
answer type). A type whose JSON reads back as something else (a field written under one name and
read under another, one left out when empty that the reader requires, a number written whole and
read as text) breaks that method for every frontend, though each side's own tests pass.

Recorded calls carry this machine's folders (a profile's, a temporary file's), and a host's reply
crosses as a call too, though it is no method of the core. A new recording differs from the last
in its ids and times alone; rewriting every sample with it hid the samples whose shape changed.

`installEngine` through the core downloads only the official Stockfish release
(`download_allowed` in `crates/kchess-core-engine/src/engine/managed.rs`), which no test reaches.

## Decision
`crates/kchess-contracts/tests/calls_corpus.json` holds one sample per core method. The test
checks each: its arguments pass their checks, and what the checks keep passes them again
unchanged, also after crossing as text; its answer reads as its type and is written again exactly
as the core wrote it, also after crossing as text.

`cargo xtask calls-corpus` records the suites' calls (`KCHESS_RECORD_CALLS`, written by
`crates/kchess-core-base/src/record.rs`) and writes the corpus again:

- a sample already in the corpus that still reads back stays exactly as it was;
- otherwise a method takes its smallest recorded call that reads back, or, when none does, its
  smallest call, so the test names the method rather than leaving it unsampled;
- calls that are not core methods (a host's reply) are left out;
- an absolute path is written as `{profile}/<its file>`, and the test puts this computer's
  temporary folder in its place, so a check that wants an absolute path reads one on every system
  and the corpus names no one's folders; a call that still names a folder of this machine inside
  a longer text is left out.

The command runs the workspace's tests with `--no-fail-fast` and the app's, and a suite that fails
does not stop it: a test that fails still recorded the calls it made, so the corpus is written from
what ran.

Recording is a test aid and never fails a call: with `KCHESS_RECORD_CALLS` unset, or its folder or
file not made, it is off (`record::on` is false); a line that cannot be written is dropped. Each
process appends to a file of its own in the folder, named by its process id, so the suites'
parallel test processes never interleave lines. Each successful call is one JSON line,
`{"method", "args", "answer"}`, which `cargo xtask calls-corpus` reads to keep a sample of each
method.

`installEngine`'s sample is written by hand, and survives a rewrite because it reads back. A
method with no sample is listed in `UNSAMPLED`; the test refuses a method that is neither sampled
nor listed, and a listed one that has a sample.

## Consequences
Run `cargo xtask calls-corpus` when a method is added or its arguments or answer change shape. A
sample that reads back is never refreshed, so the corpus diff shows only shapes that changed. The
corpus covers values; the wire schema covers what samples leave out (empty fields, unused
variants, events). A hand-written sample must keep reading back, or the next rewrite replaces it
with a recorded one, which for `installEngine` there is none of.

## Where
- `crates/kchess-contracts/tests/calls_corpus.rs`: `fault`, `smallest_reading_back_per_method`,
  `still_good`, `scrubbed`, `placed`, `names_a_path`, `PROFILE_PLACEHOLDER`, `UNSAMPLED`
- `crates/kchess-contracts/tests/calls_corpus.json`
- `tooling/xtask/src/calls_corpus.rs`: `write`
- `crates/kchess-core-base/src/record.rs`: `RECORD_CALLS`, `file`, `on`, `answered`
