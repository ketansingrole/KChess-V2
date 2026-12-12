# 0302. The chess clock's turned faces release their textures when replaced, unturned or let go with the page

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A chess clock face turned toward a player across the table is drawn as a GPUI `RenderImage`. Its
texture is released by `App::drop_image`, not by dropping the image. The pages are made afresh
after a sign-out, and when the page is released the window being drawn is out of the app's
window list, so a texture cannot be released with it there and then.

GPUI cannot rotate text, so a clock face turned toward a player is drawn as a picture of the text
(`rotated_text_image`). It is handed over as a `RenderImage` rather than a PNG because GPUI keeps
every PNG it decodes for the rest of the session, and a running clock makes a new face every
second.

## Decision
- `LocalPage::turned` keeps each turned face's picture by side with the text it shows. A face
  replaced or no longer turned releases its old texture (`clock.rs`).
- `LocalPage::release_faces_with_page` releases the faces drawn last when the page is released,
  deferred (`cx.defer`) past the window being drawn.

## Consequences
Any new holder of a turned face must call `drop_image` when it lets go, or the texture leaks.
Releasing on the page's release without deferring would miss the window being drawn.

`turned_clock_faces_counting_down` is an ignored benchmark (not part of `check`) that prints how
much the process grows while a turned clock face counts down, read from `/proc` on Linux; run it
with `cargo test -p kchess-gpui e2e::memory -- --ignored --nocapture` after changing how turned
faces are drawn or released.

## Where
- `crates/kchess-page-local/src/lib.rs`: `LocalPage::turned`, `LocalPage::release_faces_with_page`
- `crates/kchess-page-local/src/clock.rs`: `LocalPage::turned_face`
- `crates/kchess-ui-board/src/game_image.rs`: `rotated_text_image`
- `apps/gpui/src/e2e/memory.rs`: `turned_clock_faces_counting_down`
