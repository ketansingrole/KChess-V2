//! A Lichess tournament as the pages list it: its clock, its kind's icon, and a row that opens it
//! (Tournaments' Swiss events, a player's tournaments on Players, a team's events on Teams).

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;
use kchess_contracts::types::{TournamentClock, TournamentStatus, TournamentSummary};
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

use crate::widgets::{self, KeyboardFocus as _};
use kchess_ui::theme::{Palette, radii};

/// "3+2", "½+0": an event's clock.
pub fn control(clock: &TournamentClock) -> String {
    widgets::time_control(
        clock.limit.as_f64().unwrap_or_default() / 60.,
        clock.increment.as_f64().unwrap_or_default(),
    )
}

/// The icon of a Lichess speed or variant by its key ("blitz", "chess960"), and of a TV channel
/// ("best", "bot", "computer").
pub fn channel_icon(key: &str) -> Icon {
    match key {
        "best" => icon("crown"),
        "bullet" => icon("zap"),
        "blitz" => icon("flame"),
        "rapid" => icon("rabbit"),
        "classical" => icon("turtle"),
        "ultraBullet" => icon("rocket"),
        "chess960" => icon("dices"),
        "kingOfTheHill" => icon("mountain"),
        "threeCheck" => icon("layers"),
        "antichess" => icon("shield-off"),
        "atomic" => icon("atom"),
        "horde" => icon("layout-grid"),
        "racingKings" => icon("flag"),
        "crazyhouse" => icon("house"),
        "bot" => icon("bot"),
        "computer" => icon("cpu"),
        _ => icon("tv"),
    }
}

/// An event's icon: a shield for a shield arena, else its speed's or variant's.
pub fn perf_icon(event: &TournamentSummary) -> Icon {
    if event.freq.as_deref() == Some("shield") {
        return icon("shield");
    }
    match &event.perf {
        Some(perf) => channel_icon(perf.as_str()),
        None => icon("trophy"),
    }
}

/// "Hourly Blitz Arena, 3+0 rated, 120 players, running".
pub fn describe(event: &TournamentSummary) -> String {
    let state = match event.status {
        TournamentStatus::Finished => text::data::EVENT_FINISHED.to_string(),
        TournamentStatus::Started => text::data::EVENT_RUNNING.to_string(),
        TournamentStatus::Created => text::data::starts(kchess_ui::dates::local_format(
            event.starts_at as f64,
            kchess_ui::locale::Form::Time,
        )),
    };
    let control = control(&event.clock);
    let mode = if event.rated {
        text::data::RATED_LOWER
    } else {
        text::data::CASUAL_LOWER
    };
    let players = text::Count::of(event.nb_players.as_f64().unwrap_or_default());
    if event.playable {
        text::data::event_summary(&event.name, &control, mode, players, &state)
    } else {
        text::data::event_summary_watch_only(&event.name, &control, mode, players, &state)
    }
}

/// One event as a row that opens it: its icon, name, clock, start, and `detail` (a player's
/// rank and score, say) at the end.
pub fn event_row(
    id: impl Into<ElementId>,
    event: &TournamentSummary,
    detail: Option<SharedString>,
    open: impl Fn(&mut Window, &mut App) + 'static,
    palette: &Palette,
) -> AnyElement {
    let start =
        kchess_ui::dates::local_format(event.starts_at as f64, kchess_ui::locale::Form::DayTime);
    let sub = format!(
        "{} {} · {start}",
        control(&event.clock),
        if event.rated {
            text::data::RATED
        } else {
            text::data::CASUAL
        }
    );
    h_flex()
        .id(id)
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(describe(event))
        .gap(space::M_NUDGE)
        .px(space::S)
        .py(space::S_NUDGE)
        .rounded(radii::BOX)
        .cursor_pointer()
        .hover(|row| row.bg(palette.elevated))
        .on_click(move |_, window, cx| open(window, cx))
        .child(perf_icon(event).size(icon_size::LARGE).flex_none())
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(font::LARGE)
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(event.name.clone()),
                )
                .child(
                    div()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .truncate()
                        .child(sub),
                ),
        )
        .children(detail.map(|detail| {
            div()
                .flex_none()
                .text_size(font::BODY)
                .text_color(palette.text_muted)
                .child(detail)
        }))
        .test_support()
        .into_any_element()
}
