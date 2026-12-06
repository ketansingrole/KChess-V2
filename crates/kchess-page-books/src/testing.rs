//! Chess books as a PDF writer writes them, each page drawing its diagrams as pictures: what the
//! page's tests here and the app's end-to-end tests (`apps/gpui/src/e2e/books.rs`) open.

#![allow(
    clippy::expect_used,
    reason = "test support: a picture the tests could not draw fails them"
)]

/// The export's picture of `fen` with cburnett pieces on the brown board: a book's diagram.
fn diagram(fen: &str) -> image::RgbImage {
    let options = kchess_ui_board::game_image::ImageOptions {
        setup: kchess_domain::variant::Setup::standard_at(fen),
        moves: Vec::new(),
        orientation: shakmaty::Color::White,
        board_theme: "brown".into(),
        piece_set: "cburnett".into(),
        white: String::new(),
        black: String::new(),
        size: 400,
    };
    let png = kchess_ui_board::game_image::position_png(&options, 0).expect("the picture");
    image::load_from_memory(&png).expect("a PNG").to_rgb8()
}

/// A PDF of `pages`, each 600 by 500 points with its diagrams (FEN) side by side, as a PDF writer
/// writes one: the pictures as images, each page drawing its own.
pub fn book(pages: &[&[&str]]) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = vec![b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(), Vec::new()];
    let mut kids = Vec::new();
    for diagrams in pages {
        let mut names = Vec::new();
        let mut drawing = String::new();
        for (k, fen) in diagrams.iter().enumerate() {
            let picture = diagram(fen);
            let mut image = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB \
                 /BitsPerComponent 8 /Length {} >>\nstream\n",
                picture.width(),
                picture.height(),
                picture.as_raw().len()
            )
            .into_bytes();
            image.extend_from_slice(picture.as_raw());
            image.extend_from_slice(b"\nendstream");
            objects.push(image);
            names.push(format!("/Im{k} {} 0 R", objects.len()));
            // 250 points wide, as tall as its own shape makes it: the export's picture has the
            // players' bars above and below the board.
            let height = 250 * picture.height() / picture.width();
            drawing.push_str(&format!(
                "q 250 0 0 {height} {} 100 cm /Im{k} Do Q\n",
                25 + 300 * k
            ));
        }
        objects.push(
            format!(
                "<< /Length {} >>\nstream\n{drawing}\nendstream",
                drawing.len()
            )
            .into_bytes(),
        );
        let contents = objects.len();
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 500] /Contents {contents} 0 R \
                 /Resources << /XObject << {} >> >> >>",
                names.join(" ")
            )
            .into_bytes(),
        );
        kids.push(format!("{} 0 R", objects.len()));
    }
    objects[1] = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        kids.len()
    )
    .into_bytes();
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (k, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", k + 1).bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

/// Diagrams for the tests' books: an Italian with mate on f7, a king and pawn ending, and a back
/// rank mate.
pub const ITALIAN: &str = "r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 0 1";
pub const ENDING: &str = "8/5k2/8/3K4/8/8/4P3/8 w - - 0 1";
pub const BACK_RANK: &str = "6k1/5ppp/8/8/8/8/5PPP/3R2K1 w - - 0 1";
