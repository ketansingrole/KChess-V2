# 0637. A study card rounds its own picture and keeps a fixed number of detail rows

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Studies, openings and books are shown as cards in a grid (`StudyCard`). GPUI does not clip a
child to its parent's rounded corners, so a picture at the top of a card would poke square
corners through the card's rounded outline. A small board shown as the picture draws its own
corner squares, so it has to know the shape it sits in.

Cards in one grid carry different details: one has a description and an edited date, another
neither. A card that drew only the rows it has would be shorter than its neighbours, and the
grid's rows would no longer line up.

The words a search found a card by are matched against its name and second line folded to
lower case (`crate::quick_pick::found` with `crate::quick_pick::lower`), while the words
themselves are not folded there.

## Decision
`card_picture_corners` gives the picture's corners: the card's own radius less 1px for its
border on top, square at the bottom where the card's text begins. The picture rounds its own top
corners with it, and a board shown there takes the same corners (`BoardState::corners`), so its
corner squares follow the card's outline.

`StudyCard::rows` is the number of detail rows every card in a grid keeps (3 where cards show
dates, 2 where they do not); a row with nothing to show is still drawn, empty, at its height.

`StudyCard::found` holds the search's words already in lower case.

A broadcast card in the Watch page's directory rounds its cover the same way: the card's radius
less 1px for its border on top, since GPUI does not clip the cover to the card's rounded corners.

## Consequences
A page showing a board in a card must pass `card_picture_corners` as the board's corners, and
every card of one grid must be given the same `rows`. A caller that passes words in another case
gets nothing lit.

## Where
- `crates/kchess-ui/src/widgets/cards.rs`: `card_picture_corners`, `study_card`, `StudyCard`
- `crates/kchess-ui-board/src/board/state.rs`: `BoardState::corners`
- `crates/kchess-page-studies/src/lib.rs`
- `crates/kchess-page-openings/src/lib.rs`
- `crates/kchess-page-books/src/shelf.rs`
- `crates/kchess-page-watch/src/broadcasts/directory.rs`: `WatchPage::broadcast_card`
