# 0710. kchess-recognise's tests write PNG through the PNG encoder itself, not `write_to`

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`image::ImageBuffer::write_to` picks an encoder by format at run time, so calling it compiles
every encoder the workspace's `image` dependency enables into the calling test binary, AVIF's
rav1e encoder among them. `kchess-recognise`'s tests only need PNG bytes to read back.

## Decision
The tests encode with `write_with_encoder(image::codecs::png::PngEncoder::new(..))`, naming the
PNG encoder directly.

## Consequences
Switching these to `write_to` (or another format-dispatching call) pulls every enabled encoder,
rav1e included, into the crate's test build.

## Where
- `crates/kchess-recognise/src/tests.rs`: `png`
- `crates/kchess-recognise/src/picture.rs`: `tests::a_picture_in_another_format_is_refused`
