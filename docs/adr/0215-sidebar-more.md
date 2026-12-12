# 0215. Five rarely used pages fold under More in the sidebar

Status: Superseded on 2026-12-12.

Players should be able to find all five pages in their own groups. The sidebar scrolls on short
windows. Number shortcuts stay with their destinations so moving Books back to Train keeps
⌘7 on Analysis, ⌘8 on Your games and ⌘9 on Studies.

## Context
The sidebar listed 19 pages in five groups, seven of them under Lichess. Each extra row is one more
to read past on the way to the page wanted (Hick's law), and at the default window's height the
list already reached the footer. Apple's guidelines on sidebars ask to "group hierarchy with
disclosure controls if your app has a lot of content", to keep the sidebar's height manageable,
and to let people decide which areas matter most. Nielsen Norman Group's research on navigation
finds that what is hidden is used less, so only pages few people visit often should be hidden.
KChess has no usage data: the choice below is a judgement and is easy to reverse.

## Decision
- Books, Board editor, Insights, Players and Teams leave their groups and are listed under More,
  a row at the end of the sidebar that discloses them (`Page::MORE`). The board editor also
  opens from a position's Edit position, and Insights from Practice's mistakes; Books, Players
  and Teams have no link from another page.
- More stays open once opened, kept between launches (`sidebar_more`), and shows its pages while
  one of them is open.
- Every page stays in the Go menu, which now lists all of them (it listed the first nine), and in
  Quick Pick. ⌘1 to ⌘9 (Ctrl elsewhere) number the pages outside More, so ⌘7 opens the analysis
  board, which had been Books.
- A test opens every page from the sidebar, finds it in the Go menu and in Quick Pick
  (`every_page_is_reached_from_the_sidebar_the_go_menu_and_quick_pick`).

## Consequences
The sidebar shows 14 pages and More, instead of 19. Someone who uses a folded page often opens
More once. To change which pages fold, edit `Page::MORE`; the menus, the numbering and the test
follow it.

## Where
- `crates/kchess-ui-nav/src/page.rs`: `Page::MORE`, `Page::in_sidebar_groups`
- `apps/gpui/src/shell/sidebar.rs`: `nav_groups`, `more_block`, `toggle_more`
- `apps/gpui/src/menu.rs`: `go_menu`, `numbered_pages`, `GoTo`
