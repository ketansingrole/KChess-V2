# 0583. A core error tells a person its message, the log its detail, and keeps its cause in-process only

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A `CoreError` is made in the core and crosses to frontends, some in another process (the CLI and
the app through `kchess-client`'s protocol). A person must read what failed in plain words, never
a status, an endpoint or a response body; the log must keep why it failed (SQLite's or the file
system's own words) so the app's and the CLI's logs are useful; and a caller in the core may still
need the error behind it (an I/O error's kind, SQLite's code). A boxed error cannot be serialized
or compared, and many errors repeat the words of the error beneath them.

## Decision
- `message` (from `said`) is what a person is told. `detail` is what only the log is told: it is
  never shown to a person, but it crosses to a frontend with the rest of the error
  (`Answer::Failed`) so frontend logs keep it, and the core logs it when a call fails with one
  (`failed` in the core's facade).
- `cause` is the error behind it, kept only in the process that made it and reached through
  `std::error::Error::source`. It is never written to the wire and not compared: equality reads
  `message`, `aborted`, `kind` and `detail`, so an error that crossed from another process equals
  the one that was sent.
- `Display` writes `message` alone for `{}` (what a person sees) and `"{message} ({detail})"` for
  `{:#}` (what a log line says). `with_detail` writes its argument with `{:#}`, so a cause with its
  own cause keeps it.
- `with_cause` / `caused_by` are preferred whenever the cause is an error: they write the cause and
  every error beneath it into `detail` (`chain`, which skips words the text already holds, since a
  `CoreError` beneath already writes its detail and many errors repeat the one beneath them) and
  keep the error reachable. `wrap` / `with_detail` are for a cause that is only text. Both are
  used at `map_err` sites so the person reads what failed and the log reads why.
- A clean-up step that fails after the error (a `ROLLBACK`, through `with_rollback_failure` and
  `with_failed_step`) is appended to `detail`, so the log shows what was left behind (a connection
  possibly still inside its transaction) while the person is told what failed, as before.

## Consequences
A change must keep `cause` off the wire and out of `PartialEq`, keep `detail` out of anything shown
to a person, and keep `{:#}` as the log's form. Code that needs the underlying error must ask for it
in the process that made it; across processes only the written `detail` survives.

## Where
- `crates/kchess-contracts/src/error.rs`: `CoreError`, its `PartialEq` and `Display`, `with_detail`, `with_cause`, `wrap`, `caused_by`, `with_rollback_failure`, `with_failed_step`, `chain`
- `crates/kchess-client/src/protocol.rs`: `Answer`
- `crates/kchess-core/src/facade.rs`: `failed`
