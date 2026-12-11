# 0109. A core method's meaning beyond its signature is recorded by area, under shared conventions

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
`core_api!` declares every core method once: its wire name, arguments and answer. The macro
makes the typed calls, the method table (`METHODS`), the argument checks, the `CoreApi` trait
(one part per area) and the dispatch from that one declaration. The declaration carried a `///`
line per method saying what its answer means; nothing reads those lines (`Method.doc` is unused
and not part of the protocol fingerprint), and a signature cannot say which event reports
progress, what an absent argument means, or when a call is refused. Those facts are recorded in
the area records that follow this one; the conventions every area shares are recorded here.

## Decision
- Each argument's type is its check (`check::Validate`): the method receives it decoded,
  checked and normalized. An argument after `;` is optional and arrives as `None` when absent or
  `null`; a typed call leaves a trailing absent one out rather than sending `null`.
- A Lichess write that answers `Reply<bool>` answers `true` once Lichess has done it; `false`
  means Lichess no longer has the thing acted on, where a method says so.
- Long work (an install, a download, an import, an analysis, a review, a watch) answers at once
  and reports on an event: `tablebase:progress`, `voicemodel:progress`, `gamedb:progress`,
  `engine:analysis`, `review:update`, `watch:frame`, `watch:broadcast`, `watch:games`. A method
  that starts a stream answers its session number; a stop that names a session stops that one
  only, never one begun after it.
- A save that carries `based_on` is refused when the stored value changed since the frontend read
  it (another window, the command line), so nothing made elsewhere is overwritten.
- Data kept only on this computer (the training log, local scores, the voice log, the
  notifications) never leaves it unless the person exports it.
- `#[assist(..)]` marks help a live game withholds; `aiExplain` is refused during a live game.
- Settings: `saveDesktopSettings` writes only what changed between `base` and `settings`, so
  another window's changes stay, and answers the settings as stored. `settings` answers the core
  settings, `desktopSettings` the core's and the desktop's together.
- AI: `aiSetOptions` with no model takes the account's first; the model and effort it sets are
  used by every AI feature. `aiDisconnect` forgets the ChatGPT sign-in on this profile only.
- System: `freeSpace` is read when asked and is none when the system does not say; a frontend
  asks before a download, to warn when it would fill the disk. `profileSize` counts every file in
  the profile's folder, so the total is never less than shown. `leftoverSize` and
  `removeLeftovers` measure and remove only what the Electron app (2026.11.4 and before) left:
  Chromium's caches and web storage, by exact name, never KChess's own files. `customThemes`
  answers the themes folder's themes with a line per file that could not be used.
- An `#[assist(..)]` gate is checked twice: before the method runs, and again before its answer
  is let out, because a live game may have started while it ran. Its refusal has
  `ErrorKind::Withheld`, which tells a caller to ask again once help is lent.

## Consequences
A change to a method's behaviour updates its area's record; a new method whose meaning its
signature does not carry adds a line there. A frontend relies on these conventions without
reading the core.

## Where
- `crates/kchess-contracts/src/core_api.rs`: `core_api!`, `SettingsApi`, `AiApi`, `SystemApi`
- `crates/kchess-contracts/src/api.rs`: `core_api`, `without_trailing_nulls`, `Assist`, `Assist::refused`
- `crates/kchess-core/src/facade/settings.rs`
- `crates/kchess-core/src/facade/ai.rs`
- `crates/kchess-core/src/facade/system.rs`
- `crates/kchess-core/src/leftovers.rs`
