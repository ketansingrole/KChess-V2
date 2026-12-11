# 0543. A board picture is decoded by each named format's own decoder, within limits, and scaled to 1,600 pixels

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A screenshot, a copied image or a saved diagram comes as PNG, JPEG, GIF, WebP, BMP or TIFF, the
features `crates/kchess-recognise/Cargo.toml` turns on for `image`. The workspace unifies `image`'s
features with GPUI's (AVIF, OpenEXR, HDR and more, with rayon), so `image::ImageReader` and
`image::open` read every format the build has. Through them, this crate, optimized in debug
builds (`[profile.dev.package.kchess-recognise]` in `Cargo.toml`), compiled all of those decoders
into its library and again into its tests: on Windows CI the costliest unit of the headless job's
build.

Every step after decoding walks each pixel. A board filling a picture 1,600 pixels on its longer
side still has squares of 200 pixels, more than reading a square needs
([0269](0269-kchess-recognise-reading-a-board-picture.md)).

## Decision
`decode` picks the decoder by `image::guess_format` among the six formats and refuses any other,
then checks what `ImageReader::decode` would: the pixels' size against `MAX_DECODE_BYTES`
(512 MiB) and each side against `MAX_DIMENSION` (16,384). `Picture::of` scales a picture whose
longer side is over `MAX_SIDE` (1,600) down to it, lays transparency over white, and keeps the
pixels row by row from the top left, each channel 0 to 255, which every later step relies on.

## Consequences
A new format is a new arm in `decode` and a feature in the crate's `Cargo.toml`, never a return to
`ImageReader`; `tests::a_picture_in_another_format_is_refused` holds that a QOI picture, which the
workspace's `image` reads, is refused. Raising `MAX_SIDE` costs time in every step and changes
what the picture sweep measures ([0070](0070-kchess-ui-reader-picture-reading-measured.md)).

## Where
- `crates/kchess-recognise/src/picture.rs`: `decode`
- `crates/kchess-recognise/src/picture.rs`: `MAX_SIDE`
- `crates/kchess-recognise/src/picture.rs`: `MAX_DIMENSION`
- `crates/kchess-recognise/src/picture.rs`: `MAX_DECODE_BYTES`
- `crates/kchess-recognise/src/picture.rs`: `Picture::of`
- `crates/kchess-recognise/src/picture.rs`: `tests::a_picture_in_another_format_is_refused`
