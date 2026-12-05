//! The arena schedule: one row per series, a bar per arena coloured by
//! kind, the hours along the top and a line for now, scrolled to now when it opens. Under it,
//! the Swiss events of the account's teams, one row each.

use gpui_kit::component::Disableable as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Speed;
use kchess_contracts::types::{TournamentStatus, TournamentSummary};

use super::{TournamentsPage, control};
use crate::assets::icon;
use crate::theme::{Palette, radii, tint};
use crate::widgets;
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;

const MINUTE: f64 = 60_000.;
/// About this much of the schedule fits across the box, so the scale follows the window.
const VISIBLE_SPAN: f64 = 3. * 60.;
const MIN_PX_PER_MINUTE: f64 = 9.;
const MAX_PX_PER_MINUTE: f64 = 14.;
const BEFORE_NOW: f64 = 60. * MINUTE;
const MIN_AHEAD: f64 = 3. * 60. * MINUTE;
const MAX_AHEAD: f64 = 8. * 60. * MINUTE;
const AXIS: f32 = 30.;
const ROW: f32 = 46.;
const ROW_GAP: f32 = 8.;

const SPEEDS: [Speed; 5] = [
    Speed::Bullet,
    Speed::Blitz,
    Speed::Rapid,
    Speed::Classical,
    Speed::UltraBullet,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Standard,
    Special,
    Capped,
    Variant,
}

const CATEGORIES: [(Category, &str, u32); 4] = [
    (Category::Standard, "Hourly & player-made", 0x3a8a30),
    (Category::Special, "Special events", 0x1a6fb8),
    (Category::Capped, "Rating-limited", 0x6152e0),
    (Category::Variant, "Variants", 0x7f5232),
];

pub fn category_of(arena: &TournamentSummary) -> Category {
    if max_rating(arena).is_some() {
        return Category::Capped;
    }
    if arena
        .perf
        .as_ref()
        .is_some_and(|perf| !perf.speed().is_some_and(|speed| SPEEDS.contains(&speed)))
    {
        return Category::Variant;
    }
    match arena.freq.as_deref() {
        Some(
            "eastern" | "daily" | "weekly" | "weekend" | "monthly" | "yearly" | "shield"
            | "marathon" | "unique",
        ) => Category::Special,
        _ => Category::Standard,
    }
}

/// Speeds first (as Lichess orders them), then rating-limited events, then variants.
fn group_of(arena: &TournamentSummary) -> u8 {
    match category_of(arena) {
        Category::Capped => 1,
        Category::Variant => 2,
        _ => 0,
    }
}

fn perf_order(arena: &TournamentSummary) -> usize {
    arena
        .perf
        .as_ref()
        .and_then(|perf| perf.speed())
        .and_then(|perf| SPEEDS.iter().position(|speed| *speed == perf))
        .unwrap_or(10)
}

fn max_rating(arena: &TournamentSummary) -> Option<f64> {
    arena
        .max_rating
        .as_ref()
        .and_then(serde_json::Number::as_f64)
}

fn start_of(arena: &TournamentSummary) -> f64 {
    arena.starts_at as f64
}

fn end_of(arena: &TournamentSummary) -> f64 {
    arena.finishes_at.map_or_else(
        || {
            let minutes = arena.minutes.as_ref().and_then(serde_json::Number::as_f64);
            start_of(arena) + minutes.unwrap_or(60.) * MINUTE
        },
        |end| end as f64,
    )
}

/// Second-level differences do not shift bars or split lanes, as on Lichess.
fn minute_of(time: f64) -> f64 {
    (time / MINUTE).floor() * MINUTE
}

fn series_of(arena: &TournamentSummary) -> String {
    format!(
        "{}:{}:{}",
        arena.perf.as_ref().map_or("", |perf| perf.as_str()),
        max_rating(arena).unwrap_or_default(),
        arena.freq.as_deref().unwrap_or_default()
    )
}

/// The times the schedule spans: an hour before now to the last arena (3 to 8 hours ahead),
/// on ten-minute marks.
pub fn range(arenas: &[TournamentSummary], now: f64) -> (f64, f64) {
    let ten = 10. * MINUTE;
    let start = ((now - BEFORE_NOW) / ten).floor() * ten;
    let latest = arenas.iter().map(end_of).fold(now + MIN_AHEAD, f64::max);
    let end = latest.min(now + MAX_AHEAD);
    (start, (end / ten).ceil() * ten)
}

/// Packs arenas into rows the way Lichess does: by group, in start order, each on the row that
/// last held the same series when it fits, otherwise on the first row with room.
pub fn rows(arenas: &[TournamentSummary], (start, end): (f64, f64)) -> Vec<Vec<TournamentSummary>> {
    let mut visible: Vec<&TournamentSummary> = arenas
        .iter()
        .filter(|arena| end_of(arena) > start && start_of(arena) < end)
        .collect();
    visible.sort_by(|a, b| {
        group_of(a)
            .cmp(&group_of(b))
            .then(
                minute_of(start_of(a))
                    .max(start)
                    .total_cmp(&minute_of(start_of(b)).max(start)),
            )
            .then(perf_order(a).cmp(&perf_order(b)))
            .then(
                max_rating(a)
                    .unwrap_or_default()
                    .total_cmp(&max_rating(b).unwrap_or_default()),
            )
    });
    struct Lane {
        group: u8,
        end: f64,
        series: String,
        items: Vec<TournamentSummary>,
    }
    let mut lanes: Vec<Lane> = Vec::new();
    for arena in visible {
        let group = group_of(arena);
        let begins = minute_of(start_of(arena)).max(start);
        let series = series_of(arena);
        let free = |lane: &&mut Lane| lane.group == group && lane.end <= begins;
        let index = lanes
            .iter_mut()
            .position(|lane| free(&lane) && lane.series == series)
            .or_else(|| lanes.iter_mut().position(|lane| free(&lane)));
        match index {
            Some(index) => {
                let lane = &mut lanes[index];
                lane.items.push(arena.clone());
                lane.end = minute_of(end_of(arena));
                lane.series = series;
            }
            None => lanes.push(Lane {
                group,
                end: minute_of(end_of(arena)),
                series,
                items: vec![arena.clone()],
            }),
        }
    }
    lanes.into_iter().map(|lane| lane.items).collect()
}

/// The colour key, beside the page's controls.
pub fn legend(palette: &Palette) -> impl IntoElement {
    h_flex()
        .id("tournaments-legend")
        .test_support()
        .flex_wrap()
        .gap(px(16.))
        .text_size(px(12.))
        .text_color(palette.text_muted)
        .children(CATEGORIES.iter().map(|(_, label, color)| {
            h_flex()
                .gap(px(8.))
                .child(div().size(px(10.)).rounded(radii::SMALL).bg(rgb(*color)))
                .child(*label)
        }))
}

fn perf_icon(arena: &TournamentSummary) -> gpui_kit::component::Icon {
    if arena.freq.as_deref() == Some("shield") {
        return icon("shield");
    }
    match &arena.perf {
        Some(perf) => crate::pages::watch::channel_icon(perf.as_str()),
        None => icon("trophy"),
    }
}

/// One event as a row that opens it: its icon, name, clock, start, and `detail` (a player's
/// rank and score, say) at the end. The Swiss list and a player's tournaments draw these.
pub(crate) fn event_row(
    id: impl Into<ElementId>,
    event: &TournamentSummary,
    detail: Option<SharedString>,
    open: impl Fn(&mut Window, &mut App) + 'static,
    palette: &Palette,
) -> AnyElement {
    let start = crate::dates::local_format(start_of(event), "%b %-d, %H:%M");
    let sub = format!(
        "{} {} · {start}",
        control(&event.clock),
        if event.rated { "Rated" } else { "Casual" }
    );
    h_flex()
        .id(id)
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(describe(event))
        .gap(px(10.))
        .px(px(8.))
        .py(px(6.))
        .rounded(radii::BOX)
        .cursor_pointer()
        .hover(|row| row.bg(palette.elevated))
        .on_click(move |_, window, cx| open(window, cx))
        .child(perf_icon(event).size(px(20.)).flex_none())
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(event.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.text_muted)
                        .truncate()
                        .child(sub),
                ),
        )
        .children(detail.map(|detail| {
            div()
                .flex_none()
                .text_size(px(13.))
                .text_color(palette.text_muted)
                .child(detail)
        }))
        .test_support()
        .into_any_element()
}

/// "Hourly Blitz Arena, 3+0 rated, 120 players, running".
fn describe(arena: &TournamentSummary) -> String {
    let state = match arena.status {
        TournamentStatus::Finished => "finished".to_string(),
        TournamentStatus::Started => "running".to_string(),
        TournamentStatus::Created => format!(
            "starts {}",
            crate::dates::local_format(start_of(arena), "%H:%M")
        ),
    };
    format!(
        "{}, {} {}, {} players, {state}{}",
        arena.name,
        control(&arena.clock),
        if arena.rated { "rated" } else { "casual" },
        arena.nb_players.as_f64().unwrap_or_default(),
        if arena.playable {
            ""
        } else {
            ", watch only in KChess"
        }
    )
}

impl TournamentsPage {
    /// The arenas the schedule shows: every one listed, or only those the account may join.
    fn shown_arenas(&self) -> Vec<TournamentSummary> {
        self.list.as_ref().map_or_else(Vec::new, |list| {
            list.arenas
                .iter()
                .filter(|arena| !self.playable_only || arena.playable)
                .cloned()
                .collect()
        })
    }

    /// The schedule's scale, in pixels a minute, for the width its box was last laid out at.
    fn per_minute(&self) -> f64 {
        let box_width = f64::from(self.schedule_area.size().width.as_f32());
        (box_width / VISIBLE_SPAN).clamp(MIN_PX_PER_MINUTE, MAX_PX_PER_MINUTE)
    }

    /// Open the schedule on now, once: when there are arenas to show and the box's width (and
    /// so the scale) is known. Called where either is learned: the list's arrival, the filter,
    /// the box's measure, an event closed back to the schedule.
    pub(super) fn open_on_now(&mut self) {
        let arenas = self.shown_arenas();
        if self.scrolled_to_now || arenas.is_empty() || self.schedule_area.size().width <= px(0.) {
            return;
        }
        self.scrolled_to_now = true;
        let now = kchess_games::now_ms() as f64;
        let (start, _) = range(&arenas, now);
        let per_minute = self.per_minute();
        let x = ((minute_of(now) - start) / MINUTE * per_minute) as f32;
        let offset = (x - 30. * per_minute as f32).max(0.);
        self.schedule.set_offset(point(px(-offset), px(0.)));
    }

    pub(super) fn schedule_view(
        &mut self,
        _: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let mut body = v_flex().gap(px(12.));
        // With nothing listed, the failure takes the list's place, with the way to ask again.
        if let (None, Some(error)) = (&self.list, self.loading.error()) {
            return self.schedule_error(error.clone(), cx, palette);
        }
        if let Some(error) = self.loading.error() {
            body = body.child(
                div()
                    .text_size(px(13.))
                    .text_color(palette.error)
                    .child(error.clone()),
            );
        }
        let Some(list) = &self.list else {
            return body
                .when(self.loading.error().is_none(), |body| {
                    body.child(widgets::loading_rows(
                        "tournaments-loading",
                        "Loading…",
                        5,
                        palette,
                    ))
                })
                .into_any_element();
        };
        let arenas = self.shown_arenas();
        let swiss = self.swiss_list(list, cx, palette);
        if arenas.is_empty() {
            return match swiss {
                Some(swiss) => body.child(swiss),
                None => body.child(widgets::hint("No arenas to show right now", palette)),
            }
            .into_any_element();
        }
        let now = kchess_games::now_ms() as f64;
        let (start, end) = range(&arenas, now);
        let per_minute = self.per_minute();
        let x = move |time: f64| ((minute_of(time) - start) / MINUTE * per_minute) as f32;
        let width = x(end);
        let lanes = rows(&arenas, (start, end));
        let account = Self::account(cx);
        let ticks = ticks((start, end), x);
        let height = AXIS + 8. + lanes.len() as f32 * (ROW + ROW_GAP) + 10.;
        // How far the schedule is scrolled: a bar that began before it keeps its name in view
        // (`.timeline-label { position: sticky; left: 10px }`).
        let scrolled = f32::from(-self.schedule.offset().x).max(0.);
        let mut index = 0usize;
        let bars: Vec<AnyElement> = lanes
            .iter()
            .enumerate()
            .flat_map(|(row, lane)| {
                lane.iter()
                    .map(|arena| {
                        index += 1;
                        let left = x(start_of(arena)).max(0.);
                        let right = x(end_of(arena).min(end));
                        let joined = self.is_joined("arena", &arena.id, account.as_deref(), cx);
                        let pinned = (scrolled - left).max(0.).min((right - left - 40.).max(0.));
                        self.schedule_bar(
                            arena,
                            (index, row),
                            (left, right, pinned),
                            joined,
                            cx,
                            palette,
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let canvas = schedule_canvas((width, height), ticks, bars, x(now), palette);
        body.child(self.schedule_box(canvas, cx, palette))
            .children(swiss)
            .into_any_element()
    }

    /// The failure in the list's place, with the way to ask again.
    fn schedule_error(
        &self,
        error: SharedString,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        widgets::card(palette)
            .id("tournaments-error")
            .test_support()
            .child(
                widgets::empty_state(icon("triangle-alert"), error, None, palette).child(
                    h_flex().justify_center().mt(px(8.)).child(
                        widgets::try_again("tournaments-try-again")
                            .loading(self.loading.busy())
                            .disabled(self.loading.busy())
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    ),
                ),
            )
            .into_any_element()
    }

    /// The schedule's sideways-scrolling box around its canvas.
    fn schedule_box(&self, canvas: Div, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let measured = self
            .schedule_area
            .probe_then(cx, |page: &mut Self, _| page.open_on_now());
        div().relative().child(measured).child(
            div()
                .id("arena-schedule")
                .track_scroll(&self.schedule)
                .overflow_x_scroll()
                // A sideways scroll here moves the schedule, not between pages.
                .on_scroll(cx.listener(|_, event: &ScrollEvent, _, cx| {
                    let delta = event.delta.pixel_delta(px(16.));
                    if delta.x.abs() > delta.y.abs() {
                        cx.stop_propagation();
                    }
                    // Redraw so the pinned names follow the scroll.
                    cx.notify();
                }))
                .rounded(radii::BOX)
                .border_1()
                .border_color(palette.border)
                .bg(palette.bg)
                .child(canvas),
        )
    }

    /// One arena's bar on the schedule, in its lane, its name kept in view while scrolled.
    fn schedule_bar(
        &self,
        arena: &TournamentSummary,
        (index, row): (usize, usize),
        (left, right, pinned): (f32, f32, f32),
        joined: bool,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let id = arena.id.clone();
        let color = CATEGORIES
            .iter()
            .find(|(category, _, _)| *category == category_of(arena))
            .map_or(0x3a8a30, |(_, _, color)| *color);
        let finished = arena.status == TournamentStatus::Finished;
        let players = arena.nb_players.as_f64().unwrap_or_default();
        let sub = format!(
            "{} {}",
            control(&arena.clock),
            if arena.rated { "Rated" } else { "Casual" }
        );
        h_flex()
            .id(("arena", index))
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(describe(arena))
            .absolute()
            .left(px(left))
            .top(px(AXIS + 8. + row as f32 * (ROW + ROW_GAP)))
            .w(px((right - left).max(1.)))
            .h(px(ROW))
            .pl(px(8. + pinned))
            .pr(px(12.))
            .gap(px(8.))
            .overflow_hidden()
            .rounded(radii::BOX)
            .border_1()
            .border_color(tint(rgb(color).into(), 40.))
            .bg(tint(
                rgb(color).into(),
                if palette.dark { 32. } else { 16. },
            ))
            .text_color(palette.highlighted)
            .when(finished, |bar| bar.opacity(0.42))
            .cursor_pointer()
            .pressable_fade(0.9)
            .tooltip({
                let text = SharedString::from(describe(arena));
                move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                }
            })
            .on_click(cx.listener(move |this, _, _, cx| this.show_event("arena", &id, cx)))
            .child(perf_icon(arena).size(px(22.)).flex_none())
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(arena.name.clone()),
                    )
                    .child(
                        h_flex()
                            .gap(px(4.))
                            .text_size(px(13.))
                            .opacity(0.9)
                            .child(div().truncate().child(sub))
                            // "· 👤 23": the count after its icon.
                            .when(players > 0., |line| {
                                line.child("·")
                                    .child(icon("user").size(px(12.)))
                                    .child(format!("{players}"))
                            })
                            .when(joined, |line| line.child(icon("check").size(px(12.)))),
                    ),
            )
            .into_any_element()
    }

    /// The Swiss events of the account's teams, soonest first; none, no card.
    fn swiss_list(
        &self,
        list: &kchess_contracts::types::TournamentList,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<Div> {
        let mut events: Vec<&TournamentSummary> = list
            .swiss
            .iter()
            .filter(|event| !self.playable_only || event.playable)
            .collect();
        if events.is_empty() {
            return None;
        }
        events.sort_by_key(|event| event.starts_at);
        let page = cx.entity().downgrade();
        Some(
            widgets::card(palette)
                .gap(px(4.))
                .child(widgets::heading("Swiss", palette))
                .children(events.into_iter().enumerate().map(|(index, event)| {
                    let id = event.id.clone();
                    let page = page.clone();
                    let detail = event.team.as_ref().map(|team| team.name.clone().into());
                    event_row(
                        ("swiss-event", index),
                        event,
                        detail,
                        move |_, cx| {
                            page.update(cx, |page, cx| page.show_event("swiss", &id, cx))
                                .ok();
                        },
                        palette,
                    )
                })),
        )
    }
}

/// The schedule's time marks every ten minutes, the hours stressed.
fn ticks((start, end): (f64, f64), x: impl Fn(f64) -> f32) -> Vec<(f32, bool, String)> {
    let mut ticks = Vec::new();
    let mut time = start;
    while time <= end {
        let local = crate::dates::local(time);
        let hour = local.as_ref().is_some_and(|local| local.minute() == 0);
        let label = local
            .map(|local| {
                if hour {
                    local.strftime("%-I:%M %p").to_string()
                } else {
                    format!(":{:02}", local.minute())
                }
            })
            .unwrap_or_default();
        ticks.push((x(time), hour, label));
        time += 10. * MINUTE;
    }
    ticks
}

/// The schedule's canvas: the time axis, the arena bars and the line at now.
fn schedule_canvas(
    (width, height): (f32, f32),
    ticks: Vec<(f32, bool, String)>,
    bars: Vec<AnyElement>,
    now: f32,
    palette: &Palette,
) -> Div {
    div()
        .relative()
        .w(px(width))
        .h(px(height))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w(px(width))
                .h(px(AXIS))
                .border_b_1()
                .border_color(palette.border)
                .children(ticks.into_iter().map(|(at, hour, label)| {
                    div()
                        .absolute()
                        .left(px(at))
                        .top_0()
                        .h(px(height))
                        .pl(px(6.))
                        .pt(px(8.))
                        .border_l_1()
                        .border_color(if hour {
                            palette.border_accented
                        } else {
                            palette.border
                        })
                        .text_size(px(12.))
                        .text_color(if hour {
                            palette.highlighted
                        } else {
                            palette.dimmed
                        })
                        .when(hour, |tick| tick.font_weight(FontWeight::MEDIUM))
                        .child(label)
                })),
        )
        .children(bars)
        .child(
            div()
                .absolute()
                .left(px(now))
                .top_0()
                .w(px(2.))
                .h(px(height))
                .bg(palette.error),
        )
}

#[cfg(test)]
mod tests {
    use super::{Category, category_of, range, rows};
    use kchess_contracts::types::TournamentSummary;
    use serde_json::{Value, json};

    /// An arena with `fields` over a plain hourly one.
    fn arena(fields: Value) -> TournamentSummary {
        let mut arena = json!({
            "id": "a", "system": "arena", "name": "Hourly", "status": "created",
            "variant": "standard", "variantName": "Standard", "rated": true,
            "clock": { "limit": 180, "increment": 0 }, "nbPlayers": 0, "startsAt": 0,
            "playable": true,
        });
        for (key, value) in fields.as_object().expect("fields") {
            arena[key] = value.clone();
        }
        serde_json::from_value(arena).expect("an arena")
    }

    const HOUR: f64 = 3_600_000.;

    #[test]
    fn arenas_are_coloured_by_kind() {
        assert_eq!(
            category_of(&arena(json!({ "perf": "blitz", "freq": "hourly" }))),
            Category::Standard
        );
        assert_eq!(
            category_of(&arena(json!({ "perf": "blitz", "freq": "weekly" }))),
            Category::Special
        );
        assert_eq!(
            category_of(&arena(json!({ "perf": "blitz", "maxRating": 1700 }))),
            Category::Capped
        );
        assert_eq!(
            category_of(&arena(json!({ "perf": "atomic" }))),
            Category::Variant
        );
    }

    #[test]
    fn a_series_keeps_its_row_and_overlaps_get_another() {
        let now = 100. * HOUR;
        let at = |id: &str, perf: &str, start: f64| {
            arena(
                json!({ "id": id, "perf": perf, "startsAt": (now + start * HOUR) as i64, "minutes": 60 }),
            )
        };
        let arenas = [
            at("b1", "blitz", 0.),
            at("u1", "bullet", 0.),
            at("b2", "blitz", 1.),
            at("v1", "atomic", 0.),
        ];
        let lanes = rows(&arenas, range(&arenas, now));
        let ids: Vec<Vec<&str>> = lanes
            .iter()
            .map(|lane| lane.iter().map(|a| a.id.as_str()).collect())
            .collect();
        // Bullet comes before blitz at the same start; the next blitz follows on blitz's row;
        // variants get rows of their own after the speeds.
        assert_eq!(ids, vec![vec!["u1"], vec!["b1", "b2"], vec!["v1"]]);
    }

    #[test]
    fn the_schedule_spans_an_hour_back_to_at_least_three_ahead() {
        let now = 100. * HOUR + 7. * 60_000.;
        let (start, end) = range(&[], now);
        assert!(start <= now - HOUR && start > now - HOUR - 10. * 60_000.);
        assert!(end >= now + 3. * HOUR);
    }
}
