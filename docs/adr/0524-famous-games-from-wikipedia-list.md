# 0524. Famous games are the games of Wikipedia's "List of chess games" that have their own article

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Guess the move offers famous games to play through without the player bringing one. A hand-picked
list would need its own justification and its own move text checked by someone. Wikipedia's "List
of chess games" already makes a selection, groups it by eras, and gives each game that has an
article of its own the moves as that article prints them. Wikipedia's selection and move text are
CC BY-SA 4.0.

## Decision
`CLASSICS` holds exactly the games of that list that have an article of their own, with the moves
as each article gives them and PGN headers added. A game's `players` is spelled as the list names
it ("Anderssen–Kieseritzky") and its `era` is the list's section it sits under. The games are kept
in the list's order, so `eras` can group them by runs of the same era. Each game was copied from
this article:

| Game | Article |
|---|---|
| McDonnell–La Bourdonnais, 1834 | McDonnell–La Bourdonnais, match 4, game 16 |
| Anderssen–Kieseritzky, 1851 | Immortal Game |
| Anderssen–Dufresne, 1852 | Evergreen Game |
| Morphy–Duke of Brunswick and Count Isouard, 1858 | Opera Game |
| Hamppe–Meitner, 1872 | Immortal Draw |
| Lasker–Bauer, 1889 | Lasker versus Bauer, Amsterdam, 1889 |
| Rotlewi–Rubinstein, 1907 | Rotlewi versus Rubinstein |
| Levitsky–Marshall, 1912 | Levitsky versus Marshall |
| Sämisch–Nimzowitsch, 1923 | Immortal Zugzwang Game |
| Glucksberg–Najdorf, 1930 | Polish Immortal |
| Canal–NN, 1934 | Peruvian Immortal |
| Botvinnik–Capablanca, 1938 | Botvinnik versus Capablanca, AVRO 1938 |
| Molinari–Roux Cabral, 1943 | Uruguayan Immortal |
| Byrne–Fischer, 1956 | Game of the Century (chess) |
| Śliwa–Bronstein, 1957 | Immortal Losing Game |
| Fischer–Spassky game 6, Spassky–Fischer games 11 and 13, 1972 | World Chess Championship 1972 |
| Deep Blue–Kasparov, 1996 game 1 | Deep Blue versus Kasparov, 1996, Game 1 |
| Deep Blue–Kasparov, 1997 game 6 | Deep Blue versus Kasparov, 1997, Game 6 |
| Kasparov–Topalov, 1999 | Kasparov's Immortal |
| Kasparov–the World, 1999 | Kasparov versus the World |

## Consequences
The move text stays under CC BY-SA 4.0 and is credited in `THIRD_PARTY_NOTICES.md`; a game added
from elsewhere needs its own licence and credit. A game added or removed follows the list, goes
in the list's order and era, and adds its article to the table above. The test
`every_famous_game_replays_to_its_end` holds each game's ply count and whether its last move mates,
as its article's last move and result say, so a move copied wrong fails it. A game is guessed as
the winner's side, and as White after a draw (`winner`).

## Where
- `crates/kchess-page-practice/src/classics.rs`: `Classic`, `CLASSICS`, `eras`, `winner`
- `crates/kchess-page-practice/src/guess_find.rs`: the famous games list
