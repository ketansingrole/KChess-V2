# 0183. A board page sizes its board and panel in the frame it draws, from the shell's page area

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
The shell is drawn every frame; a page only while it shows, so a page's own measures keep the
sizes they had when it was last shown. Opened again after the window or the sidebar changed,
Over the board drew its board at 504px under the panel, then at 628px beside it, then the
panel's actions on one row, before settling: three layouts in three frames. A page's tab bar
wraps to more rows in a narrower page; a board sized from the whole page, or from the tabs' rows
at another width, moved once the tabs had been laid out. A panel's own measure is a frame late,
and a page late when it was hidden.

In GPUI a notify while drawing schedules no frame: one change of size that is not a resize (a
zoom step) would leave the old layout up.

## Decision
- The shell's page area (`page_area_probe`), which every page fills, records each window's page
  area at every layout (`PAGE_AREAS`, read by `page_area`), and re-reads the chosen board size
  (`kchess_ui_app::board_size::read`).
- A page's measured area (`Measured::size_in`) is its last measure grown or shrunk by as much as
  the page area has since, less what the bar above it has grown by, so an area measured before it
  was hidden keeps its inset from the page. Before its first measure, a page sizes from the
  shell's page area less what sits above it (`PlayLayout::area`).
- What sits above an area (`Above`, such as `tab_bar_height`) is computed from the page's width as
  the page draws, not measured.
- `PlayLayout::panel_width` computes what fits in the panel in the frame it draws; it reads
  whether the panel is stacked, so it is called after the board is sized.
- `Measured::probe_then` relies on the shell's page area, and the bar above the area, being laid
  out before the page in it. A change of size is given to the view on the next frame
  (`Window::on_next_frame`), where what follows from the size is set and the view notified, not
  while drawing.

The Books page sizes its book, board and engine panel from the shell's page area (`page_area`),
so its first frame is laid out for the window it opens in.

The line chart's canvas records its measured bounds while drawing and, when they changed, notifies
the chart and refreshes the window from `Window::on_next_frame`, since a notify while drawing
schedules no frame; the points are then placed for the measured width (`LineChart::render`).
The Lessons and Endgames tabs work out their card columns from `column_width` as the list draws
(`page`), so the grid opens with its columns rather than settling into them a frame later.

## Consequences
A page opens laid out for the area it opens in, in its first frame. A shell must keep the probe in
its page area, laid out before the page. A page that sizes from its own measure alone, or
notifies while drawing, brings back the layouts that settle over several frames.

## Where
- `crates/kchess-ui-nav/src/play_layout.rs`: `PAGE_AREAS`, `page_area_probe`, `page_area`,
  `column_width`, `Measured`, `tab_bar_height`, `PlayLayout::area`, `PlayLayout::panel_width`
- `crates/kchess-page-books/src/lib.rs`: `BooksPage::render`
- `crates/kchess-ui/src/chart.rs`: `LineChart::render`
- `crates/kchess-page-practice/src/courses.rs`: `page`
