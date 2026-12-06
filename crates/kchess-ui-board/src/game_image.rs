//! Pictures of a game: a PNG of one position, or an animated GIF of the
//! whole game, on the player's board and pieces with the players' names above and below.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, ImageEncoder as _, RgbaImage};
use resvg::tiny_skia::{Color as Paint, IntSize, Pixmap, PixmapPaint, Rect, Transform};
use resvg::usvg;
use shakmaty::{Board, ByColor, ByRole, Color, Piece, Position as _, Role, Square};

use crate::board::looks;

/// The bars above and below the board that carry the players' names.
const BAR: u32 = 28;
/// The longest game a GIF is made of (300 moves).
const MAX_FRAMES: usize = 600;
/// A Crazyhouse pocket piece in a name bar, and the most a count is drawn up to.
const POCKET_PIECE: u32 = BAR - 4;
const MAX_COUNT: u8 = 30;
/// The droppable roles, in Lichess's pocket order.
const POCKET_ROLES: [Role; 5] = [
    Role::Pawn,
    Role::Knight,
    Role::Bishop,
    Role::Rook,
    Role::Queen,
];

/// One position of the game: its board, the move that led to it, and a Crazyhouse game's
/// pockets.
struct Shown {
    board: Board,
    last: Option<String>,
    pockets: Option<ByColor<ByRole<u8>>>,
}

/// What to draw (`ImageOptions`).
#[derive(Clone)]
#[doc(hidden)]
pub struct ImageOptions {
    pub setup: kchess_domain::variant::Setup,
    pub moves: Vec<String>,
    pub orientation: Color,
    pub board_theme: String,
    pub piece_set: String,
    pub white: String,
    pub black: String,
    /// Board width in pixels.
    pub size: u32,
}

/// The system's fonts, read once, for the players' names.
fn fonts() -> Arc<usvg::fontdb::Database> {
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut fonts = usvg::fontdb::Database::new();
            fonts.load_system_fonts();
            Arc::new(fonts)
        })
        .clone()
}

fn escape(text: &str) -> String {
    text.chars()
        .take(48)
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// An SVG drawn `width` × `height` pixels.
fn rasterize(svg: &[u8], width: u32, height: u32) -> Result<Pixmap, String> {
    let options = usvg::Options {
        fontdb: fonts(),
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(svg, &options).map_err(|cause| cause.to_string())?;
    let mut pixmap = Pixmap::new(width, height).ok_or("The image could not be made")?;
    let scale = tree.size();
    resvg::render(
        &tree,
        Transform::from_scale(width as f32 / scale.width(), height as f32 / scale.height()),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

struct Painter {
    /// The board and the names, drawn once.
    base: Pixmap,
    pieces: HashMap<Piece, Pixmap>,
    /// Crazyhouse only: the pocket pieces, and the counts beside them, drawn once.
    pocket_pieces: HashMap<Piece, Pixmap>,
    counts: HashMap<u8, Pixmap>,
    square: u32,
    flipped: bool,
}

/// A pocket count ("2") as the name bar writes it.
fn count_image(count: u8) -> Result<Pixmap, String> {
    let font = BAR / 2;
    let width = font * 3 / 2;
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{BAR}'>\
         <text x='0' y='{}' font-family='Helvetica, Arial, sans-serif' font-weight='600' \
         font-size='{font}' fill='#e8e6e3'>{count}</text></svg>",
        BAR / 2 + font * 7 / 20,
    );
    rasterize(svg.as_bytes(), width, BAR)
}

/// The board's squares at `size` pixels: a drawn board's two colours filled square by square, or
/// a textured board's image scaled.
fn board_pixmap(surface: &looks::Surface, size: u32) -> Result<Pixmap, String> {
    let made = || "The image could not be made".to_string();
    let image = match surface {
        looks::Surface::Colors { light, dark } => {
            let mut board = Pixmap::new(size, size).ok_or_else(made)?;
            let paint = |color: u32| {
                let [_, r, g, b] = color.to_be_bytes();
                Paint::from_rgba8(r, g, b, 255)
            };
            board.fill(paint(*light));
            let square = size / 8;
            let mut fill = resvg::tiny_skia::Paint::default();
            fill.set_color(paint(*dark));
            for (column, row, _) in looks::dark_squares(gpui_kit::Corners::default()) {
                let rect = Rect::from_xywh(
                    (column * square) as f32,
                    (row * square) as f32,
                    square as f32,
                    square as f32,
                )
                .ok_or_else(made)?;
                board.fill_rect(rect, &fill, Transform::identity(), None);
            }
            return Ok(board);
        }
        looks::Surface::Image(_) => surface
            .image_path()
            .and_then(|path| crate::assets::shared(&path)),
    }
    .ok_or("No board image is available")?;
    let board = image::load_from_memory(&image)
        .map_err(|_| "An image for the export could not be loaded")?
        .resize_exact(size, size, image::imageops::FilterType::Triangle)
        .to_rgba8();
    Pixmap::from_vec(
        board.into_raw(),
        IntSize::from_wh(size, size).ok_or_else(made)?,
    )
    .ok_or_else(made)
}

fn painter(options: &ImageOptions) -> Result<Painter, String> {
    let size = (options.size / 8).max(8) * 8;
    let square = size / 8;
    let look = looks::board(&options.board_theme);
    let board = board_pixmap(&look.surface, size)?;
    let flipped = options.orientation == Color::Black;
    let (top, bottom) = if flipped {
        (&options.white, &options.black)
    } else {
        (&options.black, &options.white)
    };
    let height = size + 2 * BAR;
    let font = BAR / 2;
    let baseline = |bar_top: u32| bar_top + BAR / 2 + font * 7 / 20;
    let names = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{height}'>\
         <rect width='{size}' height='{height}' fill='#262421'/>\
         <g font-family='Helvetica, Arial, sans-serif' font-weight='600' font-size='{font}' fill='#e8e6e3'>\
         <text x='8' y='{}'>{}</text><text x='8' y='{}'>{}</text></g></svg>",
        baseline(0),
        escape(top),
        baseline(size + BAR),
        escape(bottom),
    );
    let mut base = rasterize(names.as_bytes(), size, height)?;
    base.draw_pixmap(
        0,
        BAR as i32,
        board.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    let crazyhouse = options.setup.variant == kchess_domain::variant::Variant::Crazyhouse;
    let (mut pieces, mut pocket_pieces, mut counts) =
        (HashMap::new(), HashMap::new(), HashMap::new());
    for color in Color::ALL {
        for role in shakmaty::Role::ALL {
            let piece = Piece { color, role };
            let svg = crate::assets::shared(&looks::piece_path(&options.piece_set, piece))
                .ok_or("An image for the export could not be loaded")?;
            pieces.insert(piece, rasterize(&svg, square, square)?);
            if crazyhouse && role != Role::King {
                pocket_pieces.insert(piece, rasterize(&svg, POCKET_PIECE, POCKET_PIECE)?);
            }
        }
    }
    if crazyhouse {
        for count in 2..=MAX_COUNT {
            counts.insert(count, count_image(count)?);
        }
    }
    Ok(Painter {
        base,
        pieces,
        pocket_pieces,
        counts,
        square,
        flipped,
    })
}

impl Painter {
    fn at(&self, square: Square) -> (u32, u32) {
        let (file, rank) = (u32::from(square.file()), u32::from(square.rank()));
        if self.flipped {
            ((7 - file) * self.square, rank * self.square + BAR)
        } else {
            (file * self.square, (7 - rank) * self.square + BAR)
        }
    }

    /// Each side's pocket at the right of its name bar: the pieces it holds, a count beside any
    /// it holds more than one of.
    fn draw_pockets(&self, frame: &mut Pixmap, pockets: &ByColor<ByRole<u8>>) {
        let width = frame.width();
        let mut tile_paint = resvg::tiny_skia::Paint::default();
        tile_paint.set_color(Paint::from_rgba8(0xc8, 0xc4, 0xbe, 255));
        for color in Color::ALL {
            let top = (color == Color::White) == self.flipped;
            let bar_top = if top { 0 } else { BAR + 8 * self.square };
            let y = (bar_top + (BAR - POCKET_PIECE) / 2) as i32;
            let mut x = width.saturating_sub(4) as i32;
            for role in POCKET_ROLES.into_iter().rev() {
                let held = *pockets.get(color).get(role);
                if held == 0 {
                    continue;
                }
                if let Some(count) = self.counts.get(&held.min(MAX_COUNT)) {
                    x -= count.width() as i32;
                    frame.draw_pixmap(
                        x,
                        bar_top as i32,
                        count.as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
                if let Some(image) = self.pocket_pieces.get(&Piece { color, role }) {
                    x -= POCKET_PIECE as i32;
                    // A light tile, so a black piece reads on the dark bar.
                    if let Some(tile) = Rect::from_xywh(
                        x as f32,
                        y as f32,
                        POCKET_PIECE as f32,
                        POCKET_PIECE as f32,
                    ) {
                        frame.fill_rect(tile, &tile_paint, Transform::identity(), None);
                    }
                    frame.draw_pixmap(
                        x,
                        y,
                        image.as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
                x -= 4;
            }
        }
    }

    fn draw(&self, shown: &Shown) -> Pixmap {
        let (board, last_move) = (&shown.board, shown.last.as_deref());
        let mut frame = self.base.clone();
        if let Some(pockets) = &shown.pockets {
            self.draw_pockets(&mut frame, pockets);
        }
        let squares = last_move
            .into_iter()
            .flat_map(|uci| [uci.get(0..2), uci.get(2..4)])
            .flatten()
            .filter_map(|name| name.parse::<Square>().ok());
        let mut highlight = resvg::tiny_skia::Paint::default();
        highlight.set_color(Paint::from_rgba8(155, 199, 0, 105));
        for square in squares {
            let (x, y) = self.at(square);
            if let Some(rect) =
                Rect::from_xywh(x as f32, y as f32, self.square as f32, self.square as f32)
            {
                frame.fill_rect(rect, &highlight, Transform::identity(), None);
            }
        }
        for (square, piece) in board.clone() {
            let (x, y) = self.at(square);
            if let Some(image) = self.pieces.get(&piece) {
                frame.draw_pixmap(
                    x as i32,
                    y as i32,
                    image.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
        }
        frame
    }
}

/// Each position of the game from the start, with the move that led to it; `up_to` stops after
/// that many moves. The line stops at the first illegal move.
fn positions(options: &ImageOptions, up_to: usize) -> Result<Vec<Shown>, String> {
    let mut position = options
        .setup
        .position()
        .ok_or("That game cannot be replayed")?;
    let mut list = vec![Shown {
        board: position.board().clone(),
        last: None,
        pockets: position.pockets().copied(),
    }];
    for uci in options.moves.iter().take(up_to) {
        let Some(chosen) = kchess_domain::rules::parse_uci(uci.trim())
            .and_then(|parsed| kchess_domain::rules::legal_move(&position, parsed))
        else {
            break;
        };
        position.play_unchecked(chosen);
        list.push(Shown {
            board: position.board().clone(),
            last: Some(uci.clone()),
            pockets: position.pockets().copied(),
        });
    }
    Ok(list)
}

fn rgba(frame: Pixmap) -> Result<RgbaImage, String> {
    let (width, height) = (frame.width(), frame.height());
    // The frames are opaque, so their premultiplied pixels are the plain ones.
    RgbaImage::from_raw(width, height, frame.take())
        .ok_or_else(|| "The image could not be made".into())
}

/// One line of rotated text: what it says, its size and weight, and how strongly it shows.
pub struct TextLine {
    pub text: String,
    pub size: f32,
    pub bold: bool,
    pub opacity: f32,
}

/// Lines of text, centred and turned `rotation` degrees (a multiple of 90), `scale` times their
/// size, ready to draw: GPUI cannot rotate text, so a turned clock face is shown as a picture
/// of it. A picture to draw rather than a PNG: GPUI keeps every PNG it decodes for the rest of the
/// session, and a running clock makes a new face every second. Whoever replaces one releases its
/// texture (`App::drop_image`).
pub fn rotated_text_image(
    lines: &[TextLine],
    color: &str,
    rotation: u16,
    scale: f32,
) -> Result<Arc<gpui_kit::RenderImage>, String> {
    render_image(rotated_text(lines, color, rotation, scale)?)
}

/// `pixmap` as GPUI draws a picture.
fn render_image(pixmap: Pixmap) -> Result<Arc<gpui_kit::RenderImage>, String> {
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut pixels = pixmap.take();
    // GPUI draws straight-alpha BGRA; the pixmap is premultiplied RGBA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        gpui_kit::swap_rgba_pa_to_bgra(pixel);
    }
    let buffer =
        image::RgbaImage::from_raw(width, height, pixels).ok_or("The image could not be made")?;
    Ok(Arc::new(gpui_kit::RenderImage::new(vec![Frame::new(
        buffer,
    )])))
}

fn rotated_text(
    lines: &[TextLine],
    color: &str,
    rotation: u16,
    scale: f32,
) -> Result<Pixmap, String> {
    const GAP: f32 = 12.;
    const WIDTH: f32 = 560.;
    let height: f32 = lines.iter().map(|line| line.size).sum::<f32>()
        + GAP * lines.len().saturating_sub(1) as f32;
    let sideways = rotation % 180 == 90;
    let (outer_w, outer_h) = if sideways {
        (height, WIDTH)
    } else {
        (WIDTH, height)
    };
    let mut y = 0.;
    let mut body = String::new();
    for line in lines {
        y += line.size;
        body.push_str(&format!(
            "<text x='{x}' y='{y}' font-size='{size}' font-weight='{weight}' opacity='{opacity}' text-anchor='middle'>{text}</text>",
            x = WIDTH / 2.,
            y = y - line.size * 0.18,
            size = line.size,
            weight = if line.bold { 700 } else { 500 },
            opacity = line.opacity,
            text = escape(&line.text),
        ));
        y += GAP;
    }
    // Turned about the block's centre, then moved to the middle of the (maybe swapped) canvas.
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{outer_w}' height='{outer_h}'>\
         <g font-family='-apple-system, Segoe UI, Helvetica, Arial, sans-serif' fill='{color}' \
         transform='translate({cx} {cy}) rotate({rotation}) translate({bx} {by})'>{body}</g></svg>",
        cx = outer_w / 2.,
        cy = outer_h / 2.,
        bx = -WIDTH / 2.,
        by = -height / 2.,
    );
    rasterize(
        svg.as_bytes(),
        (outer_w * scale).round() as u32,
        (outer_h * scale).round() as u32,
    )
}

/// The picture of the position after `ply` moves, as `position_png` encodes it.
#[doc(hidden)]
pub fn position_image(options: &ImageOptions, ply: usize) -> Result<RgbaImage, String> {
    let paint = painter(options)?;
    let shown = positions(options, ply)?
        .pop()
        .ok_or("That game cannot be replayed")?;
    rgba(paint.draw(&shown))
}

/// A PNG of the position after `ply` moves.
#[doc(hidden)]
pub fn position_png(options: &ImageOptions, ply: usize) -> Result<Vec<u8>, String> {
    let frame = position_image(options, ply)?;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            frame.as_raw(),
            frame.width(),
            frame.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| "The image could not be made")?;
    Ok(out)
}

/// An animated GIF of the whole game; `delay` is the time per move in hundredths of a second.
/// `progress` hears each frame drawn; setting `cancel` stops it.
pub(crate) fn game_gif(
    options: &ImageOptions,
    delay: u32,
    cancel: &AtomicBool,
    progress: impl Fn(usize, usize),
) -> Result<Vec<u8>, String> {
    let paint = painter(options)?;
    let list = positions(options, options.moves.len())?;
    if list.len() > MAX_FRAMES {
        return Err("That game is too long for a GIF (300 moves at most)".into());
    }
    let mut out = Cursor::new(Vec::new());
    {
        let mut encoder = GifEncoder::new_with_speed(&mut out, 10);
        encoder
            .set_repeat(Repeat::Infinite)
            .map_err(|_| "The image could not be made")?;
        let count = list.len();
        for (index, shown) in list.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            let hundredths = if index == 0 {
                delay * 2
            } else if index == count - 1 {
                300
            } else {
                delay
            };
            let frame = Frame::from_parts(
                rgba(paint.draw(shown))?,
                0,
                0,
                Delay::from_numer_denom_ms(hundredths * 10, 1),
            );
            encoder
                .encode_frame(frame)
                .map_err(|_| "The image could not be made")?;
            progress(index + 1, count);
        }
    }
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::{
        ImageOptions, Pixmap, Rect, TextLine, game_gif, position_png, render_image,
        rotated_text_image,
    };
    use std::sync::atomic::AtomicBool;

    /// A drawn board's export fills each square with the board's colours, the dark ones at a1 and
    /// h8, as the old image did.
    #[test]
    fn a_drawn_board_exports_its_two_colours() {
        use crate::board::looks;
        let looks::Surface::Colors { light, dark } = looks::board("brown").surface else {
            panic!("brown is drawn");
        };
        let board = super::board_pixmap(&looks::board("brown").surface, 400).unwrap();
        let at = |column: u32, row: u32| {
            let pixel = board.pixel(column * 50 + 25, row * 50 + 25).unwrap();
            u32::from_be_bytes([0, pixel.red(), pixel.green(), pixel.blue()])
        };
        for row in 0..8 {
            for column in 0..8 {
                let expected = if looks::dark_square(column, row) {
                    dark
                } else {
                    light
                };
                assert_eq!(at(column, row), expected, "{column},{row}");
            }
        }
        assert_eq!(at(0, 7), 0xb58863, "a1 is dark");
        assert!(super::board_pixmap(&looks::board("wood").surface, 400).is_ok());
    }

    #[test]
    fn a_turned_face_is_drawn_sideways_or_upside_down() {
        let lines = [TextLine {
            text: "5:00".into(),
            size: 120.,
            bold: true,
            opacity: 1.,
        }];
        let size = |rotation| {
            let image = rotated_text_image(&lines, "#000000", rotation, 1.).unwrap();
            let size = image.size(0);
            (size.width.0, size.height.0)
        };
        assert_eq!(size(180), (560, 120));
        assert_eq!(size(90), (120, 560));
    }

    /// A turned face drawn from its own image looks as its PNG did once GPUI decoded it
    /// (straight-alpha RGBA with red and blue swapped), to within rounding. Drawn from shapes in
    /// part-transparent colours rather than text, which needs the system's fonts (CI's Linux
    /// runner has none).
    #[test]
    fn a_picture_to_draw_matches_its_png() {
        use resvg::tiny_skia::{Paint as Fill, Transform};
        let mut pixmap = Pixmap::new(64, 48).unwrap();
        for (index, (r, g, b, a)) in [(34, 102, 170, 255), (200, 40, 90, 191), (255, 255, 255, 64)]
            .into_iter()
            .enumerate()
        {
            let mut fill = Fill::default();
            fill.set_color_rgba8(r, g, b, a);
            let at = index as f32 * 12.;
            let rect = Rect::from_xywh(at, at / 2., 30., 30.).unwrap();
            pixmap.fill_rect(rect, &fill, Transform::identity(), None);
        }
        let png = pixmap.encode_png().unwrap();
        let mut decoded = image::load_from_memory(&png).unwrap().into_rgba8();
        for pixel in decoded.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let drawn = render_image(pixmap).unwrap();
        let bytes = drawn.as_bytes(0).unwrap();
        assert_eq!(drawn.size(0).width.0, 64);
        assert_eq!(drawn.size(0).height.0, 48);
        let worst = bytes
            .iter()
            .zip(decoded.as_raw())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(worst <= 1, "a channel differs by {worst}");
        assert!(
            bytes.chunks(4).any(|pixel| pixel[3] > 0 && pixel[3] < 255),
            "part-transparent pixels are compared"
        );
    }

    fn game() -> ImageOptions {
        ImageOptions {
            setup: kchess_domain::variant::Setup::standard(),
            moves: ["e2e4", "e7e5", "g1f3"].map(String::from).to_vec(),
            orientation: shakmaty::Color::White,
            board_theme: "brown".into(),
            piece_set: "cburnett".into(),
            white: "You".into(),
            black: "Stockfish".into(),
            size: 360,
        }
    }

    #[test]
    fn a_png_of_the_position_shown() {
        let png = position_png(&game(), 2).unwrap();
        let image = image::load_from_memory(&png).unwrap();
        assert_eq!((image.width(), image.height()), (360, 360 + 56));
        // The names' bar is the dark background.
        assert_eq!(
            image.to_rgba8().get_pixel(300, 4).0,
            [0x26, 0x24, 0x21, 255]
        );
    }

    /// A Crazyhouse picture shows what each side holds at the right of its name bar.
    #[test]
    fn a_crazyhouse_picture_shows_the_pockets() {
        let options = ImageOptions {
            setup: kchess_domain::variant::Setup {
                variant: kchess_domain::variant::Variant::Crazyhouse,
                fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1".into(),
            },
            moves: ["e2e4", "d7d5", "e4d5", "d8d5"].map(String::from).to_vec(),
            ..game()
        };
        let bar_pixels = |ply: usize, bar_top: u32| {
            let png = position_png(&options, ply).unwrap();
            let image = image::load_from_memory(&png).unwrap().to_rgba8();
            (300..360)
                .flat_map(|x| (bar_top..bar_top + 28).map(move |y| (x, y)))
                .filter(|&(x, y)| image.get_pixel(x, y).0 != [0x26, 0x24, 0x21, 255])
                .count()
        };
        // Black's bar is on top, White's below the board; at the start both pockets are empty.
        assert_eq!(bar_pixels(0, 0), 0);
        assert_eq!(bar_pixels(0, 28 + 360), 0);
        // White took a pawn; then Black took one back.
        assert_eq!(bar_pixels(3, 0), 0);
        assert!(bar_pixels(3, 28 + 360) > 0);
        assert!(bar_pixels(4, 0) > 0);
    }

    #[test]
    fn a_gif_of_every_position() {
        let heard = std::cell::Cell::new(0);
        let gif = game_gif(&game(), 80, &AtomicBool::new(false), |done, total| {
            assert_eq!(total, 4);
            heard.set(done);
        })
        .unwrap();
        assert_eq!(&gif[..6], b"GIF89a");
        assert_eq!(heard.get(), 4);
        assert!(game_gif(&game(), 80, &AtomicBool::new(true), |_, _| {}).is_err());
    }
}
