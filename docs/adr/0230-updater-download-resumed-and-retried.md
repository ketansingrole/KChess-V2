# 0230. An update's small requests are tried three times, and its package is resumed byte for byte

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
KChess checks for updates on startup and every six hours. A dropped connection or a busy server
usually answers the next try, so failing the check at once meant waiting six hours for the next.
A package is large: a connection that drops part way, or KChess quitting or the computer sleeping,
should not mean fetching the whole package again. A server that stops sending must not hold a
download forever. The installer's size and the progress shown are those of the file as published,
so a compressed transfer would make both wrong. When a request's error was only turned into the
message shown to the player, a download that failed one run in forty left nothing in the log to
go on. Reporting progress for every chunk the server sent redrew the window thousands of times for
one update.

## Decision
- The small requests (the release check, the recent releases, the checksums and their signature)
  go through `retried`: at most `TRIES` (3) tries. `answered` retries no answer at all, a server
  error and `429 Too Many Requests`; any other failing status fails at once.
- The package is fetched into a `.part` file by `receive_all`, which resumes a dropped connection
  up to `RESUMES` times from the bytes already there with a `Range` request. Retries and resumes
  wait `backoff`: `RESUME_AFTER` (2 s), doubled each time.
- `receive` starts the part over when the server answers `416 Range Not Satisfiable` (what is
  there is not a beginning of this package) or sends the whole file instead of the rest. When a
  part carried over from an earlier start ends with the wrong digest, `download_signed` fetches the
  whole package again once.
- The client (`http`) has a read timeout (`IDLE`) rather than a total one, and never asks for
  gzip.
- `failed` logs the request's whole error chain (`causes`) and shows the player only its message.
- `Part` hashes as it writes, through a 1 MiB buffer on the download's own thread (`on_runtime`),
  not a thread hop for each chunk, and reports progress every `PROGRESS_STEP` (1 MiB) and at the end.
- The recent releases read for notes are `RECENT` (10), about a month of releases: enough to
  cover the updates a player skipped, whose notes the latest release leaves out.

## Consequences
A new small request goes through `retried` and `answered`; a new download through `Part` and
`receive_all`. Turning gzip on, or a total timeout on the package, breaks resumed and large
downloads. Lowering `PROGRESS_STEP` to every chunk brings the redraws back.

## Where
- `crates/kchess-updater/src/download.rs`: `failed`, `http`, `TRIES`, `retried`, `answered`,
  `recent`, `RECENT`, `RESUMES`, `backoff`, `PROGRESS_STEP`, `Part`, `receive`, `receive_all`,
  `download_signed`
- `crates/kchess-updater/src/lib.rs`: `IDLE`
- `crates/kchess-updater/src/tests.rs`: `a_request_that_may_pass_is_tried_again_after_the_backoff`,
  `a_partial_answer_says_where_it_starts`
