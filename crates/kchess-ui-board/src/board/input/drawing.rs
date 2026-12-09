//! Arrows and circles the player draws with the right button (or Shift), and where they snap.

use super::*;
use kchess_domain::trainer::analysis_tree::Shape;

/// A shape the player drew with the right button: an arrow, or a circle where `from == to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub from: Square,
    pub to: Square,
    pub brush: &'static str,
}

const BRUSHES: [(char, &str); 4] = [('G', "green"), ('R', "red"), ('B', "blue"), ('Y', "yellow")];

impl Drawn {
    pub fn of_shape(shape: &Shape) -> Option<Drawn> {
        let square = |name: &str| Square::from_ascii(name.as_bytes()).ok();
        let brush = BRUSHES.iter().find(|(c, _)| *c == shape.brush)?.1;
        Some(Drawn {
            from: square(&shape.from)?,
            to: square(&shape.to)?,
            brush,
        })
    }

    pub fn shape(&self) -> Shape {
        let brush = BRUSHES
            .iter()
            .find(|(_, b)| *b == self.brush)
            .map_or('G', |(c, _)| *c);
        Shape {
            from: self.from.to_string(),
            to: self.to.to_string(),
            brush,
        }
    }
}

/// A drawing under way: where it started, its brush, the square it ends on so far, and whether
/// that square snaps to the nearest one on a queen or knight line from the start, as Lichess's
/// does until the pointer leaves the board.
#[derive(Clone, Copy, Debug)]
pub(in crate::board) struct Drawing {
    pub(in crate::board) from: Square,
    pub(in crate::board) brush: &'static str,
    pub(in crate::board) to: Option<Square>,
    snap: bool,
}

/// The square on a queen or knight line from `from` (or `from` itself) whose centre is nearest
/// `point`, in board cells from the top left (Chessground's `getSnappedKeyAtDomPos`).
fn snapped(from: (f32, f32), point: (f32, f32)) -> (i32, i32) {
    let (fx, fy) = (from.0 as i32, from.1 as i32);
    let mut best = ((fx, fy), f32::MAX);
    for x in 0..8 {
        for y in 0..8 {
            let (dx, dy) = ((x - fx).abs(), (y - fy).abs());
            let line = dx == 0 || dy == 0 || dx == dy;
            let knight = (dx == 1 && dy == 2) || (dx == 2 && dy == 1);
            if !(line || knight) {
                continue;
            }
            let (cx, cy) = (x as f32 + 0.5 - point.0, y as f32 + 0.5 - point.1);
            let distance = cx * cx + cy * cy;
            if distance < best.1 {
                best = ((x, y), distance);
            }
        }
    }
    best.0
}

/// Chessground's brush for a drawing (`eventBrush`): with the right button Shift or Ctrl red, Alt
/// or ⌘ blue, both yellow, else green; a Shift-drag of the left button draws green, or blue with
/// Alt or ⌘.
fn drawing_brush(modifiers: &Modifiers, right: bool) -> &'static str {
    let a = (modifiers.shift || modifiers.control) && right;
    let b = modifiers.alt || modifiers.platform;
    ["green", "red", "blue", "yellow"][usize::from(a) + 2 * usize::from(b)]
}

/// Draw `shape`: the same shape again takes it off, the same squares in another brush recolour
/// it.
fn toggle_shape(shapes: &mut Vec<Drawn>, shape: Drawn) {
    match shapes
        .iter()
        .position(|s| s.from == shape.from && s.to == shape.to)
    {
        Some(index) if shapes[index].brush == shape.brush => {
            shapes.remove(index);
        }
        Some(index) => shapes[index] = shape,
        None => shapes.push(shape),
    }
}

impl ChessBoard {
    pub(in crate::board) fn drew(&mut self, cx: &mut Context<Self>) {
        if self.given.drawn.is_some() {
            cx.emit(BoardEvent::Drew(self.drawn.clone()));
        }
    }

    /// A right press: it ends a drag or a drawing under way, or starts a drawing.
    pub(in crate::board) fn right_press(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if self.state.preview || self.cancel_gesture(cx) {
            return;
        }
        self.start_drawing(event, true, cx);
    }

    /// Start a drawing on a square (the right button, or Shift with the left). As on Lichess it
    /// takes back a queued premove and lets go of the piece picked (`cancelMove`); with Ctrl it
    /// only lets go of the piece.
    pub(super) fn start_drawing(
        &mut self,
        event: &MouseDownEvent,
        right: bool,
        cx: &mut Context<Self>,
    ) {
        if self.state.preview || self.state.edit.is_some() {
            return;
        }
        if !event.modifiers.control {
            self.clear_queue();
        }
        self.selected = None;
        self.selected_drop = None;
        if let Some(square) = self.square_at(event.position) {
            self.drawing = Some(Drawing {
                from: square,
                brush: drawing_brush(&event.modifiers, right),
                to: Some(square),
                snap: true,
            });
        }
        cx.notify();
    }

    pub(in crate::board) fn draw_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(mut drawing) = self.drawing else {
            return;
        };
        let under = self.square_at(position);
        if under.is_none() {
            drawing.snap = false;
        }
        let to = if drawing.snap {
            let side = self.square_size();
            let origin = self.bounds.get().origin;
            let (column, row) = self.cell(drawing.from);
            let point = (
                (position.x - origin.x) / side,
                (position.y - origin.y) / side,
            );
            let (x, y) = snapped((column as f32, row as f32), point);
            self.square_at(gpui_kit::point(
                origin.x + side * (x as f32 + 0.5),
                origin.y + side * (y as f32 + 0.5),
            ))
        } else {
            under
        };
        let changed = to != drawing.to;
        drawing.to = to;
        self.drawing = Some(drawing);
        if changed {
            cx.notify();
        }
    }

    /// Letting go draws the arrow (or the circle, on the same square) to the square it reached,
    /// or takes it off.
    pub(in crate::board) fn finish_drawing(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.draw_to(position, cx);
        let Some(Drawing {
            from, brush, to, ..
        }) = self.drawing.take()
        else {
            return;
        };
        if let Some(to) = to {
            toggle_shape(&mut self.drawn, Drawn { from, to, brush });
            self.drew(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod drawing_tests {
    use super::{Drawn, drawing_brush, toggle_shape};
    use gpui_kit::Modifiers;
    use shakmaty::Square;

    /// Space presses the board's square, unless the voice holds it for push to talk: then the
    /// board leaves it alone.
    #[gpui_kit::test]
    fn space_is_the_boards_unless_the_voice_holds_it(cx: &mut gpui_kit::TestAppContext) {
        use std::cell::Cell;
        use std::rc::Rc;

        cx.update(|cx| {
            gpui_kit::init(cx);
            kchess_ui_app::settings::init_for_tests(cx);
            let colors = kchess_ui::theme::colors("kchess", &[], false);
            cx.set_global(kchess_ui::theme::Palette::of(&colors, false));
        });
        let window = cx.add_window(|_, _| {
            let mut state = super::BoardState::shown(
                "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
                kchess_domain::variant::Variant::Standard,
                shakmaty::Color::White,
                None,
            );
            state.movable = Some(shakmaty::Color::White);
            super::ChessBoard::new(state)
        });
        let selected = Rc::new(Cell::new(0));
        let board = window.root(cx).unwrap();
        let _subscription = cx.update(|cx| {
            let selected = selected.clone();
            cx.subscribe(&board, move |_, event, _| {
                if matches!(event, super::BoardEvent::Select(_)) {
                    selected.set(selected.get() + 1);
                }
            })
        });
        window
            .update(cx, |board, window, cx| {
                let focus = board.focus_handle(cx);
                window.focus(&focus, cx);
            })
            .unwrap();
        let press = |cx: &mut gpui_kit::TestAppContext| {
            cx.run_until_parked();
            cx.simulate_keystrokes(window.into(), "space");
            cx.run_until_parked();
        };
        press(cx);
        assert_eq!(selected.get(), 1, "the board takes Space");
        cx.update(|cx| cx.set_global(crate::SpaceTalks(|_| true)));
        press(cx);
        assert_eq!(selected.get(), 1, "the voice holds Space");
        cx.update(|cx| cx.set_global(crate::SpaceTalks(|_| false)));
        press(cx);
        assert_eq!(selected.get(), 2, "the voice let go of Space");
    }

    #[test]
    fn modifiers_pick_chessgrounds_brushes() {
        let none = Modifiers::default();
        let shift = Modifiers {
            shift: true,
            ..Modifiers::default()
        };
        let alt = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        let both = Modifiers {
            shift: true,
            alt: true,
            ..Modifiers::default()
        };
        for (modifiers, right, brush) in [
            (&none, true, "green"),
            (&shift, true, "red"),
            (&alt, true, "blue"),
            (&both, true, "yellow"),
            // A Shift-drag of the left button draws, but never in red.
            (&shift, false, "green"),
            (&both, false, "blue"),
        ] {
            assert_eq!(
                drawing_brush(modifiers, right),
                brush,
                "{modifiers:?} {right}"
            );
        }
    }

    #[test]
    fn drawing_again_takes_off_or_recolours() {
        let arrow = |brush| Drawn {
            from: Square::E2,
            to: Square::E4,
            brush,
        };
        let mut shapes = Vec::new();
        toggle_shape(&mut shapes, arrow("green"));
        assert_eq!(shapes, [arrow("green")]);
        toggle_shape(&mut shapes, arrow("red"));
        assert_eq!(shapes, [arrow("red")]);
        toggle_shape(&mut shapes, arrow("red"));
        assert!(shapes.is_empty());
    }
}
