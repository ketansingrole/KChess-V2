# 0251. Each view preference is declared once and read on its own, so one unreadable value never loses the others

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
View preferences record how each page was last left (tabs, filters, sort orders, toggles). The
core keeps them under one `kchess:` name each in one document, so every KChess app on the profile
opens a page as it was left. Releases share that document: a later release may write names this
one does not know, an earlier release wrote values this one reads differently (the interface size
was once kept as `"auto"`), and a value can be damaged. A null at the top level of a preference
means "forget it", so a preference's own value must never hold a null.

## Decision
- `view_preferences!` declares each preference once: its field, its change's variant, its type
  and its stored name. From that it makes `ViewPreferences` (every preference, `None` where none
  is kept so the page's default applies), `ViewPreference` (one preference set with `Some` or
  forgotten with `None`, sent as `{ key, value }`) and `VIEW_PREFERENCE_KEYS`.
- `ViewPreferences::from_stored` decodes each stored value on its own by its type: a null, or a
  value that does not read as the type, is unset; a name this release does not know is skipped.
  The others still load. An earlier `"auto"` interface size therefore reads as unset, which is
  Auto.
- `ViewPreferences::any_kept` is true when the profile keeps any preference at all, including
  ones this release does not know or cannot read: it marks a profile in use before
  (`crates/kchess-ui-app/src/prefs.rs`: `used`).
- Nested preference types read leniently too: `ExplorerPreferences` reads an unknown database
  kind as Lichess's games (`lenient_kind`), drops speeds it does not know (`known_speeds`), reads
  an unknown colour as White and an unknown database side as either side (`lenient_side`).
- Optional parts of a preference are left out rather than written as null
  (`OpenedBook::diagram`, `ExplorerPreferences::db_color`).
- An earlier release kept one book alone (`book_path`, with its page in `book_page`). When no
  `books` list is kept, the Books page's shelf reads that book as the list's only one (`listed`).
- The core refuses a preference whose JSON text is over `MAX_VALUE` (16 Ki UTF-16 units; lists of
  recent items stay well below it) and a new name once `MAX_KEYS` (500) are kept (the app names
  fewer than a hundred).

## Consequences
A new preference is one line in the `view_preferences!` invocation; its stored name must stay
unique and well-formed (`kchess:` and lowercase letters, digits, `-` and `:`). A type change to a
preference must read what earlier releases wrote or accept that those values read as unset.
Optional fields inside a preference need `skip_serializing_if = "Option::is_none"`. The core's
store keeps names it does not know through its writes, so a later release's preferences survive.

## Where
- `crates/kchess-contracts/src/types/view_preferences.rs`: `view_preferences!`, `ViewPreferences::from_stored`, `ViewPreferences::any_kept`, `ExplorerPreferences`, `OpenedBook`
- `crates/kchess-core-store/src/store/view_preferences.rs`: `all`, `set`, `MAX_VALUE`, `MAX_KEYS`
- `crates/kchess-page-books/src/shelf.rs`: `listed`, `a_book_without_a_diagram_is_kept_without_null`
  (an `OpenedBook` with no diagram is kept without a `diagram` field: the core refuses a
  preference holding null, which once lost the whole list)
