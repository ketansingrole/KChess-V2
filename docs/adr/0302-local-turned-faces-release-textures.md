# 0302. The chess clock's turned faces release their textures when replaced, unturned or let go with the page

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A chess clock face turned toward a player across the table is drawn as a GPUI `RenderImage`. Its
texture is released by `App::drop_image`, not by dropping the image. The pages are made afresh
after a sign-out, and when the page is released the window being drawn is out of the app's
window list, so a texture cannot be released with it there and then.

## Decision
- `LocalPage::turned` keeps each turned face's picture by side with the text it shows. A face
  replaced or no longer turned releases its old texture (`clock.rs`).
- `LocalPage::release_faces_with_page` releases the faces drawn last when the page is released,
  deferred (`cx.defer`) past the window being drawn.

## Consequences
Any new holder of a turned face must call `drop_image` when it lets go, or the texture leaks.
Releasing on the page's release without deferring would miss the window being drawn.

## Where
- `crates/kchess-page-local/src/lib.rs`: `LocalPage::turned`, `LocalPage::release_faces_with_page`
- `crates/kchess-page-local/src/clock.rs`: `LocalPage::turned_face`
