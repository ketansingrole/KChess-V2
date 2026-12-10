//! Badges, result rows, notifications, counts, time controls and players' initials as the app
//! writes them, and figures of one width.

use super::*;
use crate::space;
use crate::theme::font;
use crate::theme::icon_size;

pub fn action_notification(
    note: crate::notice::Notice,
    id: &'static str,
    label: &'static str,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> crate::notice::Notice {
    note.action(id, label, run)
}

pub fn format_count(count: f64) -> String {
    crate::locale::count(count.max(0.).round() as u64)
}

pub fn format_counted(count: f64, one: &str, many: &str) -> String {
    crate::locale::counted(count.max(0.).round() as u64, one, many)
}

/// A percentage, `percent` out of 100: whole, "42%", but to one decimal under 10%, "7.5%",
/// where rounding would hide a small share.
pub fn format_percent(percent: f64) -> String {
    let tenths = (percent * 10.).round() / 10.;
    if tenths < 10. && tenths.fract() != 0. {
        format!("{}%", crate::locale::decimal(tenths, 1))
    } else {
        format!("{}%", crate::locale::decimal(percent, 0))
    }
}

/// "312 MB", "1.5 GB".
pub fn format_bytes(bytes: f64) -> String {
    let units = [
        text::size_bytes,
        text::size_kilobytes,
        text::size_megabytes,
        text::size_gigabytes,
    ];
    if !bytes.is_finite() || bytes <= 0. {
        return text::size_bytes(text::Decimal::new(0., 0));
    }
    let exponent = ((bytes.ln() / 1024f64.ln()).floor() as usize).min(units.len() - 1);
    let value = bytes / 1024f64.powi(exponent as i32);
    let digits = if exponent == 0 || value >= 100. { 0 } else { 1 };
    units[exponent](text::Decimal::new(value, digits))
}

/// "just now", "5 min ago", "3 h ago", "2 days ago", else the date.
pub fn time_ago(timestamp: f64, now: f64) -> String {
    if timestamp <= 0. {
        return text::TIME_NEVER.text().into();
    }
    let seconds = ((now - timestamp) / 1000.).round().max(0.);
    if seconds < 45. {
        return text::TIME_JUST_NOW.text().into();
    }
    let minutes = (seconds / 60.).round();
    if minutes < 60. {
        return text::minutes_ago(minutes as u64);
    }
    let hours = (minutes / 60.).round();
    if hours < 24. {
        return text::hours_ago(hours as u64);
    }
    let days = (hours / 24.).round();
    if days < 31. {
        return text::days_ago(days as u64);
    }
    crate::dates::local_format(timestamp, crate::locale::Form::NumericDate)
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
        Look::Success => (
            tint(palette.success, crate::theme::Tint::Faint),
            palette.success,
            None,
        ),
        Look::Error => (
            tint(palette.error, crate::theme::Tint::Faint),
            palette.error,
            None,
        ),
        Look::Warning => (
            tint(palette.warning, crate::theme::Tint::Faint),
            palette.warning,
            None,
        ),
        Look::Primary => (
            tint(palette.primary, crate::theme::Tint::Faint),
            palette.primary,
            None,
        ),
        Look::Info => (
            tint(palette.info, crate::theme::Tint::Faint),
            palette.info,
            None,
        ),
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
    let whole = |count: f64| count.max(0.).round() as u64;
    let games = text::games_count(text::Count(whole(total)));
    let title = SharedString::from(text::result_summary(
        &label,
        games.clone(),
        whole(win),
        whole(draw),
        whole(loss),
        whole(score),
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
                        .when(total > 0., |value| {
                            value.child(caption(text::SCORE, palette))
                        }),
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
