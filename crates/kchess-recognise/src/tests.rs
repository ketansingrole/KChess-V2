//! Pictures drawn here with bundled sets, read whole. How well the app's own pictures are read,
//! on every set and board, is measured in `kchess-ui-board`'s `picture` tests.

use super::*;
use kchess_testkit::random::Rng;
use shakmaty::Role;

/// A bundled set, read from the app's assets.
fn set(name: &str) -> PieceSet {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/gpui/assets/pieces")
        .join(name);
    let pieces = Color::ALL
        .into_iter()
        .flat_map(|color| Role::ALL.into_iter().map(move |role| Piece { color, role }))
        .map(|piece| {
            let color = if piece.color == Color::White {
                'w'
            } else {
                'b'
            };
            let role = piece.role.upper_char();
            let svg = std::fs::read(folder.join(format!("{color}{role}.svg"))).unwrap();
            (piece, svg)
        })
        .collect();
    PieceSet {
        name: name.into(),
        pieces,
    }
}

fn recogniser() -> &'static Recogniser {
    static RECOGNISER: std::sync::LazyLock<Recogniser> = std::sync::LazyLock::new(|| {
        Recogniser::new(vec![set("cburnett"), set("merida"), set("letter")])
    });
    &RECOGNISER
}

/// `board` drawn with `pieces` on light and dark squares of `square` pixels, from White's side
/// or Black's, with `margin` pixels of white page around it.
fn picture(
    board: &Board,
    pieces: &PieceSet,
    square: usize,
    white_at_bottom: bool,
    margin: u32,
) -> image::RgbaImage {
    picture_redrawn(
        board,
        pieces,
        square,
        white_at_bottom,
        margin,
        &|_, drawn| drawn,
    )
}

/// `picture`, each piece's drawing passed through `redraw` first.
fn picture_redrawn(
    board: &Board,
    pieces: &PieceSet,
    square: usize,
    white_at_bottom: bool,
    margin: u32,
    redraw: &dyn Fn(Piece, Vec<[f32; 4]>) -> Vec<[f32; 4]>,
) -> image::RgbaImage {
    let side = (square * 8) as u32;
    let mut image =
        image::RgbaImage::from_pixel(side + 2 * margin, side + 2 * margin, image::Rgba([255; 4]));
    for row in 0..8u32 {
        for column in 0..8u32 {
            let (file, rank) = if white_at_bottom {
                (column, 7 - row)
            } else {
                (7 - column, row)
            };
            let colour = if (row + column) % 2 == 1 {
                [181, 136, 99, 255]
            } else {
                [240, 217, 181, 255]
            };
            let size = square as u32;
            let (left, top) = (margin + column * size, margin + row * size);
            for y in 0..size {
                for x in 0..size {
                    image.put_pixel(left + x, top + y, image::Rgba(colour));
                }
            }
            let at = Square::from_coords(shakmaty::File::new(file), shakmaty::Rank::new(rank));
            let Some(piece) = board.piece_at(at) else {
                continue;
            };
            let svg = &pieces
                .pieces
                .iter()
                .find(|(drawn, _)| *drawn == piece)
                .unwrap()
                .1;
            let drawn = redraw(piece, draw(svg, square).unwrap());
            for (index, [r, g, b, a]) in drawn.into_iter().enumerate() {
                let (x, y) = (
                    left + (index % square) as u32,
                    top + (index / square) as u32,
                );
                let under = image.get_pixel(x, y).0;
                let over = |c: f32, u: u8| (c + (1. - a / 255.) * f32::from(u)).round() as u8;
                image.put_pixel(
                    x,
                    y,
                    image::Rgba([over(r, under[0]), over(g, under[1]), over(b, under[2]), 255]),
                );
            }
        }
    }
    image
}

/// Through the PNG encoder itself: `write_to` would compile every encoder the workspace's `image`
/// has into the tests, AVIF's rav1e among them.
fn png(image: &image::RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    image
        .write_with_encoder(image::codecs::png::PngEncoder::new(&mut bytes))
        .unwrap();
    bytes
}

/// A position drawn with a bundled set is read square for square, from either side, with
/// castling where king and rook stand at home.
#[test]
fn a_drawn_position_is_read_from_either_side() {
    let fen = "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP1B1PPP/R2QKB1R w KQ - 0 1";
    let board = fen
        .parse::<shakmaty::fen::Fen>()
        .unwrap()
        .into_setup()
        .board;
    for (name, square, white_at_bottom) in [
        ("cburnett", 50, true),
        ("merida", 40, false),
        ("letter", 64, true),
    ] {
        let pieces = set(name);
        let read = recogniser()
            .read(&png(&picture(&board, &pieces, square, white_at_bottom, 17)))
            .unwrap();
        assert_eq!(read.fen, fen, "{name}");
        assert_eq!(read.white_at_bottom, white_at_bottom, "{name}");
        assert_eq!(read.turn, Color::White);
        assert!(read.doubtful.is_empty(), "{name}: {:?}", read.doubtful);
    }
    assert_eq!(
        recogniser().set_names().collect::<Vec<_>>(),
        ["cburnett", "merida", "letter"]
    );
}

/// A blank page, photo-like pictures of soft colour and grain, a picture too small for a board
/// and bytes that are no picture are refused.
#[test]
fn pictures_without_a_board_are_refused() {
    let blank = image::RgbaImage::from_pixel(400, 300, image::Rgba([250, 250, 250, 255]));
    assert_eq!(recogniser().read(&png(&blank)), Err(Refusal::NoBoard));
    let tiny = image::RgbaImage::from_pixel(40, 40, image::Rgba([0, 0, 0, 255]));
    assert_eq!(recogniser().read(&png(&tiny)), Err(Refusal::NoBoard));
    assert_eq!(
        recogniser().read(b"GIF89a, then nothing"),
        Err(Refusal::Unreadable)
    );
    kchess_testkit::random::check(3, |rng: &mut Rng| {
        // Soft patches of colour (a coarse grid of random colours, blended) and grain.
        let grid: Vec<[f32; 3]> = (0..36)
            .map(|_| [0, 1, 2].map(|_| rng.below(256) as f32))
            .collect();
        let at = |x: usize, y: usize| grid[y.min(5) * 6 + x.min(5)];
        let mut photo = image::RgbaImage::new(500, 500);
        for y in 0..500u32 {
            for x in 0..500u32 {
                let (fx, fy) = (x as f32 / 100., y as f32 / 100.);
                let (cx, cy, tx, ty) = (fx as usize, fy as usize, fx.fract(), fy.fract());
                let mut pixel = [0u8, 0, 0, 255];
                for (c, channel) in pixel.iter_mut().take(3).enumerate() {
                    let top = at(cx, cy)[c] * (1. - tx) + at(cx + 1, cy)[c] * tx;
                    let bottom = at(cx, cy + 1)[c] * (1. - tx) + at(cx + 1, cy + 1)[c] * tx;
                    let grain = rng.below(31) as f32 - 15.;
                    *channel = (top * (1. - ty) + bottom * ty + grain).clamp(0., 255.) as u8;
                }
                photo.put_pixel(x, y, image::Rgba(pixel));
            }
        }
        assert_eq!(recogniser().read(&png(&photo)), Err(Refusal::NoBoard));
    });
    assert_eq!(
        Refusal::NoBoard.to_string(),
        "No board found in the picture"
    );
    assert_eq!(
        Refusal::Unreadable.to_string(),
        "That picture could not be read"
    );
}

/// A screenshot cut a little into the board, its outer squares narrower than the rest, and a
/// board with lines drawn between its squares wider than a scaled edge's blur, are read.
#[test]
fn a_cut_board_and_a_board_with_lines_between_squares_are_read() {
    let fen = "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP1B1PPP/R2QKB1R w KQ - 0 1";
    let board = fen
        .parse::<shakmaty::fen::Fen>()
        .unwrap()
        .into_setup()
        .board;
    let pieces = set("cburnett");
    for (square, cut) in [(60, 7), (60, 9), (45, 5), (90, 12)] {
        let whole = picture(&board, &pieces, square, true, 0);
        let side = whole.width() - 2 * cut;
        let cut_into = image::imageops::crop_imm(&whole, cut, cut, side, side).to_image();
        let read = recogniser().read(&png(&cut_into)).unwrap();
        assert_eq!(read.fen, fen, "{square} pixels cut by {cut}");
    }
    for (square, line) in [(90, 3), (90, 4), (64, 3)] {
        let mut lined = picture(&board, &pieces, square, true, 6);
        let colour = image::Rgba([231, 196, 106, 255]);
        for k in 1..8 {
            let at = 6 + (k * square) as u32 - line / 2;
            for along in 6..6 + 8 * square as u32 {
                for across in at..at + line {
                    lined.put_pixel(across, along, colour);
                    lined.put_pixel(along, across, colour);
                }
            }
        }
        let read = recogniser().read(&png(&lined)).unwrap();
        assert_eq!(read.fen, fen, "{square} pixels, lines {line} wide");
    }
}

/// Coordinate labels in the corners of the edge squares, as a website draws them in the other
/// square's colour, are left out of the squares, a piece standing on a labelled square included.
#[test]
fn coordinate_labels_are_left_out() {
    let fen = "r3k2r/pppq1ppp/2n5/8/8/2N5/PPPQ1PPP/R3K2R w KQkq - 0 1";
    let board = fen
        .parse::<shakmaty::fen::Fen>()
        .unwrap()
        .into_setup()
        .board;
    let pieces = set("cburnett");
    let square = 60u32;
    let margin = 10;
    let mut image = picture(&board, &pieces, square as usize, true, margin);
    let light = image::Rgba([240, 217, 181, 255]);
    let dark = image::Rgba([181, 136, 99, 255]);
    // A small mark like a digit or a letter, `width` by `height` pixels at `(left, top)`.
    let mut mark = |left: u32, top: u32, width: u32, height: u32, row: u32, column: u32| {
        let colour = if (row + column) % 2 == 1 { light } else { dark };
        for y in top..top + height {
            for x in left..left + width {
                // A hollow box, as a digit's outline would leave the square showing inside.
                if x == left || x + 1 == left + width || y == top || y + 1 == top + height {
                    image.put_pixel(x, y, colour);
                }
            }
        }
    };
    for row in 0..8 {
        // The ranks down the left edge, in each square's top left corner.
        mark(margin + 3, margin + row * square + 3, 7, 11, row, 0);
    }
    for column in 0..8 {
        // The files along the bottom edge, in each square's bottom right corner.
        mark(
            margin + column * square + square - 10,
            margin + 7 * square + square - 12,
            7,
            9,
            7,
            column,
        );
    }
    let read = recogniser()
        .read_image(&image::DynamicImage::ImageRgba8(image))
        .unwrap();
    assert_eq!(read.fen, fen);
    assert!(read.white_at_bottom);
    assert!(read.doubtful.is_empty(), "{:?}", read.doubtful);
}

/// A board drawn from Black's side with only its kings, each on the other's home rank, reads
/// as White's from the pieces alone; its coordinates tell which way up it is: along the side,
/// the "8" with two holes and the narrow "1", or along the bottom, the "a" with a hole and the
/// "h" with none; printed inside the edge squares or around the board.
#[test]
fn coordinates_tell_which_way_up_a_board_is() {
    let fen = "4K3/8/8/8/8/8/8/4k3 w - - 0 1";
    let board = fen
        .parse::<shakmaty::fen::Fen>()
        .unwrap()
        .into_setup()
        .board;
    let pieces = set("cburnett");
    let square = 60u32;
    let margin = 30;
    let plain = picture(&board, &pieces, square as usize, false, margin);
    let read = |image: image::RgbaImage| {
        recogniser()
            .read_image(&image::DynamicImage::ImageRgba8(image))
            .unwrap()
    };
    assert!(read(plain.clone()).white_at_bottom);
    // A glyph of `width` by `height` pixels at `(left, top)`, in strokes two pixels thick: a box
    // (one hole), a box with a bar across (two, an "8"), a bar (none, a "1"), or a box open at
    // the bottom (none, an "h").
    #[derive(Clone, Copy, PartialEq)]
    enum Glyph {
        Box,
        Eight,
        One,
        Arch,
    }
    // In the square's other colour, as a website prints it on the square.
    let other = |row: u32, column: u32| {
        if (row + column) % 2 == 1 {
            image::Rgba([240, 217, 181, 255])
        } else {
            image::Rgba([181, 136, 99, 255])
        }
    };
    let draw =
        |image: &mut image::RgbaImage, glyph: Glyph, at: (u32, u32), colour: image::Rgba<u8>| {
            let (left, top) = at;
            let (width, height) = if glyph == Glyph::One {
                (3, 16)
            } else {
                (10, 16)
            };
            for y in 0..height {
                for x in 0..width {
                    let side = x < 2 || x + 2 >= width;
                    let on = match glyph {
                        Glyph::One => true,
                        Glyph::Box => side || y < 2 || y + 2 >= height,
                        Glyph::Eight => side || y < 2 || y + 2 >= height || (7..9).contains(&y),
                        Glyph::Arch => side || y < 2,
                    };
                    if on {
                        image.put_pixel(left + x, top + y, colour);
                    }
                }
            }
        };
    // From Black's side the top row is rank 1 and the left column the h-file.
    let mut ranks = plain.clone();
    for row in 0..8 {
        let glyph = match row {
            0 => Glyph::One,
            7 => Glyph::Eight,
            _ => Glyph::Box,
        };
        draw(
            &mut ranks,
            glyph,
            (margin + 3, margin + row * square + 3),
            other(row, 0),
        );
    }
    assert!(!read(ranks).white_at_bottom);
    let mut files = plain.clone();
    for column in 0..8 {
        let glyph = match column {
            0 => Glyph::Arch,
            _ => Glyph::Box,
        };
        let at = (
            margin + column * square + square - 13,
            margin + 8 * square - 19,
        );
        draw(&mut files, glyph, at, other(7, column));
    }
    assert!(!read(files).white_at_bottom);
    // Around the board, in ink on the page: the ranks to the left of each row and the files
    // below each column.
    let ink = image::Rgba([40, 40, 40, 255]);
    let mut beside = plain.clone();
    for row in 0..8 {
        let glyph = match row {
            0 => Glyph::One,
            7 => Glyph::Eight,
            _ => Glyph::Box,
        };
        let left = if glyph == Glyph::One { 14 } else { 10 };
        draw(&mut beside, glyph, (left, margin + row * square + 22), ink);
    }
    assert!(!read(beside).white_at_bottom);
    let mut below = plain;
    for column in 0..8 {
        let glyph = match column {
            0 => Glyph::Arch,
            _ => Glyph::Box,
        };
        let at = (margin + column * square + 25, margin + 8 * square + 7);
        draw(&mut below, glyph, at, ink);
    }
    assert!(!read(below).white_at_bottom);
}

/// Arrows drawn over a board as websites draw them, see-through, from square to square and over
/// the pieces on their way, crossing each other, are left out of the squares: a square under one
/// alone is empty, a piece under one is the piece. Each arrow is two squares long or more: one a
/// square long crosses a single line between squares, on small squares too little of one to be
/// told from a piece.
#[test]
fn arrows_over_the_board_are_left_out() {
    // As websites colour them: green, red, blue and orange.
    const COLOURS: [[f32; 3]; 4] = [
        [21., 120., 27.],
        [136., 32., 32.],
        [0., 48., 136.],
        [230., 143., 0.],
    ];
    let pieces = set("cburnett");
    kchess_testkit::random::check(12, |rng: &mut Rng| {
        let board = random_position(rng);
        let square = 40 + rng.below(30);
        let white_at_bottom = rng.chance(50);
        let margin = 10;
        let mut image = picture(&board, &pieces, square, white_at_bottom, margin);
        let alpha = 0.5 + rng.below(30) as f32 / 100.;
        let width = square as f32 * (0.15 + rng.below(10) as f32 / 100.);
        let centre = |at: usize| {
            let (column, row) = (at % 8, at / 8);
            [
                margin as f32 + (column as f32 + 0.5) * square as f32,
                margin as f32 + (row as f32 + 0.5) * square as f32,
            ]
        };
        let arrows = 1 + rng.below(3);
        let mut drawn = Vec::new();
        while drawn.len() < arrows {
            let from = rng.below(64);
            let to = (from + 1 + rng.below(63)) % 64;
            let apart = (from % 8).abs_diff(to % 8).max((from / 8).abs_diff(to / 8));
            if apart < 2 {
                continue;
            }
            let colour = *rng.pick(&COLOURS).unwrap();
            drawn.push((centre(from), centre(to), colour));
            let ([x0, y0], [x1, y1]) = (centre(from), centre(to));
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = dx.hypot(dy);
            // Each pixel within half the arrow's width of the line between the centres, once.
            for (x, y, pixel) in image.enumerate_pixels_mut() {
                let (px, py) = (x as f32 + 0.5 - x0, y as f32 + 0.5 - y0);
                let along = (px * dx + py * dy) / length;
                let off = (px * dy - py * dx).abs() / length;
                if (0. ..=length).contains(&along) && off <= width / 2. {
                    for c in 0..3 {
                        let beneath = f32::from(pixel[c]);
                        pixel[c] = (beneath + alpha * (colour[c] - beneath)).round() as u8;
                    }
                }
            }
        }
        let read = recogniser()
            .read_image(&image::DynamicImage::ImageRgba8(image))
            .unwrap();
        let wrong: Vec<Square> = Square::ALL
            .into_iter()
            .filter(|&at| read.board.piece_at(at) != board.piece_at(at))
            .collect();
        assert!(
            wrong.is_empty(),
            "{square} pixels, alpha {alpha}, arrows {drawn:?}: {wrong:?} of {}",
            read.fen
        );
    });
}

/// How a printed diagram is drawn: dark squares hatched with lines `spacing` pixels apart along
/// a row and `thickness` thick, rising (`/`) or falling (`\`), on squares of `square` pixels,
/// White's figurines outlined `outline` of a square thick; in black and white alone (a 1-bit
/// scan) or with grey edges.
#[derive(Clone, Copy, Debug)]
struct Print {
    square: usize,
    spacing: f32,
    thickness: f32,
    rising: bool,
    outline: f32,
    one_bit: bool,
}

/// How much finer than the picture a printed diagram is drawn, for its grey edges.
const FINE: usize = 4;

/// `piece` of `pieces` as a book's figurine at `size` pixels: which pixels are ink and which
/// are the piece at all. White's is an outline `outline` pixels wide filled white, Black's
/// solid ink.
fn figurine(
    pieces: &PieceSet,
    piece: Piece,
    size: usize,
    outline: usize,
) -> (Vec<bool>, Vec<bool>) {
    let svg = &pieces
        .pieces
        .iter()
        .find(|(drawn, _)| *drawn == piece)
        .unwrap()
        .1;
    let inside: Vec<bool> = draw(svg, size)
        .unwrap()
        .iter()
        .map(|p| p[3] > 127.)
        .collect();
    if piece.color == Color::Black {
        return (inside.clone(), inside);
    }
    // White's: the piece less itself shrunk by the outline's width.
    let shrink = |on: &[bool], across: bool| -> Vec<bool> {
        (0..size * size)
            .map(|index| {
                let (x, y) = (index % size, index / size);
                let (along, line) = if across { (x, y) } else { (y, x) };
                let low = along.saturating_sub(outline);
                let high = (along + outline).min(size - 1);
                (low..=high).all(|at| {
                    let (x, y) = if across { (at, line) } else { (line, at) };
                    on[y * size + x]
                }) && along >= outline
                    && along + outline < size
            })
            .collect()
    };
    let shrunk = shrink(&shrink(&inside, true), false);
    let ink = inside
        .iter()
        .zip(&shrunk)
        .map(|(on, filled)| *on && !filled)
        .collect();
    (ink, inside)
}

/// `board` printed as a book prints a diagram, White at the bottom: white light squares,
/// hatched dark ones, a thick frame, the files' and ranks' marks outside it, and the pieces of
/// `pieces` as figurines; on a white page.
fn printed(board: &Board, pieces: &PieceSet, print: Print) -> image::GrayImage {
    let Print {
        square, spacing, ..
    } = print;
    let margin = square;
    let side = 8 * square + 2 * margin;
    let fine = side * FINE;
    let mut ink = vec![false; fine * fine];
    let frame = (square / 12).max(2) as f32;
    let outline = ((square * FINE) as f32 * print.outline).ceil() as usize;
    let mut figurines = std::collections::HashMap::new();
    for y in 0..fine {
        for x in 0..fine {
            // Where this fine pixel's middle is, in the picture's pixels from the board's corner.
            let u = (x as f32 + 0.5) / FINE as f32 - margin as f32;
            let v = (y as f32 + 0.5) / FINE as f32 - margin as f32;
            let board_side = (8 * square) as f32;
            let on_board = (0. ..board_side).contains(&u) && (0. ..board_side).contains(&v);
            if !on_board {
                let framed = (-frame..board_side + frame).contains(&u)
                    && (-frame..board_side + frame).contains(&v);
                ink[y * fine + x] = framed;
                continue;
            }
            let (column, row) = ((u as usize) / square, (v as usize) / square);
            let at = Square::from_coords(
                shakmaty::File::new(column as u32),
                shakmaty::Rank::new(7 - row as u32),
            );
            if let Some(piece) = board.piece_at(at) {
                let size = square * FINE;
                let (drawn, whole) = figurines
                    .entry(piece)
                    .or_insert_with(|| figurine(pieces, piece, size, outline));
                let (fx, fy) = (
                    x - (margin + column * square) * FINE,
                    y - (margin + row * square) * FINE,
                );
                if whole[fy * size + fx] {
                    ink[y * fine + x] = drawn[fy * size + fx];
                    continue;
                }
            }
            if (row + column) % 2 == 1 {
                let along = if print.rising {
                    u + v
                } else {
                    u - v + board_side
                };
                ink[y * fine + x] = along % spacing < print.thickness;
            }
        }
    }
    let mut image = image::GrayImage::from_pixel(side as u32, side as u32, image::Luma([255]));
    for y in 0..side {
        for x in 0..side {
            let inked = (0..FINE * FINE)
                .filter(|k| ink[(y * FINE + k / FINE) * fine + x * FINE + k % FINE])
                .count();
            let mut grey = 255. * (1. - inked as f32 / (FINE * FINE) as f32);
            if print.one_bit {
                grey = if grey < 128. { 0. } else { 255. };
            }
            image.put_pixel(x as u32, y as u32, image::Luma([grey.round() as u8]));
        }
    }
    // The files under the frame and the ranks right of it: marks the size of a small letter.
    let (wide, high) = ((square / 4).max(3) as u32, (square / 3).max(4) as u32);
    let stroke = (square / 20).max(1) as u32;
    let mut mark = |left: u32, top: u32| {
        for y in top..top + high {
            for x in left..left + wide {
                if x < left + stroke || y < top + stroke || y + stroke >= top + high {
                    image.put_pixel(x, y, image::Luma([0]));
                }
            }
        }
    };
    let gap = (square / 4) as u32;
    let (margin, square) = (margin as u32, square as u32);
    for k in 0..8 {
        mark(
            margin + k * square + square / 2 - wide / 2,
            margin + 8 * square + gap,
        );
        mark(
            margin + 8 * square + gap,
            margin + k * square + square / 2 - high / 2,
        );
    }
    image
}

/// A random position from a random game of 4 to 70 moves, fewer if it ends.
fn random_position(rng: &mut Rng) -> Board {
    use shakmaty::Position as _;
    let mut position = shakmaty::Chess::default();
    for _ in 0..4 + rng.below(67) {
        let legal = position.legal_moves();
        let Some(chosen) = rng.pick(&legal).copied() else {
            break;
        };
        position.play_unchecked(chosen);
    }
    position.board().clone()
}

/// Printed diagrams, as books print them: hatched dark squares at several spacings and line
/// widths, a frame with the coordinates outside it and figurines no bundled set draws (White's
/// an outline filled white, Black's solid), in black and white or with grey edges, on squares of
/// 22 to 64 pixels. Every board is found. The squares read wrongly are on hatched squares and
/// mostly in black and white alone: there each line is drawn a whole number of pixels thick,
/// so the hatching, averaged, stays uneven (by a third of its tone on 4-pixel lines), and only
/// what differs more than that is read, which rounds off small parts of a piece such as a
/// queen's points. A scanned book's hatching is uneven at random instead, and reads better.
#[test]
fn printed_diagrams_are_read() {
    // Measured 2026-11-27 over these 48 pictures: 96.19% of squares, 43.8% of positions, 87% of
    // the wrong squares doubtful.
    const SQUARES: f32 = 95.;
    const POSITIONS: f32 = 20.;
    const DOUBTED: f32 = 85.;
    let sets = [set("cburnett"), set("merida")];
    #[derive(Default)]
    struct Tally {
        pictures: usize,
        found: usize,
        right: usize,
        positions: usize,
        wrong: usize,
        doubted: usize,
    }
    let tally = std::cell::RefCell::new(Tally::default());
    kchess_testkit::random::check(48, |rng: &mut Rng| {
        let square = 22 + rng.below(43);
        let one_bit = rng.chance(50);
        // Lines closer than 3.5 pixels in black and white alone are not a tone: each is one
        // pixel or two thick, and which slowly changes across the board, so the dark squares
        // of one part of it are twice as dark as another's.
        let spacing =
            (square as f32 / (6. + rng.below(50) as f32 / 10.)).max(if one_bit { 3.5 } else { 2. });
        let print = Print {
            square,
            spacing,
            thickness: (spacing * (0.3 + rng.below(30) as f32 / 100.)).max(1.),
            rising: rng.chance(70),
            outline: 1. / (16 + rng.below(11)) as f32,
            one_bit,
        };
        let board = random_position(rng);
        let pieces = rng.pick(&sets).unwrap();
        let image = printed(&board, pieces, print);
        let found = recogniser().read_image(&image::DynamicImage::ImageLuma8(image));
        let mut tally = tally.borrow_mut();
        tally.pictures += 1;
        let Ok(found) = found else {
            eprintln!("{print:?} {}: no board", pieces.name);
            return;
        };
        tally.found += 1;
        let wrong: Vec<Square> = Square::ALL
            .into_iter()
            .filter(|&at| found.board.piece_at(at) != board.piece_at(at))
            .collect();
        tally.right += 64 - wrong.len();
        tally.positions += usize::from(wrong.is_empty());
        tally.wrong += wrong.len();
        tally.doubted += wrong
            .iter()
            .filter(|at| found.doubtful.contains(at))
            .count();
        eprintln!(
            "{print:?} {}: {} of 64 {}",
            pieces.name,
            64 - wrong.len(),
            found.fen
        );
    });
    let tally = tally.into_inner();
    let squares = 100. * tally.right as f32 / (64 * tally.pictures) as f32;
    let positions = 100. * tally.positions as f32 / tally.pictures as f32;
    let doubted = 100. * tally.doubted as f32 / tally.wrong.max(1) as f32;
    eprintln!(
        "{} of {} boards found, {squares:.2}% of squares, {positions:.1}% of positions, \
         {doubted:.0}% of wrong squares doubtful",
        tally.found, tally.pictures
    );
    assert_eq!(tally.found, tally.pictures, "a board was not found");
    assert!(squares >= SQUARES, "{squares:.2}% of squares");
    assert!(positions >= POSITIONS, "{positions:.1}% of positions");
    assert!(
        doubted >= DOUBTED,
        "{doubted:.0}% of wrong squares doubtful"
    );
}

/// A way of drawing a bundled set as a set no bundled set draws.
#[derive(Clone, Copy, Debug)]
enum Variant {
    /// White's pieces cream and brown, Black's blue.
    Recoloured,
    /// Every edge a pixel further out, in the colour of the edge.
    Thickened,
    /// Softened, as a smaller drawing scaled up.
    Smoothed,
}

/// `drawn` (premultiplied RGBA, `size` square), as `variant` draws `piece`.
fn redrawn(variant: Variant, piece: Piece, size: usize, drawn: Vec<[f32; 4]>) -> Vec<[f32; 4]> {
    let near = |index: usize| {
        let (x, y) = ((index % size) as isize, (index / size) as isize);
        [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (0, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ]
        .into_iter()
        .map(move |(dx, dy)| (x + dx, y + dy))
        .filter(move |&(x, y)| (0..size as isize).contains(&x) && (0..size as isize).contains(&y))
        .map(move |(x, y)| y as usize * size + x as usize)
    };
    match variant {
        Variant::Recoloured => {
            let (dark, light) = if piece.color == Color::White {
                ([70., 40., 20.], [255., 240., 205.])
            } else {
                ([10., 20., 60.], [110., 135., 200.])
            };
            drawn
                .into_iter()
                .map(|[r, g, b, a]| {
                    if a <= 0. {
                        return [0.; 4];
                    }
                    let tone = picture::luma([r, g, b]) / a;
                    let mix = |c: usize| a / 255. * (dark[c] + (light[c] - dark[c]) * tone);
                    [mix(0), mix(1), mix(2), a]
                })
                .collect()
        }
        Variant::Thickened => (0..drawn.len())
            .map(|index| {
                near(index)
                    .map(|at| drawn[at])
                    .max_by(|a, b| a[3].total_cmp(&b[3]))
                    .unwrap_or(drawn[index])
            })
            .collect(),
        Variant::Smoothed => (0..drawn.len())
            .map(|index| {
                let (mut sum, mut count) = ([0f32; 4], 0.);
                for at in near(index) {
                    for c in 0..4 {
                        sum[c] += drawn[at][c];
                    }
                    count += 1.;
                }
                sum.map(|c| c / count)
            })
            .collect(),
    }
}

/// Sets no bundled set draws: bundled sets the recogniser does not compare with, and those
/// recoloured, thickened or smoothed, on squares of 32 to 80 pixels.
#[test]
fn unseen_sets_are_read() {
    // Measured 2026-11-27 over these 48 pictures: 96.68% of squares, 54.2% of positions, 99% of
    // the wrong squares doubtful; read square by square instead of a sprite at a time, 87.50%
    // of squares and no position.
    const SQUARES: f32 = 96.;
    const POSITIONS: f32 = 45.;
    const DOUBTED: f32 = 95.;
    let sets = [
        "chessnut",
        "fantasy",
        "pirouetti",
        "spatial",
        "celtic",
        "mpchess",
    ]
    .map(set);
    let variants = [Variant::Recoloured, Variant::Thickened, Variant::Smoothed];
    #[derive(Default)]
    struct Tally {
        pictures: usize,
        right: usize,
        positions: usize,
        wrong: usize,
        doubted: usize,
    }
    let tally = std::cell::RefCell::new(Tally::default());
    kchess_testkit::random::check(48, |rng: &mut Rng| {
        let square = 32 + rng.below(49);
        let pieces = rng.pick(&sets).unwrap();
        let variant = rng.chance(75).then(|| *rng.pick(&variants).unwrap());
        let board = random_position(rng);
        let image = picture_redrawn(
            &board,
            pieces,
            square,
            rng.chance(50),
            9,
            &|piece, drawn| match variant {
                Some(variant) => redrawn(variant, piece, square, drawn),
                None => drawn,
            },
        );
        let found = recogniser().read(&png(&image)).unwrap();
        let wrong: Vec<Square> = Square::ALL
            .into_iter()
            .filter(|&at| found.board.piece_at(at) != board.piece_at(at))
            .collect();
        let mut tally = tally.borrow_mut();
        tally.pictures += 1;
        tally.right += 64 - wrong.len();
        tally.positions += usize::from(wrong.is_empty());
        tally.wrong += wrong.len();
        tally.doubted += wrong
            .iter()
            .filter(|at| found.doubtful.contains(at))
            .count();
        eprintln!(
            "{} {variant:?} {square}: {} of 64",
            pieces.name,
            64 - wrong.len()
        );
    });
    let tally = tally.into_inner();
    let squares = 100. * tally.right as f32 / (64 * tally.pictures) as f32;
    let positions = 100. * tally.positions as f32 / tally.pictures as f32;
    let doubted = 100. * tally.doubted as f32 / tally.wrong.max(1) as f32;
    eprintln!(
        "{squares:.2}% of squares, {positions:.1}% of positions, {doubted:.0}% of wrong squares \
         doubtful"
    );
    assert!(squares >= SQUARES, "{squares:.2}% of squares");
    assert!(positions >= POSITIONS, "{positions:.1}% of positions");
    assert!(doubted >= DOUBTED, "{doubted:.0}% doubtful");
}

/// A book's page: six printed diagrams in two rows, each with a blot run into its frame, lines of
/// text above them, and a square photograph, which is no board. Each diagram is found where it was printed, in reading order,
/// and read from the area found as it reads alone; a board drawn in colour on a page is found too.
#[test]
fn every_board_on_a_page_is_found() {
    let sets = [set("cburnett"), set("merida")];
    kchess_testkit::random::check(3, |rng: &mut Rng| {
        let square = 22 + rng.below(12);
        let print = Print {
            square,
            spacing: square as f32 / 6.,
            thickness: square as f32 / 15.,
            rising: true,
            outline: 1. / 20.,
            one_bit: rng.chance(50),
        };
        let side = 8 * square + 2 * square;
        let gap = 40;
        let (columns, rows, text) = (3, 2, 120);
        let width = columns * side + (columns + 1) * gap;
        let height = text + rows * (side + gap) + side + gap;
        let mut page =
            image::GrayImage::from_pixel(width as u32, height as u32, image::Luma([255]));
        // Lines of words: small blocks of ink.
        for line in 0..4 {
            let mut x = gap;
            while x + 30 < width - gap {
                let word = 8 + rng.below(30);
                for y in gap + line * 20..gap + line * 20 + 9 {
                    for dx in 0..word.min(width - gap - x) {
                        page.put_pixel((x + dx) as u32, y as u32, image::Luma([20]));
                    }
                }
                x += word + 6;
            }
        }
        let mut printed_at = Vec::new();
        for row in 0..rows {
            for column in 0..columns {
                let board = random_position(rng);
                let diagram = printed(&board, rng.pick(&sets).unwrap(), print);
                let (x, y) = (gap + column * (side + gap), text + gap + row * (side + gap));
                image::imageops::overlay(&mut page, &diagram, x as i64, y as i64);
                // A scan's letter run into the frame: a blot under its corner.
                for blot_y in y + 9 * square..y + 9 * square + square / 2 {
                    for blot_x in x + square / 2..x + square {
                        page.put_pixel(blot_x as u32, blot_y as u32, image::Luma([0]));
                    }
                }
                // The frame's corner: the margin of a square in.
                // Read alone, as a picture of one diagram is: what the page's reading must match.
                let alone = recogniser()
                    .read_image(&image::DynamicImage::ImageLuma8(diagram.clone()))
                    .unwrap();
                printed_at.push(((x + square) as u32, (y + square) as u32, alone.board));
            }
        }
        // A photograph's grain, as square as a board.
        let photo_y = text + gap + rows * (side + gap);
        for y in photo_y..photo_y + side - gap {
            for x in gap..gap + side - gap {
                page.put_pixel(x as u32, y as u32, image::Luma([rng.below(160) as u8]));
            }
        }
        let page = image::DynamicImage::ImageLuma8(page);
        let found = find_boards(&page);
        assert_eq!(found.len(), printed_at.len(), "{found:?}");
        for (area, (x, y, board)) in found.iter().zip(&printed_at) {
            let near = |a: u32, b: u32| a.abs_diff(b) <= 2;
            assert!(
                near(area.x, *x) && near(area.y, *y),
                "{area:?} not at {x},{y}"
            );
            assert!(near(area.width, 8 * square as u32), "{area:?}");
            assert!(near(area.height, 8 * square as u32), "{area:?}");
            let grown = area.grown(0.12, page.width(), page.height());
            let read = recogniser()
                .read_image(&page.crop_imm(grown.x, grown.y, grown.width, grown.height))
                .unwrap();
            assert_eq!(&read.board, board, "the board at {area:?}");
        }
    });
    // A board drawn in colour, as an e-book draws one.
    let board = "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP1B1PPP/R2QKB1R w KQ - 0 1"
        .parse::<shakmaty::fen::Fen>()
        .unwrap()
        .into_setup()
        .board;
    let drawn = picture(&board, &set("cburnett"), 30, true, 0);
    let mut page = image::RgbaImage::from_pixel(700, 900, image::Rgba([255, 255, 255, 255]));
    image::imageops::overlay(&mut page, &drawn, 200, 300);
    let found = find_boards(&image::DynamicImage::ImageRgba8(page));
    assert_eq!(
        found,
        vec![Area {
            x: 200,
            y: 300,
            width: 240,
            height: 240
        }]
    );
}

/// Finds the boards on the pages `KCHESS_RECOGNISE_PAGES` names (separated by `:`) and reads
/// each, printing its area and position: for trying the finder on pages of books that cannot be
/// in the repository.
#[test]
#[ignore = "reads files named in KCHESS_RECOGNISE_PAGES"]
fn read_pages() {
    let files = kchess_host::env::var("KCHESS_RECOGNISE_PAGES").unwrap_or_default();
    for path in files.split(':').filter(|path| !path.is_empty()) {
        let page = picture::decode(&std::fs::read(path).unwrap()).unwrap();
        let started = std::time::Instant::now();
        let found = find_boards(&page);
        println!("{path}: {} boards in {:?}", found.len(), started.elapsed());
        for area in found {
            let grown = area.grown(0.12, page.width(), page.height());
            let crop = page.crop_imm(grown.x, grown.y, grown.width, grown.height);
            match recogniser().read_image(&crop) {
                Ok(read) => println!("  {area:?}\t{}\tdoubtful {:?}", read.fen, read.doubtful),
                Err(refusal) => println!("  {area:?}\trefused: {refusal}"),
            }
        }
    }
}
