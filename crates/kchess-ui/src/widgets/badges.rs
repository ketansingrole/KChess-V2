//! Badges, result rows, notifications, counts, time controls and players' initials as the app
//! writes them, and figures of one width.

use super::*;
use crate::space;
use crate::theme::font;
use crate::theme::icon_size;

/// A notification with one action (Undo, Open) that closes it when used.
pub fn action_notification(
    note: gpui_kit::component::notification::Notification,
    id: &'static str,
    label: &'static str,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui_kit::component::notification::Notification {
    let run = std::rc::Rc::new(run);
    note.action(move |_, _, cx| {
        let (run, note) = (run.clone(), cx.entity().downgrade());
        Button::new(id).label(label).on_click(move |_, window, cx| {
            run(window, cx);
            note.update(cx, |note, cx| note.dismiss(window, cx)).ok();
        })
    })
}

/// "100,000".
pub fn format_count(count: f64) -> String {
    let digits = (count.max(0.).round() as u64).to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// A count with its noun: "1 request", "2,048 requests".
pub fn format_counted(count: f64, one: &str, many: &str) -> String {
    let shown = format_count(count);
    format!("{shown} {}", if shown == "1" { one } else { many })
}

/// A percentage, `percent` out of 100: whole, "42%", but to one decimal under 10%, "7.5%",
/// where rounding would hide a small share.
pub fn format_percent(percent: f64) -> String {
    let tenths = (percent * 10.).round() / 10.;
    if tenths < 10. && tenths.fract() != 0. {
        format!("{tenths:.1}%")
    } else {
        format!("{}%", percent.round())
    }
}

/// "312 MB", "1.5 GB".
pub fn format_bytes(bytes: f64) -> String {
    if !bytes.is_finite() || bytes <= 0. {
        return "0 B".into();
    }
    let units = ["B", "KB", "MB", "GB"];
    let exponent = ((bytes.ln() / 1024f64.ln()).floor() as usize).min(units.len() - 1);
    let value = bytes / 1024f64.powi(exponent as i32);
    if exponent == 0 || value >= 100. {
        format!("{} {}", value.round(), units[exponent])
    } else {
        format!("{value:.1} {}", units[exponent])
    }
}

/// "just now", "5 min ago", "3 h ago", "2 days ago", else the date.
pub fn time_ago(timestamp: f64, now: f64) -> String {
    if timestamp <= 0. {
        return "never".into();
    }
    let seconds = ((now - timestamp) / 1000.).round().max(0.);
    if seconds < 45. {
        return "just now".into();
    }
    let minutes = (seconds / 60.).round();
    if minutes < 60. {
        return format!("{minutes} min ago");
    }
    let hours = (minutes / 60.).round();
    if hours < 24. {
        return format!("{hours} h ago");
    }
    let days = (hours / 24.).round();
    if days < 31. {
        return format!("{days} day{} ago", if days == 1. { "" } else { "s" });
    }
    // The numeric date, 12/30/2025.
    crate::dates::local_format(timestamp, "%-m/%-d/%Y")
}

/// How a badge is drawn: its color and fill.
#[derive(Clone, Copy)]
pub enum Look {
    Success,
    Error,
    Warning,
    Primary,
    Info,
    NeutralSoft,
    NeutralSubtle,
}

/// A short label in a soft color; callers add an icon, a width or a dot.
pub fn badge(label: impl Into<SharedString>, look: Look, palette: &Palette) -> Div {
    badge_box(look, palette).child(label.into())
}

/// A badge with its leading icon (`UBadge :icon`).
pub fn icon_badge(
    glyph: Icon,
    label: impl Into<SharedString>,
    look: Look,
    palette: &Palette,
) -> Div {
    badge_box(look, palette)
        .child(glyph.size(icon_size::SMALL))
        .child(label.into())
}

fn badge_box(look: Look, palette: &Palette) -> Div {
    let (bg, fg, ring) = match look {
        Look::Success => (tint(palette.success, 10.), palette.success, None),
        Look::Error => (tint(palette.error, 10.), palette.error, None),
        Look::Warning => (tint(palette.warning, 10.), palette.warning, None),
        Look::Primary => (tint(palette.primary, 10.), palette.primary, None),
        Look::Info => (tint(palette.info, 10.), palette.info, None),
        Look::NeutralSoft => (palette.elevated, palette.toned, None),
        Look::NeutralSubtle => (
            palette.elevated,
            palette.toned,
            Some(palette.border_accented),
        ),
    };
    h_flex()
        .flex_none()
        .gap(space::S)
        .px(space::S)
        .py(space::XS)
        .rounded(radii::BOX)
        .bg(bg)
        .text_color(fg)
        .text_size(font::SMALL)
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .when_some(ring, |badge, ring| badge.border_1().border_color(ring))
}

/// A label, the score (wins plus half the draws), the games, and a bar of won,
/// drawn and lost.
pub fn result_row(
    label: impl Into<SharedString>,
    hint: Option<String>,
    (win, draw, loss): (f64, f64, f64),
    palette: &Palette,
) -> impl IntoElement {
    let label = label.into();
    let total = win + draw + loss;
    let score = if total > 0. {
        (100. * (win + draw / 2.) / total).round()
    } else {
        0.
    };
    let games = format!(
        "{} game{}",
        format_count(total),
        if total == 1. { "" } else { "s" }
    );
    let title = SharedString::from(format!(
        "{label}: {games} · {win} won, {draw} drawn, {loss} lost · score {score}%"
    ));
    let parts = [
        (win, palette.win),
        (draw, palette.border_accented),
        (loss, palette.loss),
    ];
    v_flex()
        .gap(space::XS)
        .py(space::XS)
        .text_size(font::BODY)
        .child(
            h_flex()
                .gap(space::M)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(label.clone()))
                        .children(hint.map(|hint| {
                            div()
                                .flex_none()
                                .text_color(palette.text_muted)
                                .child(format!(" · {hint}"))
                        })),
                )
                .child(
                    // The score at the row's weight, its unit 12px and muted.
                    h_flex()
                        .gap(space::XS)
                        .items_baseline()
                        .child(if total > 0. {
                            format!("{score}%")
                        } else {
                            "–".into()
                        })
                        .when(total > 0., |value| value.child(caption("score", palette))),
                )
                .child(
                    div()
                        .w(px(88.))
                        .text_right()
                        .text_color(palette.text_muted)
                        .child(games),
                ),
        )
        .child(
            h_flex()
                .id(SharedString::from(format!("result-row-{label}")))
                .h(px(8.))
                .rounded(radii::SMALL)
                .overflow_hidden()
                .bg(palette.elevated)
                .when(total > 0., |bar| {
                    bar.tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
                })
                .children({
                    let shown: Vec<_> = parts.into_iter().filter(|(part, _)| *part > 0.).collect();
                    let count = shown.len();
                    shown
                        .into_iter()
                        .enumerate()
                        .map(move |(index, (part, color))| {
                            bar_segment(div(), (index == 0, index + 1 == count), radii::SMALL)
                                .h_full()
                                .w(relative((part / total) as f32))
                                .bg(color)
                        })
                }),
        )
}

/// Figures of one width, so clocks and move numbers hold still.
pub fn tabular() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

/// A player's first two letters in a circle `size` across, where Lichess has no picture.
pub fn initials(name: &str, size: f32, palette: &Palette) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(palette.accented)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px((size * 0.4).round()))
        .font_weight(FontWeight::MEDIUM)
        .child(name.chars().take(2).collect::<String>().to_uppercase())
}

/// A clock's minutes as a time control names them: "½" for 30 seconds, as Lichess writes it,
/// "1.5" for 90.
pub fn clock_minutes(minutes: f64) -> String {
    match minutes {
        0.25 => "¼".into(),
        0.5 => "½".into(),
        0.75 => "¾".into(),
        m if m.fract() == 0. => format!("{m:.0}"),
        m => format!("{}", (m * 100.).round() / 100.),
    }
}

/// A time control, "5+3": minutes on the clock and seconds added each move.
pub fn time_control(minutes: f64, increment: f64) -> String {
    format!("{}+{increment}", clock_minutes(minutes))
}

#[cfg(test)]
mod tests {
    use super::{format_percent, time_ago, time_control};

    #[test]
    fn percentages_are_whole_but_keep_a_decimal_under_ten() {
        assert_eq!(format_percent(87.), "87%");
        assert_eq!(format_percent(42.6), "43%");
        assert_eq!(format_percent(7.25), "7.3%");
        assert_eq!(format_percent(5.), "5%");
        assert_eq!(format_percent(9.97), "10%");
        assert_eq!(format_percent(0.), "0%");
        assert_eq!(format_percent(100.), "100%");
    }

    #[test]
    fn edits_read_as_how_long_ago() {
        let now = 1_000_000_000_000.;
        assert_eq!(time_ago(now - 10_000., now), "just now");
        assert_eq!(time_ago(now - 5. * 60_000., now), "5 min ago");
        assert_eq!(time_ago(now - 3. * 3_600_000., now), "3 h ago");
        assert_eq!(time_ago(now - 86_400_000., now), "1 day ago");
        assert_eq!(time_ago(0., now), "never");
        // Older than a month: the numeric date.
        let old = time_ago(now - 90. * 86_400_000., now);
        assert_eq!(old.matches('/').count(), 2, "{old}");
    }

    /// A 30-second clock reads the same on every page: Tournaments, Game history, the
    /// challenges, and a game against the computer.
    #[test]
    fn a_thirty_second_clock_reads_as_lichess_writes_it() {
        assert_eq!(time_control(0.5, 0.), "½+0");
        assert_eq!(time_control(0.25, 1.), "¼+1");
        assert_eq!(time_control(3., 2.), "3+2");
        assert_eq!(time_control(1.5, 0.), "1.5+0");
        assert_eq!(time_control(180., 180.), "180+180");
    }
}
