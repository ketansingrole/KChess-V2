# 0680. Today's practice counts only what can be practised now, from studies still saved and drills the app still has

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Home lists what is due today in each practice that comes back on a schedule: the repertoires'
lines, the mistakes kept from your games, the endgame drills missed and the puzzles missed. Each
is read from its own store, and each store can hold entries nothing can practise any more. The
repertoire schedule is keyed `studyId:color` for a study's repertoire and `opening:<name>:color`
for an opening's; an opening's repertoire is drilled from the explorer's replies, so its lines
are not known ahead and cannot be counted. A study can be deleted while its schedule stays. An
endgame drill's id can come from an older release that had a drill this one no longer has.

## Decision
`Today::at` reads a `Due`: the library's studies, the repertoire schedule and the mistakes kept,
the endgame drills missed (the core's `runSchedule`, each its drill's id and card) and the puzzles
missed (the core's `puzzleSchedule`).
- **Repertoires.** Only a key whose side is `white` or `black` and whose study is still saved is
  counted, by `repertoire_lines::due_in_study`; opening repertoires are left out. Repertoires with
  no line due are left out, and the rest are listed most lines due first.
- **Mistakes.** A kept mistake counts when its due time has come.
- **Endgames.** A missed drill counts when it is due and is either one of your games' endgames
  (`own:`) or a drill of the app's data (`endgame_drills`).
- **Puzzles.** The missed puzzles due are listed in the order the core gives them: `schedule`
  sorts them soonest due first, so the one due longest comes first.

## Consequences
A new kind of repertoire key, or a new prefix of endgame drill id, is not counted until `Today::at`
learns it. Home's puzzle order depends on `schedule` keeping its sort. Nothing due that cannot be
opened is ever counted, at the cost of not showing an opening repertoire's lines.

## Where
- `crates/kchess-domain/src/training/today.rs`: `Due`, `DueRepertoire`, `Today`, `Today::at`
- `crates/kchess-core/src/puzzles/attempts.rs`: `schedule`
- `crates/kchess-page-home/src/lib.rs`
- `crates/kchess-domain/src/training/repertoire_lines.rs`: `due_in_study` (counts a study's due
  lines with `study_roots`, `leaves` and `line_id`, the same lines Practice → Repertoire drills)
