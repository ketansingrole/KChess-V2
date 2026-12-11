# 0303. Spoken phrases are read as the JavaScript reader read them, correcting only known mishearings, never by fuzzy matching

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The voice reader replaces one written in JavaScript, and the corpus
(`crates/kchess-domain/tests/corpus/voice.rs`) pins its answers. That reader lowercased with
`toLowerCase`, split on `\s`, trimmed with `trim`, coerced with `Number(…)`, formatted with
`String(…)` and matched words with regexes; its grammar listed the roles in the declaration order
of its `roles` object (`Object.keys(roles)`).

Speech recognizers mishear a few words in ways a strict reader would turn into the wrong move or
none:
- The letter "a" said "ay" is often heard as "eight": "bishop a three" arrives as
  "bishop eight three".
- The separator "to" is heard as "two": "e two two e four", and "pawn to e5" arrives as
  "pawn two e five".

A reader that guessed at any phrase close to a move would play moves nobody said.

## Decision
- `crates/kchess-domain/src/voice.rs` mirrors the JavaScript semantics through `kchess_domain::js`
  (`js::is_space`, `js::trim`). The library takes no regex crate: each pattern is written by hand
  as the regex it replaces: `is_square` is `/^[a-h][1-8]$/`, `is_rank_digit` is `/^[1-8]$/`,
  `is_source` is `/^(?:[a-h][1-8]|[a-h]|[1-8])$/`, and `split_words` is
  `text.toLowerCase().replace(/[.,!?]/g, '').split(/\s+/)` without empty words or `[unk]`.
  `ROLE_WORDS` keeps `Object.keys(roles)`'s order, which the grammars list.
- Only the known mishearings are corrected:
  - `tokens` reads "eight" followed by a rank word as file a, since rank-then-rank is never a
    square, unless a square follows ("rook eight to a three", where the eight is a source rank).
  - `spoken_move` drops a "2" that follows a complete square and precedes the destination, since
    there it cannot be a source rank.
  - `spoken_move` retries without the source when a lone rank 2 with a named piece fits no move:
    that "two" was the "to" (`a_lone_two_that_fits_no_move_was_a_to`).
- Anything else must name a legal move outright; unrelated speech is `SpokenMove::Invalid`.
- `matching_moves` spells a standard castle in standard UCI (e1g1), which engines expect, though
  the rules write castling king-takes-rook (e1h1). In Chess960 a king two squares away can be an
  ordinary king move (b1c1), so castling there stays king-takes-rook
  (`a_chess960_castle_stays_king_takes_rook`).

## Consequences
A change to the reader must keep the corpus's answers, keep each hand-written pattern equal to
its regex, and add a correction only for a mishearing seen from a recognizer, scoped so it cannot
read a real source rank or file differently. A phrase the corrections do not cover is refused
rather than guessed.

## Where
- `crates/kchess-domain/src/voice.rs`: `ROLE_WORDS`, `is_square`, `is_rank_digit`, `is_source`,
  `split_words`, `tokens`, `matching_moves`, `spoken_move`
- `crates/kchess-domain/tests/corpus/voice.rs`
