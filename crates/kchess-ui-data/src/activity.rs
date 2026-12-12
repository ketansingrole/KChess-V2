//! Lines of Lichess activity by day: a player's activity on Players, and the Following list's
//! timeline on Following, each name in them a link to the player (`player_search::player_link`).

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{ActivityDay, ActivityItem, ActivityKind, TimelineEntry};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::locale::{self, Form};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

use kchess_ui::icon;

use crate::player_search::player_link;
use crate::theme::Palette;
use crate::widgets;

const PAST_PICTURE: Pixels = px(22.);

/// One line (`ActivityItem`) and, on a timeline, the player it is about.
pub struct ActivityRow {
    pub player: Option<String>,
    pub item: ActivityItem,
}

/// One day and its lines.
pub struct ActivityGroup {
    pub label: String,
    pub rows: Vec<ActivityRow>,
}

/// The day as people say it: today, yesterday, a weekday this week, then the date (with its year
/// when it is not this one).
fn day_label(millis: f64, today: jiff::civil::Date) -> String {
    let Some(day) = crate::dates::local(millis) else {
        return String::new();
    };
    let date = day.date();
    match today.since(date).map_or(-1, |span| span.get_days()) {
        0 => text::data::TODAY.to_string(),
        1 => text::data::YESTERDAY.to_string(),
        2..=6 => locale::format(Form::Weekday, day.datetime()),
        _ if date.year() == today.year() => locale::format(Form::MonthDay, day.datetime()),
        _ => locale::format(Form::Date, day.datetime()),
    }
}

fn today() -> jiff::civil::Date {
    jiff::ZonedDateTime::now().date()
}

/// A player's activity (`ActivityDay`s), one heading per day.
pub fn activity_groups(days: &[ActivityDay]) -> Vec<ActivityGroup> {
    let today = today();
    days.iter()
        .map(|day| ActivityGroup {
            label: day_label(day.start, today),
            rows: day
                .items
                .iter()
                .map(|item| ActivityRow {
                    player: None,
                    item: item.clone(),
                })
                .collect(),
        })
        .collect()
}

/// Timeline entries (newest first) under the day they happened.
pub fn timeline_groups(entries: &[TimelineEntry]) -> Vec<ActivityGroup> {
    timeline_groups_on(entries, today())
}

fn timeline_groups_on(entries: &[TimelineEntry], today: jiff::civil::Date) -> Vec<ActivityGroup> {
    let mut groups: Vec<ActivityGroup> = Vec::new();
    for entry in entries {
        let label = day_label(entry.date, today);
        let row = ActivityRow {
            player: Some(entry.player.clone()),
            item: entry.item.clone(),
        };
        match groups.last_mut() {
            Some(last) if last.label == label => last.rows.push(row),
            _ => groups.push(ActivityGroup {
                label,
                rows: vec![row],
            }),
        }
    }
    groups
}

fn glyph(kind: ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Games => "swords",
        ActivityKind::Puzzles => "puzzle",
        ActivityKind::Tournament => "trophy",
        ActivityKind::Follow => "user-plus",
        ActivityKind::Study => "library-big",
        ActivityKind::Team => "people-team",
        ActivityKind::Post => "message-square",
        ActivityKind::Simul => "simul",
        ActivityKind::Patron => "heart",
        ActivityKind::Stream => "radio",
        ActivityKind::Correspondence => "mail",
    }
}

/// What happened, a name in it a profile link.
fn line(id: (&'static str, usize), item: &ActivityItem, palette: &Palette) -> Div {
    let text = text::said(&item.text);
    let named = item
        .username
        .as_deref()
        .and_then(|name| text.find(name).map(|at| (name.to_string(), at)));
    let row = h_flex()
        .flex_1()
        .min_w_0()
        .gap(space::S)
        .items_start()
        .child(
            icon(glyph(item.kind))
                .size(icon_size::SMALL)
                .mt(space::XXS)
                .flex_none()
                .text_color(palette.text_muted),
        );
    match named {
        Some((name, at)) => row.child(
            h_flex()
                .flex_1()
                .min_w_0()
                .flex_wrap()
                .child(text[..at].to_string())
                .child(
                    player_link(id, name.clone(), palette.primary)
                        .text_color(palette.primary)
                        .test_support(),
                )
                .child(text[at + name.len()..].to_string()),
        ),
        None => row.child(div().flex_1().min_w_0().child(text)),
    }
}

/// The rating a line ended at and how far it moved, in columns as on the leaderboard.
fn rating(item: &ActivityItem, palette: &Palette) -> Div {
    let cells = h_flex()
        .w(px(104.))
        .flex_none()
        .justify_row_end()
        .gap(space::S)
        .font_features(widgets::tabular());
    let Some(change) = item.rating else {
        return cells;
    };
    let (before, after) = (change.before, change.after);
    let moved = after - before;
    cells.child(format!("{after}")).child(
        div()
            .w(px(36.))
            .text_align_end()
            .text_size(font::SMALL)
            .text_color(if moved > 0. {
                palette.success
            } else if moved < 0. {
                palette.error
            } else {
                palette.text_muted
            })
            .child(match moved {
                moved if moved > 0. => format!("+{moved}"),
                moved if moved < 0. => format!("{moved}"),
                _ => "±0".to_string(),
            }),
    )
}

/// A player's picture and name, a profile link.
fn player(id: ElementId, name: &str, palette: &Palette) -> Div {
    h_flex()
        .min_w_0()
        .gap(space::S)
        .child(widgets::initials(name, 22., palette))
        .child(
            div().min_w_0().child(
                player_link(id, name.to_string(), palette.primary)
                    .font_weight(FontWeight::MEDIUM)
                    .test_support(),
            ),
        )
}

/// The groups as a table: the day once in its column, on a timeline the player once a day beside
/// their lines, what happened, and the rating it moved. When `narrow`, the day heads its lines and
/// each player heads theirs, so the text keeps the width.
pub fn activity_list(
    id: &'static str,
    groups: &[ActivityGroup],
    narrow: bool,
    palette: &Palette,
) -> Div {
    let players = groups
        .iter()
        .any(|group| group.rows.iter().any(|row| row.player.is_some()));
    let mut index = 0;
    v_flex()
        .text_size(font::BODY)
        .children(groups.iter().enumerate().map(|(at, group)| {
            let day = div()
                .id(ElementId::NamedInteger(
                    format!("{id}-day").into(),
                    at as u64,
                ))
                .test_support()
                .flex_none()
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(group.label.clone());
            let mut shown: Option<&str> = None;
            let mut rows = Vec::new();
            for row in &group.rows {
                index += 1;
                // A player's lines of the day follow each other: their name heads the first.
                let first = row.player.as_deref() != shown;
                shown = row.player.as_deref();
                let name = row.player.as_deref().filter(|_| first);
                let link = ElementId::NamedInteger(format!("{id}-player").into(), index as u64);
                if narrow && let Some(name) = name {
                    rows.push(
                        player(link.clone(), name, palette)
                            .px(space::S)
                            .pt(space::XS)
                            .into_any_element(),
                    );
                }
                rows.push(
                    h_flex()
                        .id(ElementId::NamedInteger(
                            format!("{id}-row").into(),
                            index as u64,
                        ))
                        .gap(space::L)
                        .items_start()
                        .px(space::S)
                        .py(space::XS)
                        .rounded(crate::theme::radii::BOX)
                        .hover(|line| line.bg(palette.accented))
                        .when(players && !narrow, |line| {
                            line.child(
                                div()
                                    .w(px(168.))
                                    .flex_none()
                                    .min_w_0()
                                    .when_some(name, |cell, name| {
                                        cell.child(player(link, name, palette))
                                    }),
                            )
                        })
                        // Under its player's name, past the picture.
                        .when(players && narrow, |line| line.margin_start(PAST_PICTURE))
                        .child(line((id, index), &row.item, palette))
                        .child(rating(&row.item, palette))
                        .into_any_element(),
                );
            }
            let lines = v_flex().flex_1().min_w_0().gap(space::XXS).children(rows);
            let group_box = if narrow {
                v_flex()
                    .gap(space::S_NUDGE)
                    .child(day.px(space::S))
                    .child(lines)
            } else {
                h_flex()
                    .gap(space::S)
                    .items_start()
                    // On the lines' first baseline.
                    .child(day.w(px(88.)).pt(space::XS).pad_start(space::S))
                    .child(lines)
            };
            group_box
                .py(space::S)
                .when(at > 0, |day| day.border_t_1().border_color(palette.border))
        }))
}
