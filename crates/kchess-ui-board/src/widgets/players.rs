//! The player line above and below a board: names, avatars, clocks and material.

use super::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::chess;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;

const CAPTURED_OVERLAP: Pixels = px(5.);

/// What the move box's row under a board takes in the board's column: the gap and its line.
pub const MOVE_BOX_ROW: Pixels = px(8. + 36.);

/// A large ticking time at `size` (the chess clock's faces, Puzzle Rush, a timed practice run):
/// tabular figures, so the numbers hold still as they tick instead of shifting with each digit's
/// width.
pub fn timer(text: impl Into<SharedString>, size: Pixels) -> Div {
    div()
        .text_size(size)
        .font_weight(FontWeight::MEDIUM)
        .line_height(relative(1.))
        .font_features(tabular())
        .child(text.into())
}

/// Which side a player plays, shown as a dot on their avatar.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    White,
    Black,
}

/// The player's icon, the side they play, and the outline while it is their turn.
pub fn avatar(glyph: Icon, side: Side, active: bool, palette: &Palette) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .size(px(30.))
        .rounded(radii::BOX)
        .bg(palette.accented)
        .text_color(palette.toned)
        .flex()
        .items_center()
        .justify_center()
        .child(glyph.size(icon_size::MEDIUM))
        .when(active, |avatar| {
            avatar.child(
                div()
                    .absolute()
                    .top(px(-2.))
                    .inset_start(px(-2.))
                    .size(px(34.))
                    .rounded(radii::BOX)
                    .border_2()
                    .border_color(palette.primary),
            )
        })
        .child(
            div()
                .absolute()
                .inset_end(px(-4.))
                .bottom(px(-4.))
                .size(px(13.))
                .rounded_full()
                .border_1()
                .border_color(palette.dimmed)
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .border_2()
                        .border_color(palette.bg)
                        .bg(match side {
                            Side::White => chess::side_white(),
                            Side::Black => chess::side_black(),
                        }),
                ),
        )
}
pub fn clock(
    side: shakmaty::Color,
    text: SharedString,
    active: bool,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let low = low_time(&text);
    let owner = match side {
        shakmaty::Color::White => text::SIDE_WHITE,
        shakmaty::Color::Black => text::SIDE_BLACK,
    };
    div()
        .id(("clock", usize::from(side == shakmaty::Color::Black)))
        .test_support()
        .role(Role::Timer)
        .aria_label(text::board::clock_2(owner, spoken_time(&text)))
        .min_w(px(72.))
        .px(space::S)
        .py(space::XS)
        .rounded(radii::BOX)
        // Centred in its 72px: a short time ("5:00") right-aligned left a gap on its left. Its
        // tabular digits keep it still as it counts down.
        .text_center()
        .text_title()
        .font_features(tabular())
        .bg(match (active, low) {
            (true, true) => palette.error,
            (true, false) => palette.primary,
            (false, _) => palette.accented,
        })
        .text_color(match (active, low) {
            (true, _) => palette.inverted,
            (false, true) => palette.error,
            (false, false) => palette.text_muted,
        })
        .child(text)
}

/// Who plays a side, what is beside them, and their clock.
pub fn player_line(
    identity: impl IntoElement,
    middle: Option<AnyElement>,
    aside: Option<AnyElement>,
) -> impl IntoElement {
    h_flex()
        .h(PLAYER_LINE)
        .flex_none()
        .gap(space::M)
        .justify_between()
        .text_label()
        .child(h_flex().min_w_0().gap(space::S).child(identity))
        .child(div().flex_1().min_w_0().children(middle))
        .children(aside)
}
/// The pieces one side has won over the other, as silhouettes in the text
/// colour, and its lead in pawns, as Lichess shows them.
pub fn material(fen: &str, white: bool, set: &str, palette: &Palette) -> Option<AnyElement> {
    let diff = kchess_domain::material::diff(fen);
    let roles = if white { diff.white } else { diff.black };
    let lead = diff.score as f64 * if white { 1. } else { -1. };
    if roles.is_empty() && lead <= 0. {
        return None;
    }
    let mut groups: Vec<(shakmaty::Role, usize)> = Vec::new();
    for role in roles {
        match groups.last_mut() {
            Some((last, count)) if *last == role => *count += 1,
            _ => groups.push((role, 1)),
        }
    }
    let set = crate::board::looks::piece_set(set).to_string();
    Some(
        h_flex()
            .flex_none()
            .gap(space::XS)
            .text_size(font::SMALL)
            .font_weight(FontWeight::MEDIUM)
            .text_color(palette.toned)
            .children(groups.into_iter().map(|(role, count)| {
                let path: SharedString = format!("pieces/{set}/b{}.svg", role.upper_char()).into();
                h_flex().children((0..count).map(move |n| {
                    svg()
                        .path(path.clone())
                        .size(px(16.))
                        .text_color(palette.toned)
                        .when(n > 0, |piece| piece.margin_start(-CAPTURED_OVERLAP))
                }))
            }))
            .when(lead > 0., |row| row.child(format!("+{lead}")))
            .into_any_element(),
    )
}

/// A piece colour, the same light or dark disc in either theme.
pub fn side_dot(color: shakmaty::Color) -> Div {
    div()
        .size(px(9.))
        .flex_none()
        .rounded_full()
        .border_1()
        .border_color(chess::side_outline())
        .bg(if color == shakmaty::Color::White {
            chess::side_white()
        } else {
            chess::side_black()
        })
}
