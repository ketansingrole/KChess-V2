# 0108. The local library answers what a change left, so a frontend never reads it again, and refuses a save over a change made elsewhere

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The library (studies, played games, drills, sessions, repertoire misses, view preferences,
notifications), the local puzzle database and its training log, the voice log and model, and the
offline tablebases are kept on this computer and shared by every window and by the command line.
A frontend draws from what each change answers, and two windows can edit the same thing.

## Decision
- **Answers.** A change answers the part it changed whole: `answerMistake` every drill,
  `recordRepertoireMiss` and `restoreRepertoireMisses` every repertoire's misses,
  `reviewRepertoireLine` every repertoire's schedule, the notification writes the notifications
  kept. `studyCommand` answers only the studies it changed when `incremental`. `session`,
  `mistakes`, `playedGames` and `studies` are the library's parts alone; `practiceLibrary` reads
  the studies, drills and repertoire notes that practice and Home show together, at once,
  without played games, sessions or tournaments.
- **No save over another's change.** `studyCommand`'s `based_on` is the chapter's PGN as the
  window last read it, and `saveSession`'s the session as the frontend last read or saved it; a
  save over a change made since (another window, the command line) is refused.
  `deleteCloudChapter` deletes on Lichess first, then here, and the study stays linked so its
  other edits still upload; it is refused for the study's only chapter and once its chapters
  were moved, added or removed since the download.
- **Order and scheduling.** A saved played game becomes the most recent; `playedGames` and
  `mistakeGames` are the most recently played first. A `MistakeGame` is a reviewed game with drills
  in practice. `key` is the review's `review_key` (ADR 0518). Its game is named when known: a
  synced Lichess game sets `gameId` and `account` (and `player` is the account's side), a game
  played here against the computer sets `player` to the side named "You"
  (`PlayedGame::player_side`); otherwise all are absent. `addMistakes` makes drills from a stored
  review's mistakes (one side's when `color` is given) and `practiseTactic` from the player's
  mistakes and blunders of one tactic in an Insights filter's reviewed games, newest first, a few
  at a time; both count only new drills in `added`. `puzzleSchedule` and `runSchedule` list what
  was missed at least once, due soonest first. `clearRepertoireMisses` answers the misses left and
  those removed, for Undo; restoring adds them to any recorded since. `ClearedMisses` answers every
  repertoire's misses left and the cleared repertoire's counts as they were stored (`removed`), so
  Undo adds back what was stored. A window that cleared knows only its own copy; an Undo that put
  that copy back lost a miss another window had recorded meanwhile.
- **Notifications** are kept newest first, at most 100 and none older than 30 days. One recorded
  with the key of a kept one replaces it, or leaves it as it was when it says the same. A view
  preference is shared by every KChess app on the profile; a null value forgets it.
- **Local puzzles.** The puzzle database is downloaded from `database.lichess.org`; `localLadder`
  answers puzzles of rising difficulty for Storm, Streak and Rush. The training log
  (`recordPuzzleAttempt`), local scores (`saveRun`) and the voice log (`saveVoiceAttempt`, which
  answers the entry's id; `voiceHistory` newest first) never leave this computer unless exported.
- **Voice.** `voiceStart` listens for the grammar's phrases and discards any utterance in
  progress; `voiceAccept` takes base64 16-bit little-endian mono PCM at the started rate;
  `voiceFinish` ends the utterance (push-to-talk released); `voiceStop` releases the recognizer
  and its model. `voiceModelInstall` downloads, verifies and unpacks the model, reporting
  `voicemodel:progress`; `voiceModelDelete` is refused while it downloads or voice input listens.
- **Tablebases.** The offline endgame tablebases answer `positionLookup`'s tablebase on this
  computer for the positions they cover. `tablebaseInstall` downloads and verifies the tables not
  yet on disk, reporting `tablebase:progress`; `tablebaseDelete` is refused while they download.

## Consequences
A new change to the library answers what it changed, and a new save that another window can
race carries a `based_on`. Lowering the notification limits drops kept notifications.

## Where
- `crates/kchess-contracts/src/core_api.rs`: `LibraryApi`, `PuzzlesApi`, `VoiceApi`, `StudiesApi`
- `crates/kchess-core/src/facade/library.rs`
- `crates/kchess-core/src/facade/puzzles.rs`
- `crates/kchess-core/src/facade/voice.rs`
- `crates/kchess-core-store/src/store/notifications.rs`: `MAX_ENTRIES`, `RETENTION`
- `crates/kchess-core-store/src/tablebase/mod.rs`
- `crates/kchess-core-voice/src/voice/recognizer.rs`
- `crates/kchess-contracts/src/types/library.rs`: `ClearedMisses`, `MistakeGame`
