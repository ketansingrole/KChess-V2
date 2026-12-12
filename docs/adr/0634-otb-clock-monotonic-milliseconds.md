# 0634. The chess clock counts milliseconds on a monotonic time its caller passes in, its top face the player across the table

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The stand-alone chess clock for a real board lives in `kchess-domain`, which reads no clock of its
own. Its two faces sit on either side of the board: the bottom one faces the person holding the
device, the top one the player across the table, whose face the Over the board page draws turned
toward them (see [0302](0302-local-turned-faces-release-textures.md)). Each face has its own
minutes; the increment is shared. A wall clock can jump (a time change, a sync) and would make a
running face gain or lose time.

## Decision
`OtbClock` takes every time as `at`, milliseconds as `f64` on the host's monotonic clock:
`LocalPage::now` gives the milliseconds since the page was made (`Instant::elapsed`). `Config`
holds minutes (`minutes` for the top face, `bottom_minutes` for the bottom one) and the increment
in seconds; `left` and `started` are milliseconds on that same monotonic time.

## Consequences
Every call on one clock must pass times from the same monotonic origin. A running clock's
`started` means nothing in another run of the app, so a clock is paused before it is kept
(`LocalPage::end_clock`, [0301](0301-local-resumes-from-its-sessions.md)). Renaming `minutes` to
say it is the top face's would change the saved and wire field.

## Where
- `crates/kchess-domain/src/games/otb_clock.rs`: `OtbClock`, `Config`, `Side`
- `crates/kchess-page-local/src/lib.rs`: `LocalPage::now`, `LocalPage::end_clock`
