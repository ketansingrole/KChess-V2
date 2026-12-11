# 0421. The layout reads right to left through logical edges and direction-following rows

Status: Accepted, 2026-12-10.

## Context
Stage 4 of localization (ADR 0084 for formats, ADR 0420 for the catalog): before an Arabic
catalog can ship, the interface has to lay itself out right to left. KChess drew every row with
GPUI Kit's `h_flex` (621 of them) and placed things with physical edges (`pl`, `left`,
`border_l_1`, `text_right`, `justify_end`…: 123 calls outside the board and the charts), so a
right-to-left language would have kept every row, padding and border where English has it.

GPUI itself can lay out right to left. Its layout engine, Taffy 0.16, implements CSS `direction`
for flexbox, and the text system shapes right-to-left runs. GPUI Kit 0.13 adds a global
`LayoutDirection` (from the system's languages, or set by the app) that its own components read:
menus, tabs, switches, progress bars, sheets and toasts mirror themselves, and it offers logical
helpers (`ps`/`pe`, `ms`/`me`, `border_s`/`border_e`, `flex_row_dir`) that take a `cx`. What it does
not do is mirror a plain `h_flex` row: rows opt in one by one.

## Decision
- **One direction, from the language.** `Language::is_right_to_left` decides it, so the
  direction always follows the words on screen. `kchess_ui::direction::follow_language` sets GPUI
  Kit's global to match when the app starts, so the kit's components and ours agree. The global
  Kit derives from the system is overridden: an Arabic system with English chosen reads left to
  right.
- **Rows follow the direction.** `kchess_ui::direction::h_flex` is GPUI Kit's row, reversed when
  the language reads right to left; every page, the shell and the shared crates import it in
  place of GPUI Kit's. `flex_reading_row` does the same for a `div().flex()` row.
- **Logical edges without a `cx`.** `kchess_ui::direction::LogicalEdges` (`pad_start`,
  `margin_end`, `inset_start`, `border_start_1`, `rounded_top_end`, `text_align_end`,
  `justify_row_end`…) maps start and end to left and right from the language, so the widgets that
  draw from a palette alone, with no `cx`, can use them. GPUI Kit's own `ps`/`pe` stay valid where
  a `cx` is at hand; both read the same direction.
- **What does not mirror.** The board is not mirrored: a chessboard reads from White's side in
  every language, so `crates/kchess-ui-board/src/board/` keeps physical rows and edges. The rating
  and evaluation charts (`kchess_ui::chart`) and Tournaments' timeline keep time running left to
  right. Arrow keys on the board keep their meaning.
- **Icons that point.** `kchess_ui::icon` swaps the icons that carry a direction (chevrons, arrows,
  back and forward, the sidebar's panel) when the layout reads right to left; Fluent's `panel_right`
  was added for the sidebar toggle.
- **Isolation marks where they are needed.** Fluent wraps each placeable in Unicode isolates
  (FSI and PDI) only in right-to-left languages, where a Latin name or a number inside Arabic text
  would otherwise reorder; left-to-right languages keep them off, as GPUI draws them as blanks in
  some fonts.
- **A right-to-left pseudo-locale.** `Language::PseudoRightToLeft` writes each piece of text
  accented, 40 per cent longer and reversed, wrapped in right-to-left marks;
  `KCHESS_PSEUDO_LOCALE=rtl` chooses it in development builds.
- **Checked.** `the_pages_hold_their_place_when_they_read_right_to_left`
  (`apps/gpui/src/e2e/audit.rs`) draws every page at every audit size in it, holds each to the
  layout audit's rules, and checks that Home's name, in the sidebar and as the page's title, sits
  on the right half of the window. The `physical_edge` lint (`cargo xtask lints`) refuses a
  physical edge or GPUI Kit's `h_flex` in every file `literal_text` covers, except the board, the
  charts and the timeline; a line that must keep one says why on the line before.

## Consequences
- 621 rows and 123 edges follow the direction; 46 physical edges remain, in the board, the charts
  and the timeline, by design.
- The first right-to-left run found the top bar's own row and the sidebar toggle's position
  written physically (a `div().flex()` row and a `StyleRefinement` inset); both now follow it.
- The lint reads syntax: a physical edge written into a `StyleRefinement`'s fields, or a
  `div().flex()` row with several children, is not caught; the right-to-left audit is what sees
  those.
- Not verified: where macOS puts the traffic lights when KChess reads right to left on a
  left-to-right system (the sidebar toggle keeps its 84 px offset from the end it is on), and
  how Windows' caption buttons sit. Nothing here has run on macOS or Windows yet.
