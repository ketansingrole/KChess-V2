//! The engine's evaluation as the analysis board and the broadcast board show it: the bar beside
//! the board and the lines under the score.

use kchess_ui::space;
use kchess_ui::theme::chess;
use kchess_ui::theme::font;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{EngineLine, GameResult};
use shakmaty::Color;

use crate::game::tree::{format_eval, pv_san, winning_chances};
use crate::theme::{Palette, radii, tint};
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_domain::tree::PvMove;

/// The evaluation bar's width.
pub const EVAL_BAR: Pixels = px(14.);
/// One engine line's row.
const PV_ROW: Pixels = px(34.);
/// A score chip's and a move's height: the smallest a target may be (WCAG 2.5.8).
const TARGET: Pixels = px(24.);
/// How much of a waiting row its moves' placeholder fills, row by row, so the rows still to come
/// read as lines of moves rather than one block.
const PENDING_WIDTHS: [f32; 3] = [0.62, 0.48, 0.55];

/// Play an engine line's moves up to the one at an index.
pub(crate) type PlayLine = Rc<dyn Fn(&[String], usize, &mut Window, &mut App)>;

/// A result where the engine's score goes: "1-0", "0-1" or "½-½".
pub fn result_score(result: GameResult) -> &'static str {
    match result {
        GameResult::Draw => "½-½",
        result => result.as_str(),
    }
}

pub fn eval_said(line: Option<&EngineLine>, result: Option<GameResult>) -> String {
    if let Some(result) = result {
        return format!("Game over, {}", result_score(result));
    }
    let Some(line) = line else {
        return "Waiting for the engine".into();
    };
    let score = format_eval(Some(line));
    if let Some(moves) = score.strip_prefix("#−") {
        return format!("Black mates in {moves}");
    }
    if let Some(moves) = score.strip_prefix('#') {
        return format!("White mates in {moves}");
    }
    let chances = winning_chances(Some(line));
    let leader = if chances > 0.05 {
        "White is better"
    } else if chances < -0.05 {
        "Black is better"
    } else {
        "equal"
    };
    format!("{score}, {leader}")
}

/// The evaluation bar: White's share fills from White's side of the board; stripes until there is
pub fn eval_bar(
    line: Option<&EngineLine>,
    orientation: Color,
    result: Option<GameResult>,
) -> Stateful<Div> {
    let known = line.is_some() || result.is_some();
    let white = match result {
        Some(GameResult::WhiteWins) => 1.,
        Some(GameResult::BlackWins) => 0.,
        Some(_) => 0.5,
        None => 0.5 + 0.5 * winning_chances(line),
    };
    let meter = div()
        .id("eval-bar")
        .role(Role::Meter)
        .aria_label("Evaluation")
        .aria_value(eval_said(line, result))
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .when(known, |meter| {
            meter.aria_numeric_value((f64::from(white) * 100.).round())
        })
        .w(EVAL_BAR)
        .h_full()
        .flex_none();
    let bar = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let dark = rgb(chess::EVAL_BLACK);
            window.paint_quad(fill(bounds, dark).corner_radii(radii::SMALL));
            if !known {
                // Light stripes over the dark bar.
                let step = 8.;
                let height = bounds.size.height.as_f32();
                let width = bounds.size.width.as_f32();
                let mut offset = -width;
                while offset < height {
                    let mut stripe = PathBuilder::fill();
                    // Clear of the rounded ends, which GPUI does not clip to; a bar shorter than
                    // its two ends (laid out before it has room) has none to keep clear of.
                    let end = radii::SMALL.as_f32().min(height / 2.);
                    let at = |x: f32, y: f32| {
                        point(
                            bounds.origin.x + px(x),
                            bounds.origin.y + px(y.clamp(end, height - end)),
                        )
                    };
                    stripe.move_to(at(0., offset + 4.));
                    stripe.line_to(at(0., offset + step));
                    stripe.line_to(at(width, offset + step - width));
                    stripe.line_to(at(width, offset + 4. - width));
                    stripe.close();
                    if let Ok(path) = stripe.build() {
                        window.paint_path(path, rgb(chess::EVAL_TICK));
                    }
                    offset += step;
                }
                return;
            }
            let fill_height = bounds.size.height * white;
            // Rounded at the bar's end only: square where it meets the dark part.
            let (white_part, ends) = if orientation == Color::White {
                (
                    Bounds::new(
                        point(bounds.origin.x, bounds.bottom() - fill_height),
                        size(bounds.size.width, fill_height),
                    ),
                    Corners {
                        bottom_left: radii::SMALL,
                        bottom_right: radii::SMALL,
                        ..Corners::default()
                    },
                )
            } else {
                (
                    Bounds::new(bounds.origin, size(bounds.size.width, fill_height)),
                    Corners {
                        top_left: radii::SMALL,
                        top_right: radii::SMALL,
                        ..Corners::default()
                    },
                )
            };
            window.paint_quad(fill(white_part, rgb(chess::EVAL_WHITE)).corner_radii(ends));
            let middle = Bounds::new(
                point(bounds.origin.x, bounds.center().y - px(1.)),
                size(bounds.size.width, px(2.)),
            );
            window.paint_quad(fill(middle, rgba(chess::EVAL_MIDDLE)));
        },
    )
    .size_full();
    meter.child(bar)
}

/// What the engine panel lists (`engine_lines`): the `lines` searched from `fen` in `variant`, how
/// many rows wait for lines still to come (`pending`), and, when there is nothing to search, why
/// (`ended`). A move's preview board is seen as the board beside it is (`orientation`).
pub struct EngineLines<'a> {
    pub fen: &'a str,
    pub variant: kchess_domain::variant::Variant,
    pub orientation: Color,
    pub lines: &'a [EngineLine],
    pub pending: usize,
    pub ended: Option<&'static str>,
}

/// Each line's score and its moves, a click playing the line up to the move (`on_play`), and the
/// position a move reaches under the lines while the pointer rests on it (`LinePreview`).
pub fn engine_lines(
    shown: EngineLines<'_>,
    on_play: PlayLine,
    palette: &Palette,
    figurine: crate::notation::Figurine,
) -> AnyElement {
    let EngineLines {
        fen,
        variant,
        lines,
        pending,
        ended,
        orientation,
    } = shown;
    LinesView {
        fen: fen.to_string(),
        variant,
        orientation,
        lines: lines.to_vec(),
        pending,
        ended,
        on_play,
        palette: *palette,
        figurine,
    }
    .into_any_element()
}

/// Where the moves start in a line's row: past its padding, the score chip and the gap after it.
const MOVES_X: Pixels = px(8. + 55. + 8.);

/// The move of an engine line the pointer last rested on, and the board showing the position it
/// reaches. It shows at once, under the lines, and stays as the pointer crosses from move to move
/// and over the gaps between them, the board moving on to each move rather than a tooltip closing
/// and opening again; it goes when the pointer leaves the lines.
#[derive(Default)]
struct LinePreview {
    /// The line's index, and its moves up to the one shown.
    shown: Option<(usize, Vec<String>)>,
    board: Option<Entity<crate::board::ChessBoard>>,
}

impl LinePreview {
    fn show(
        &mut self,
        line: usize,
        moves: Vec<String>,
        state: crate::board::BoardState,
        cx: &mut Context<Self>,
    ) {
        if self.shown.as_ref() == Some(&(line, moves.clone())) {
            return;
        }
        self.shown = Some((line, moves));
        match &self.board {
            Some(board) => board.update(cx, |board, cx| board.set_state(state, cx)),
            None => self.board = Some(cx.new(|_| crate::board::ChessBoard::new(state))),
        }
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        if self.shown.take().is_some() {
            cx.notify();
        }
    }
}

#[derive(IntoElement)]
struct LinesView {
    fen: String,
    variant: kchess_domain::variant::Variant,
    orientation: Color,
    lines: Vec<EngineLine>,
    pending: usize,
    ended: Option<&'static str>,
    on_play: PlayLine,
    palette: Palette,
    figurine: crate::notation::Figurine,
}

impl LinesView {
    /// Each line's row, then a placeholder for each line still to come; or why the search ended.
    fn rows(
        &self,
        previewed: Option<(usize, usize)>,
        preview: &Entity<LinePreview>,
    ) -> Vec<AnyElement> {
        let palette = &self.palette;
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(ended) = self.ended {
            rows.push(
                h_flex()
                    .h(PV_ROW * self.pending.max(1) as f32)
                    .justify_center()
                    .text_color(palette.text_muted)
                    .child(ended)
                    .into_any_element(),
            );
        } else {
            for (index, line) in self.lines.iter().enumerate() {
                rows.push(self.line_row(index, line, previewed, preview));
            }
            // A line still to come holds its place in the shape of one: a score chip and moves,
            // pulsing (still, with reduced motion), so the row does not move when the line arrives.
            for index in self.lines.len()..self.pending {
                rows.push(pending_row(index, palette));
            }
        }
        rows
    }

    /// A line: its score, which plays it, and its moves.
    fn line_row(
        &self,
        index: usize,
        line: &EngineLine,
        previewed: Option<(usize, usize)>,
        preview: &Entity<LinePreview>,
    ) -> AnyElement {
        let palette = &self.palette;
        let pv = line.pv.clone();
        let moves = pv_san(&self.fen, &pv, 12, self.variant);
        let eval_pv = pv.clone();
        h_flex()
            .h(PV_ROW)
            .gap(space::S)
            .px(space::S)
            .when(index > 0, |row| {
                row.border_t_1().border_color(palette.border)
            })
            .child(
                div()
                    .id(("pv-eval", index))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(format!("Play line {}", format_eval(Some(line))))
                    .w(px(55.))
                    .flex_none()
                    .h(TARGET)
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(space::S_NUDGE)
                    .rounded(radii::BOX)
                    .bg(palette.accented)
                    .font_weight(FontWeight::MEDIUM)
                    // The score changes as the search deepens; it holds still in its
                    // chip.
                    .font_features(crate::widgets::tabular())
                    .text_center()
                    .cursor_pointer()
                    .pressable_fill(tint(palette.primary, 24.), palette)
                    .on_click({
                        let on_play = self.on_play.clone();
                        move |_, window, cx| on_play(&eval_pv, 0, window, cx)
                    })
                    .child(format_eval(Some(line))),
            )
            .child(
                h_flex()
                    .min_w_0()
                    .overflow_hidden()
                    .children(moves.into_iter().enumerate().map(|(at, played)| {
                        self.move_chip(index, at, played, &pv, previewed, preview)
                    })),
            )
            .into_any_element()
    }

    /// One move of line `index`: pointed at, it shows the position it reaches; pressed, it plays
    /// the line to it.
    fn move_chip(
        &self,
        index: usize,
        at: usize,
        played: PvMove,
        pv: &[String],
        previewed: Option<(usize, usize)>,
        preview: &Entity<LinePreview>,
    ) -> impl IntoElement + use<> {
        let palette = &self.palette;
        let (pv, on_play) = (pv.to_vec(), self.on_play.clone());
        let fill = tint(palette.primary, 24.);
        let state = crate::board::BoardState::preview(
            &played.fen,
            self.variant,
            self.orientation,
            Some(&played.uci),
        );
        let reached = pv[..(at + 1).min(pv.len())].to_vec();
        let preview = preview.clone();
        div()
            .id(SharedString::from(format!("pv-{index}-{at}")))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(played.label.clone())
            .flex_none()
            // A 24 px target, as every button is.
            .h(TARGET)
            .min_w(TARGET)
            .flex()
            .items_center()
            .justify_center()
            .px(space::XXS)
            .rounded(radii::SMALL)
            .text_color(palette.toned)
            .cursor_pointer()
            .when(previewed == Some((index, at)), |shown| shown.bg(fill))
            .pressable_fill(fill, palette)
            .on_hover(move |&hovered, _, cx| {
                if hovered {
                    preview.update(cx, |preview, cx| {
                        preview.show(index, reached.clone(), state.clone(), cx)
                    });
                }
            })
            .on_click(move |_, window, cx| on_play(&pv, at, window, cx))
            .child(crate::notation::shown(
                &played.label,
                &self
                    .figurine
                    .as_ref()
                    .map(|figurine| figurine.in_color(palette.toned)),
            ))
    }
}

/// A line still to come, in the shape of one.
fn pending_row(index: usize, palette: &Palette) -> AnyElement {
    h_flex()
        .id(("pv-pending", index))
        .test_support()
        .role(Role::Status)
        .aria_label("Line still calculating")
        .h(PV_ROW)
        .gap(space::S)
        .px(space::S)
        .when(index > 0, |row| {
            row.border_t_1().border_color(palette.border)
        })
        .child(
            Skeleton::new()
                .w(px(55.))
                .h(px(18.))
                .flex_none()
                .rounded(radii::BOX),
        )
        .child(
            Skeleton::new()
                .secondary()
                .w(relative(PENDING_WIDTHS[index % PENDING_WIDTHS.len()]))
                .h(px(10.))
                .rounded(radii::SMALL),
        )
        .into_any_element()
}

impl RenderOnce for LinesView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (fen, variant, lines, ended) = (&self.fen, self.variant, &self.lines, self.ended);
        let palette = &self.palette;
        let preview =
            window.use_keyed_state("engine-line-preview", cx, |_, _| LinePreview::default());
        // The move previewed, while its line still starts with the moves that led to it: a
        // deeper search may have changed the line under the pointer.
        let previewed = match (&preview.read(cx).shown, ended) {
            (Some((line, moves)), None)
                if lines
                    .get(*line)
                    .is_some_and(|shown| shown.pv.starts_with(moves)) =>
            {
                Some((*line, moves.len() - 1))
            }
            _ => None,
        };
        let board = previewed.and(preview.read(cx).board.clone());
        let previewed_move = previewed.and_then(|(line, at)| {
            pv_san(fen, &lines[line].pv, 12, variant)
                .into_iter()
                .nth(at)
                .map(|played| played.label)
        });
        let rows = self.rows(previewed, &preview);
        let hide = preview.clone();
        v_flex()
            .flex_none()
            .child(
                v_flex()
                    .id("engine-lines")
                    .text_size(font::BODY)
                    .border_1()
                    .border_color(palette.border)
                    .rounded(radii::BOX)
                    .bg(palette.bg)
                    .overflow_hidden()
                    // Kept while the pointer is anywhere over the lines, gaps included.
                    .on_hover(move |&hovered, _, cx| {
                        if !hovered {
                            hide.update(cx, |preview, cx| preview.hide(cx));
                        }
                    })
                    .children(rows),
            )
            // Under the lines, in line with the moves, so it holds still from move to move.
            .children(board.zip(previewed_move).map(|(board, played)| {
                div().h_0().child(
                    deferred(
                        anchored()
                            .offset(point(MOVES_X, px(4.)))
                            .snap_to_window_with_margin(px(8.))
                            .child(
                                div()
                                    .id("pv-preview")
                                    .test_support()
                                    .aria_label(format!("Position after {played}"))
                                    .w(crate::board::PREVIEW_TIP + px(14.))
                                    .p(space::S_NUDGE)
                                    .bg(palette.elevated)
                                    .border_1()
                                    .border_color(palette.border)
                                    .rounded(radii::BOX)
                                    .shadow_md()
                                    .child(board),
                            ),
                    )
                    .with_priority(1),
                )
            }))
    }
}

/// The engine's head on every page that shows it: its switch, its name and what it is doing,
/// and the score at the row's end, where its width changing moves nothing.
pub struct EngineHead {
    pub switch: AnyElement,
    pub score: SharedString,
    /// The engine is on and its score is today's, not left over.
    pub live: bool,
    /// A search is running: a spinner before the status.
    pub busy: bool,
    pub status: SharedString,
    /// The status is a failure.
    pub failed: bool,
    /// After the status: a way to try again, say.
    pub after_status: Option<AnyElement>,
    /// At the row's end, after the score: the engine's settings.
    pub actions: Option<AnyElement>,
}

/// The spinner before the status, its place kept so the status holds still.
const SPINNER_SLOT: Pixels = px(12.);
const SPINNER_GAP: Pixels = px(4.);

pub fn engine_head(head: EngineHead, palette: &Palette) -> Div {
    h_flex()
        .gap(space::M)
        .child(head.switch)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .line_height(relative(1.25))
                .child(
                    div()
                        .text_size(font::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        // In line with the status under it, past the spinner's place.
                        .pl(SPINNER_SLOT + SPINNER_GAP)
                        .truncate()
                        .child("Stockfish"),
                )
                .child(
                    h_flex()
                        .gap(SPINNER_GAP)
                        .min_w_0()
                        .text_size(font::CAPTION)
                        .text_color(if head.failed {
                            palette.error
                        } else {
                            palette.text_muted
                        })
                        .child(
                            div()
                                .flex_none()
                                .size(SPINNER_SLOT)
                                .when(head.busy, |slot| {
                                    slot.child(crate::widgets::spinner(SPINNER_SLOT))
                                }),
                        )
                        .child(
                            div()
                                .id("engine-status")
                                .test_support()
                                .truncate()
                                .font_features(crate::widgets::tabular())
                                .child(head.status),
                        )
                        .children(head.after_status),
                ),
        )
        .child(
            div()
                .id("engine-score")
                .test_support()
                .flex_none()
                // Wide enough for "−12.45": a longer score grows into it, so the box holds still.
                .min_w(px(72.))
                .text_right()
                .text_size(font::HEADING)
                .font_weight(FontWeight::MEDIUM)
                .font_features(crate::widgets::tabular())
                .text_color(if head.live {
                    palette.text
                } else {
                    palette.dimmed
                })
                .child(head.score),
        )
        .children(head.actions)
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _, Window,
        div, px,
    };
    use shakmaty::Color;

    /// A bar shorter than its two rounded ends, as a panel laid out before it has room draws it.
    struct Short;

    impl Render for Short {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(10.))
                .h(px(4.))
                .child(super::eval_bar(None, Color::White, None).size_full())
        }
    }

    /// The stripes kept clear of ends that overlapped: `clamp` was asked for a floor above its
    /// ceiling and panicked, which took down a broadcast's engine panel as it opened.
    #[gpui_kit::test]
    fn a_bar_shorter_than_its_ends_draws_its_stripes(cx: &mut gpui_kit::TestAppContext) {
        let window = cx.add_window(|_, _| Short);
        cx.update_window(window.into(), |_, window, cx| window.render_frame(cx))
            .expect("the window");
    }

    #[test]
    fn the_bar_says_its_score_and_whom_it_favours() {
        use kchess_contracts::types::{EngineLine, GameResult};
        let line = |cp: Option<f64>, mate: Option<f64>| EngineLine {
            rank: 1,
            depth: 20.,
            cp,
            mate,
            pv: Vec::new(),
        };
        let said = |line: &EngineLine| super::eval_said(Some(line), None);
        assert_eq!(said(&line(Some(40.), None)), "+0.4, White is better");
        assert_eq!(said(&line(Some(-150.), None)), "−1.5, Black is better");
        assert_eq!(said(&line(Some(0.), None)), "0.0, equal");
        assert_eq!(said(&line(None, Some(3.))), "White mates in 3");
        assert_eq!(said(&line(None, Some(-2.))), "Black mates in 2");
        assert_eq!(super::eval_said(None, None), "Waiting for the engine");
        assert_eq!(
            super::eval_said(None, Some(GameResult::Draw)),
            "Game over, ½-½"
        );
    }
}
