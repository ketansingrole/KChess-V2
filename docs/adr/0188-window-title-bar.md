# 0188. The window's title bar answers each press once, and leaves room for each platform's own controls

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
KChess draws its own title bar on every platform: the sidebar's header beside the top bar, and
the top bar inside GPUI Kit's `TitleBar`.

- On Windows, a press on part of the title bar marked as a drag area (the caption hit test) moves
  the window before any element under it hears it, so a button drawn over a drag area never
  receives its click.
- A double click on a title bar zooms the window. When two elements answered the same press (the
  top bar and its `TitleBar` both did, and so did the sidebar's name over its header), one double
  click zoomed the window and restored it again.
- macOS draws its traffic lights over the window's top-left corner, 84 window points wide whatever
  the interface size; full screen hides them.
- GPUI Kit's `TitleBar` ends with the window's minimize, maximize and close buttons on Windows,
  and on Linux when the window draws its own decorations; on macOS the traffic lights stay.
- Mission Control, the Window menu and screen readers tell windows apart by their titles.
- macOS centres its traffic lights by their own height, and that height differs between its
  releases, so a centre left to macOS drifts off the top bar from one release to the next.

Unless the app owns the title bar's drags, macOS also answers a double click on the window's top 28
points itself: with GPUI Kit's `TitleBar` zooming the window too, one double click zooms it twice,
and macOS delays clicks there to tell double ones apart.

## Decision
- A control on a title bar is wrapped in `over_title_bar`, which occludes the drag area under it,
  so it takes its own press.
- A drag area (`drag_area`) answers no press itself. Outside GPUI Kit's `TitleBar`, only the
  sidebar's header answers (`title_bar`): dragging moves the window, a double click zooms it. The
  top bar adds no handler of its own; its `TitleBar` moves and zooms the window.
- The sidebar toggle sits 84 points from the left on macOS outside full screen, divided by the
  zoom so it clears the traffic lights at any interface size; elsewhere, and in full screen, it
  sits on the column of the navigation's icons (`toggle_left`). While the sidebar is closed on
  macOS outside full screen, the top bar's left side starts with a spacer that keeps the location
  8 px clear of the toggle floating over it.
- The top bar's right end puts the notification bell after the connection, update and work state,
  so the bell stays put as those come and go.
- The window's title is the page's name and the app's (`window_title`); Home is the app's name
  alone.
- The traffic lights' middle is put on the top bar's middle (`TOPBAR_HEIGHT` times the zoom,
  halved), 12 points in beside the sidebar toggle, through the patched
  `Window::set_traffic_light_centre`, each time the zoom is applied (`traffic_lights`,
  `TRAFFIC_LIGHT_X`).

On macOS the sidebar's 1 px edge leaves the header row and is drawn only on the body below it,
where it would otherwise cut through the traffic lights; elsewhere the whole sidebar carries it
(`Workspace::render_sidebar`). The app's name beside the sidebar toggle is a `drag_area` over the
sidebar's header, which alone answers its presses (`Workspace::render_sidebar_toggle`).
The main window is opened with `app_owns_titlebar_drag`, so only KChess's own title bar
(`shell::title_bar`, GPUI Kit's `TitleBar`) moves and zooms it. The window opens with its traffic
lights 12 points in and 21 down, beside the sidebar toggle; `interface_zoom::apply` then keeps them
on the top bar's middle at every interface size.

## Consequences
A new control on the top bar or the sidebar's header goes through `over_title_bar`, or it is
dead on Windows. A second element answering presses on a title bar brings back the zoom that
undoes itself. A change to the toggle's place keeps it clear of the traffic lights at every
interface size.

## Where
- `apps/gpui/src/shell.rs`: `over_title_bar`, `drag_area`, `title_bar`, `toggle_left`, `toggle_style`, `Workspace::render_topbar`, `Workspace::render_topbar_content`, `Workspace::render_topbar_right`, `window_title`
- `crates/kchess-ui-nav/src/interface_zoom.rs`: `apply`, `traffic_lights`, `TRAFFIC_LIGHT_X`
- `apps/gpui/src/shell/sidebar.rs`: `Workspace::render_sidebar`, `Workspace::render_sidebar_toggle`
- `apps/gpui/src/main.rs`: `main_window_options_at`
