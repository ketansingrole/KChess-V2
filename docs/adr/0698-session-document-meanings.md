# 0698. A page's saved session is one document per session kind, and its fields keep these meanings

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The library keeps each page's unfinished session (`SessionKind`) as a stored document, and the
same types cross the wire: a page saves a `SessionDocument` and `session` answers one. Their doc
comments were the wire schema's descriptions. Several fields carry a meaning or a form that their
name and type do not show, and the pages that restore a session rely on it.

## Decision
- `SessionDocument` is one of four shapes, by kind: `AnalysisSession`, `LocalSession`,
  `ComputerSession`, or, for the `archive:` kinds, the `Identity` of a Game history place.
- `AnalysisSession.path` is the UCI moves from the start to the position shown, separated by
  single spaces (`path_within` keeps the part that is in the PGN). `study` and `chapter` name the
  study chapter the board edits, and are empty when it edits none.
- `ComputerSession.ply` is the move shown. `sparring` is the player the computer imitates in the
  opening, and `people` the rating band of the people it plays like, one of `human::BANDS`;
  either is absent when not used, and a `people` outside the bands is dropped.
- `Sessions` holds the sessions kept, by kind; a kind with none is left out of the document.
- Stored documents write whole numbers without a fraction (`js::whole`, 0450).

## Consequences
A page restoring a session reads these fields with these meanings; changing one changes stored
profiles and the wire schema, whose descriptions no longer carry them.

## Where
- `crates/kchess-domain/src/games/session.rs`: `SessionDocument`, `AnalysisSession`, `LocalSession`, `ComputerSession`, `Sessions`, `Sessions::insert`, `Sessions::take_identity`, `path_within`
