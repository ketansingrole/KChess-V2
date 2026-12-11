# 0446. The app icon is drawn in code from a few shapes, and xtask writes every size the platforms show

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess needs its icon as an SVG, PNGs, a Windows `.ico`, a macOS `.icns`, a menu bar template,
a tray image, a startup-screen image and inline in the Lichess sign-in page. Artwork taken from
elsewhere would bring its own licence; original artwork made of a few geometric shapes (a rook on
a rounded tile) ships under the project's licence. Each place shows the icon at its own size:
the startup screen at 72 points, the macOS menu bar at 18 points, Linux trays at a size they
choose and scale to. macOS icons are tiles inset on a transparent canvas: the reference macOS
icon is an 824px tile on a 1024px canvas, and the Dock shows light and dark variants. macOS app
tiles have continuous corners, which run farther along each edge than a circular arc. The
`.icns` format is built by macOS' `iconutil`, which no other OS has.

## Decision
`cargo xtask app-icon` draws the rook and tile from the same shape list for every output, the
raster ones supersampled then shrunk for smooth edges. The tile's outline is a superellipse
corner (power 2.6) over 30% of the side, so the corners flow into the straight edges; it is the
same outline in the raster and the SVG. A thin darker edge keeps the tile readable on light
backgrounds. The outputs:

- `apps/gpui/build/icon.svg`, `icon.png`, `icon.ico` and `apps/gpui/assets/icon.png`: the tile
  edge to edge, for the window icon, the startup screen and Linux.
- `apps/gpui/build/icon-light.png`, `icon-dark.png` and `icon.icns`: the tile inset by
  `MACOS_INSET` (100/1024 per side), light and dark.
- `apps/gpui/build/tray-template.png`: the rook alone as a 36px template image (18 points at
  2x), black with the shape as its opacity, filling the square but for a 4% margin, so the menu
  bar tints the app's own rook for light, dark and highlighted.
- `apps/gpui/build/tray.png`: a 64px tile for Linux trays, which scale it themselves.
- `apps/gpui/assets/icon-splash.png`: 144px, the startup screen's 72 points at 2x.
- The `APP_ICON_SVG` constant of `crates/kchess-core-lichess/src/lichess/oauth/page.rs`: the
  light SVG without namespace, title, size or line breaks, rewritten in place.

Off macOS the `.icns` is skipped with a message.

## Consequences
A change to the icon is a change to the shapes or themes in `tooling/xtask/src/app_icon.rs`,
followed by `cargo xtask app-icon` on macOS so every output, the sign-in page included, moves
together; never edit an output by hand. A new place that shows the icon adds an output here at
that place's size and scale. The page's `APP_ICON_SVG` must stay a raw string the writer can find.

## Where
- `tooling/xtask/src/app_icon.rs`: `write`
- `tooling/xtask/src/app_icon.rs`: `tile_outline`, `CORNER`, `CORNER_POWER`
- `tooling/xtask/src/app_icon.rs`: `MACOS_INSET`, `framed`
- `tooling/xtask/src/app_icon.rs`: `render_tile`
- `tooling/xtask/src/app_icon.rs`: `menu_bar_template`
- `tooling/xtask/src/app_icon.rs`: `inline_svg`, `write_page_icon`
- `tooling/xtask/src/app_icon.rs`: `write_icns`
- `crates/kchess-core-lichess/src/lichess/oauth/page.rs`: `APP_ICON_SVG`
