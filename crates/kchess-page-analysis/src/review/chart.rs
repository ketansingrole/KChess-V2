//! The evaluation chart: White's winning chances over the game, with the review's labels.

use kchess_contracts::types::Judgment;
use kchess_ui::text;
use kchess_ui::theme::chess;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::*;

use crate::AnalysisPage;
use crate::theme::{Palette, judgment_color, radii};

/// The game's evaluation over time, Lichess-style. White's winning chances fill
/// from the bottom, the review's labels sit on the curve, and a click goes to that move.
pub(crate) fn eval_chart(
    points: Vec<Option<f64>>,
    judgments: Vec<Option<Judgment>>,
    current: Option<usize>,
    page: WeakEntity<AnalysisPage>,
    palette: &Palette,
) -> impl IntoElement {
    let (primary, dark) = (palette.primary, palette.dark);
    let count = points.len();
    let summary = summary(&judgments);
    let bounds_cell = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
    let measured = bounds_cell.clone();
    div()
        .id("eval-chart")
        .test_support()
        .role(Role::Image)
        .aria_label(text::analysis::EVALUATION_CHART)
        .aria_description(summary)
        .w_full()
        .h(px(64.))
        .rounded(radii::BOX)
        .overflow_hidden()
        .cursor_pointer()
        .on_click(move |event, _, cx| {
            let bounds = bounds_cell.get();
            let width = bounds.size.width.as_f32();
            if width <= 0. || count < 2 {
                return;
            }
            let ratio = ((event.position().x - bounds.origin.x).as_f32() / width).clamp(0., 1.);
            let ply = (ratio * (count - 1) as f32).round() as usize;
            page.update(cx, |page, cx| page.go_to_ply(ply, cx)).ok();
        })
        .child(
            canvas(
                move |bounds, _, _| measured.set(bounds),
                move |bounds, (), window, _| {
                    paint_eval_chart(bounds, window, &points, &judgments, current, primary, dark);
                },
            )
            .size_full(),
        )
}

/// Paints the evaluation chart: White's area, the middle line, the current move and the
/// review's labels.
fn paint_eval_chart(
    bounds: Bounds<Pixels>,
    window: &mut Window,
    points: &[Option<f64>],
    judgments: &[Option<Judgment>],
    current: Option<usize>,
    primary: Hsla,
    dark: bool,
) {
    let count = points.len();
    // GPUI clips the canvas to a rectangle, so the chart rounds its own corners.
    let corner = radii::BOX;
    window.paint_quad(fill(bounds, chess::eval_black()).corner_radii(corner));
    if count < 2 {
        return;
    }
    let (width, height) = (bounds.size.width.as_f32(), bounds.size.height.as_f32());
    // Kept off the edges so a dot for a won position stays whole.
    let pad = 4.;
    let x = |index: usize| bounds.origin.x + px(width * index as f32 / (count - 1) as f32);
    let y = |chances: f64| {
        bounds.origin.y + px(pad + ((1. - chances as f32) / 2.) * (height - 2. * pad))
    };
    paint_white_area(window, bounds, points, &x, &y);
    let middle = bounds.origin.y + px(height / 2.);
    window.paint_quad(fill(
        Bounds::new(
            point(bounds.origin.x, middle),
            size(bounds.size.width, px(1.)),
        ),
        chess::eval_middle(),
    ));
    if let Some(current) = current {
        // Within a corner's reach of a side, the line stops at the rounded edge.
        let near = (x(current) - bounds.origin.x)
            .min(bounds.right() - x(current))
            .max(px(0.));
        let inset = if near < corner {
            let (r, d) = (corner.as_f32(), (corner - near).as_f32());
            px(r - (r * r - d * d).max(0.).sqrt())
        } else {
            px(0.)
        };
        window.paint_quad(fill(
            Bounds::new(
                point(x(current) - px(1.), bounds.origin.y + inset),
                size(px(2.), bounds.size.height - inset * 2.),
            ),
            primary,
        ));
    }
    for (move_index, judgment) in judgments.iter().enumerate() {
        let (Some(judgment), Some(Some(chances))) = (judgment, points.get(move_index + 1)) else {
            continue;
        };
        let center = point(x(move_index + 1), y(*chances));
        paint_judgment(window, center, *judgment, dark);
    }
}

fn paint_judgment(window: &mut Window, center: Point<Pixels>, judgment: Judgment, dark: bool) {
    let color = judgment_color(judgment.as_str(), dark);
    let ring = chess::eval_black();
    match judgment {
        Judgment::Blunder => {
            for (reach, color) in [(px(5.6), ring), (px(4.3), color)] {
                let mut shape = PathBuilder::fill();
                shape.move_to(point(center.x, center.y - reach));
                shape.line_to(point(center.x + reach, center.y + reach * 0.8));
                shape.line_to(point(center.x - reach, center.y + reach * 0.8));
                shape.close();
                if let Ok(path) = shape.build() {
                    window.paint_path(path, color);
                }
            }
        }
        Judgment::Inaccuracy | Judgment::Mistake => {
            let radius = px(3.2);
            let corners = if judgment == Judgment::Inaccuracy {
                radius
            } else {
                px(0.)
            };
            window.paint_quad(
                fill(
                    Bounds::new(
                        point(center.x - radius, center.y - radius),
                        size(radius * 2., radius * 2.),
                    ),
                    color,
                )
                .corner_radii(corners)
                .border_widths(px(1.))
                .border_color(ring),
            );
        }
    }
}

fn summary(judgments: &[Option<Judgment>]) -> String {
    let count = |kind: Judgment| judgments.iter().flatten().filter(|j| **j == kind).count();
    let counted = |kind: Judgment, one: &str, many: &str| match count(kind) {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    };
    format!(
        "{}, {}, {}",
        counted(Judgment::Inaccuracy, "inaccuracy", "inaccuracies"),
        counted(Judgment::Mistake, "mistake", "mistakes"),
        counted(Judgment::Blunder, "blunder", "blunders"),
    )
}

/// White's area of the evaluation chart, one shape per run of known positions.
fn paint_white_area(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    points: &[Option<f64>],
    x: &dyn Fn(usize) -> Pixels,
    y: &dyn Fn(f64) -> Pixels,
) {
    let count = points.len();
    let corner = radii::BOX;
    let mut index = 0;
    while index < count {
        if points[index].is_none() {
            index += 1;
            continue;
        }
        let start = index;
        while index < count && points[index].is_some() {
            index += 1;
        }
        if index - start < 2 {
            continue;
        }
        let mut area = PathBuilder::fill();
        let bottom = bounds.bottom();
        if start == 0 {
            let left = bounds.origin.x;
            area.move_to(point(left + corner, bottom));
            area.curve_to(point(left, bottom - corner), point(left, bottom));
        } else {
            area.move_to(point(x(start), bottom));
        }
        for (at, chances) in points.iter().enumerate().take(index).skip(start) {
            area.line_to(point(x(at), y(chances.unwrap_or(0.))));
        }
        if index == count {
            let right = bounds.right();
            area.line_to(point(right, bottom - corner));
            area.curve_to(point(right - corner, bottom), point(right, bottom));
        } else {
            area.line_to(point(x(index - 1), bottom));
        }
        area.close();
        if let Ok(path) = area.build() {
            window.paint_path(path, chess::eval_white());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Judgment, summary};

    #[test]
    fn the_chart_counts_its_labels() {
        let judgments = [
            None,
            Some(Judgment::Blunder),
            Some(Judgment::Inaccuracy),
            Some(Judgment::Inaccuracy),
            None,
        ];
        assert_eq!(summary(&judgments), "2 inaccuracies, 0 mistakes, 1 blunder");
    }
}
