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
