//! The game's connection: its quality, the panels a hover shows, and what helps when it is lost.

use super::*;
use kchess_ui::space;
use kchess_ui::type_scale;

/// The game's connection is gone for good: what happened, and the one action that helps. Asked
/// over the game's page only, once per loss: when the loss arrives while the page is shown, or
/// when the page is opened on a loss not yet asked about (a game resumed on launch).
pub(crate) fn connection_lost(window: &mut Window, cx: &mut App) {
    if kchess_ui_nav::shell::current_page(cx) != Some(kchess_ui_nav::page::Page::Online) {
        return;
    }
    let handle = crate::state::handle(cx);
    if handle.read(cx).phase != Phase::Disconnected
        || !handle.update(cx, |online, _| online.mark_alerted())
    {
        return;
    }
    let online = handle.read(cx);
    let failure = connection_failure(online);
    let status = online.model().online_status.clone();
    let id = online.id().to_string();
    crate::widgets::open_alert_dialog(window, cx, move |dialog: AlertDialog, _, _| {
        let ok = match failure {
            Failure::Login => "Account settings",
            Failure::Refused => "Watch",
            Failure::Interrupted | Failure::Checking | Failure::Elsewhere => "Reconnect",
        };
        let id = id.clone();
        dialog
            .title(failure.title())
            .description(status.clone())
            .ok_text(ok)
            .cancel_text("Close")
            .show_cancel(true)
            .on_ok(move |_, window, cx| {
                match failure {
                    Failure::Login => kchess_ui_nav::shell::open_settings(
                        kchess_ui_nav::sections::Section::Accounts,
                        window,
                        cx,
                    ),
                    Failure::Refused => {
                        crate::state::handle(cx).update(cx, |online, cx| online.stop(cx));
                        follow(Link::WatchGame(id.clone()), window, cx)
                    }
                    _ => crate::state::handle(cx).update(cx, |online, cx| online.reconnect(cx)),
                }
                true
            })
    });
}

/// Connection quality from a round trip, in the bands Lichess uses for its signal bars.
fn signal_from_latency(ms: f64) -> usize {
    match ms {
        ms if ms < 150. => 4,
        ms if ms < 300. => 3,
        ms if ms < 500. => 2,
        _ => 1,
    }
}

const QUALITY: [&str; 5] = ["", "Poor", "Fair", "Good", "Great"];

/// The recent round trips to Lichess: the last, the average and the worst.
fn ping_stats(samples: &[f64]) -> Option<(f64, f64, f64)> {
    let current = *samples.last()?;
    let average = (samples.iter().sum::<f64>() / samples.len() as f64).round();
    let worst = samples.iter().copied().fold(f64::MIN, f64::max);
    Some((current, average, worst))
}

/// The graph's points, 0 to 1 across and down from the top, against at least 200 ms.
fn ping_points(samples: &[f64]) -> Vec<(f32, f32)> {
    if samples.len() < 2 {
        return Vec::new();
    }
    let ceiling = samples.iter().copied().fold(200., f64::max);
    samples
        .iter()
        .enumerate()
        .map(|(index, ms)| {
            let x = index as f32 / (samples.len() - 1) as f32;
            let y = 1. - (ms.min(ceiling) / ceiling) as f32;
            (x, y)
        })
        .collect()
}

/// A label and its value in a connection panel's rows.
fn connection_row(label: &'static str, value: String, palette: &Palette) -> Div {
    h_flex()
        .justify_between()
        .gap(space::L)
        .child(div().text_color(palette.text_muted).child(label))
        .child(div().font_weight(FontWeight::MEDIUM).child(value))
}

/// Your connection, shown when your connection line is pointed at.
fn own_connection_panel(cx: &App, palette: &Palette) -> Stateful<Div> {
    let online = crate::state::handle(cx).read(cx);
    let stats = ping_stats(&online.latency);
    let points = ping_points(&online.latency);
    let downloaded = crate::accounts::handle(cx)
        .read(cx)
        .downloaded(online.account());
    let line = palette.primary;
    v_flex()
        .id("own-connection-panel")
        .w(px(240.))
        .gap(space::S)
        .text_size(type_scale::CALLOUT)
        .aria_label("Your connection")
        .child(
            h_flex()
                .justify_between()
                .child(match stats {
                    Some((current, _, _)) => h_flex()
                        .items_baseline()
                        .gap(space::XXS)
                        .child(
                            div()
                                .text_size(type_scale::TITLE2)
                                .font_weight(FontWeight::MEDIUM)
                                .child(format!("{}", current.round())),
                        )
                        .child(div().text_color(palette.text_muted).child("ms ping")),
                    None => h_flex()
                        .text_color(palette.text_muted)
                        .child("Measuring ping…"),
                })
                .children(stats.map(|(current, _, _)| {
                    div()
                        .text_color(palette.success)
                        .child(QUALITY[signal_from_latency(current)])
                })),
        )
        .when(!points.is_empty(), |panel| {
            panel.child(
                div()
                    .id("ping-graph")
                    .role(Role::Image)
                    .aria_label("Recent ping")
                    .w_full()
                    .h(px(36.))
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |bounds, (), window, _| {
                                let (width, height) =
                                    (bounds.size.width.as_f32(), bounds.size.height.as_f32());
                                let at = |(x, y): (f32, f32)| {
                                    point(
                                        bounds.origin.x + px(x * width),
                                        bounds.origin.y + px(1. + y * (height - 2.)),
                                    )
                                };
                                let mut path = PathBuilder::stroke(px(1.5));
                                path.move_to(at(points[0]));
                                for point in &points[1..] {
                                    path.line_to(at(*point));
                                }
                                if let Ok(path) = path.build() {
                                    window.paint_path(path, line);
                                }
                            },
                        )
                        .size_full(),
                    ),
            )
        })
        .child(connection_row(
            "Average / worst",
            stats.map_or("—".into(), |(_, average, worst)| {
                format!("{average} / {} ms", worst.round())
            }),
            palette,
        ))
        .child(connection_row(
            "Last move accepted in",
            online
                .move_ack
                .map_or("—".into(), |ms| format!("{} ms", ms.round())),
            palette,
        ))
        .child(connection_row(
            "Downloaded this account",
            widgets::format_bytes(downloaded),
            palette,
        ))
        .child(div().text_color(palette.text_muted).child(format!(
            "Measured against lichess.org every {} s",
            crate::state::PRESENCE_EVERY.as_secs()
        )))
}

/// The opponent's connection as Lichess reports it.
fn opponent_connection_panel(cx: &App, palette: &Palette) -> Stateful<Div> {
    let online = crate::state::handle(cx).read(cx);
    let model = online.model();
    let name = model.online_opponent.clone();
    let them = model.opponent_id.to_lowercase();
    let entry = online
        .presence
        .as_ref()
        .and_then(|report| report.users.get(&them));
    let (status, signal) = if model.opponent_gone {
        ("Disconnected".to_string(), "—".to_string())
    } else {
        match entry {
            None => ("Checking…".to_string(), "—".to_string()),
            Some(entry) => (
                if entry.online {
                    "Online".to_string()
                } else {
                    "Offline".to_string()
                },
                entry
                    .signal
                    .as_ref()
                    .and_then(serde_json::Number::as_u64)
                    .filter(|signal| (1..=4).contains(signal))
                    .map_or("—".into(), |signal| {
                        format!("{} · {signal} of 4", QUALITY[signal as usize])
                    }),
            ),
        }
    };
    v_flex()
        .id("opponent-connection-panel")
        .w(px(220.))
        .gap(space::S)
        .text_size(type_scale::CALLOUT)
        .aria_label(format!("{name}'s connection"))
        .child(div().font_weight(FontWeight::MEDIUM).child(name))
        .child(connection_row("Status", status, palette))
        .child(connection_row("Signal", signal, palette))
        .child(
            div()
                .text_color(palette.text_muted)
                .child("As reported by Lichess"),
        )
}

/// "Online · 84 ms", or how the opponent's connection looks, with its panel when pointed at.
pub(super) fn connection(
    online: &OnlineState,
    mine: bool,
    palette: &Palette,
) -> Option<AnyElement> {
    if online.phase != Phase::Playing || online.correspondence() {
        return None;
    }
    let report = online.presence.as_ref();
    let (text, color) = if mine {
        let me = online.account().to_lowercase();
        match online.latency.last() {
            None => ("Measuring…".to_string(), palette.text_muted),
            Some(ms) => {
                let offline = report
                    .and_then(|r| r.users.get(&me))
                    .is_some_and(|entry| !entry.online);
                (
                    format!(
                        "{} · {} ms",
                        if offline { "Offline" } else { "Online" },
                        ms.round()
                    ),
                    if offline {
                        palette.error
                    } else {
                        palette.success
                    },
                )
            }
        }
    } else if online.model().opponent_gone {
        ("Away".to_string(), palette.warning)
    } else {
        let them = online.model().opponent_id.to_lowercase();
        match report.and_then(|r| r.users.get(&them)) {
            Some(entry) => {
                if entry.online {
                    ("Online".to_string(), palette.success)
                } else {
                    ("Offline".to_string(), palette.error)
                }
            }
            _ => ("Checking…".to_string(), palette.text_muted),
        }
    };
    let palette = *palette;
    Some(
        HoverCard::new(if mine {
            "own-connection"
        } else {
            "opponent-connection"
        })
        .open_delay(std::time::Duration::from_millis(200))
        .trigger(
            h_flex()
                .gap(space::S)
                .text_size(type_scale::CALLOUT)
                .font_weight(FontWeight::NORMAL)
                .text_color(color)
                .child(div().size(px(8.)).rounded_full().bg(color))
                .child(text),
        )
        .content(move |_, _, cx| {
            if mine {
                own_connection_panel(cx, &palette)
            } else {
                opponent_connection_panel(cx, &palette)
            }
        })
        .into_any_element(),
    )
}

impl OnlinePage {
    /// What can be done about a lost connection, under its notice in the panel.
    pub(super) fn connection_actions(online: &OnlineState) -> Div {
        let has_game = !online.id().is_empty();
        let id = online.id().to_string();
        let failure = connection_failure(online);
        // Only a connection that may come back is worth reconnecting; a login is fixed in
        // Settings, and a game Lichess refused or no longer has can only be watched.
        // Reconnecting from another device's game takes it back here.
        let reconnect = matches!(
            failure,
            Failure::Interrupted | Failure::Checking | Failure::Elsewhere
        );
        let gone = matches!(failure, Failure::Refused);
        h_flex()
            .gap(space::S)
            .when(reconnect, |row| {
                row.child(
                    Button::new("online-reconnect")
                        .primary()
                        .icon(icon("refresh-cw"))
                        // gpui-lints: allow(icon_per_label) reconnects the game, not the account
                        .label("Reconnect")
                        .loading(online.busy)
                        .on_click(|_, _, cx| {
                            crate::state::handle(cx).update(cx, |online, cx| online.reconnect(cx))
                        }),
                )
            })
            .when(gone && has_game, |row| {
                row.child(
                    Button::new("online-watch")
                        .primary()
                        .label("Watch")
                        .on_click(move |_, window, cx| {
                            crate::state::handle(cx).update(cx, |online, cx| online.stop(cx));
                            follow(Link::WatchGame(id.clone()), window, cx)
                        }),
                )
            })
            .when(!gone, |row| {
                row.child(
                    Button::new("online-accounts")
                        .map(|button| {
                            if matches!(failure, Failure::Login) {
                                button.primary()
                            } else {
                                button.outline()
                            }
                        })
                        .label("Account settings")
                        .on_click(|_, window, cx| {
                            kchess_ui_nav::shell::open_settings(
                                kchess_ui_nav::sections::Section::Accounts,
                                window,
                                cx,
                            )
                        }),
                )
            })
            .when(!has_game || gone, |row| {
                row.child(
                    Button::new("online-another")
                        .ghost()
                        .label("Find another game")
                        .on_click(|_, _, cx| {
                            crate::state::handle(cx).update(cx, |online, cx| online.stop(cx))
                        }),
                )
            })
    }
}

/// Why the game's connection is down, from its phase and the kind of failure the core reported.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Failure {
    Checking,
    Login,
    Refused,
    Interrupted,
    Elsewhere,
}

impl Failure {
    pub(super) fn title(self) -> &'static str {
        match self {
            Failure::Checking => "Checking game status",
            Failure::Login => "Sign in again",
            Failure::Refused => "Lichess won’t open this game here",
            Failure::Interrupted => "Connection interrupted",
            Failure::Elsewhere => "Open on another device",
        }
    }
}

pub(super) fn connection_failure(online: &OnlineState) -> Failure {
    let phase = online
        .model()
        .online_connection
        .as_ref()
        .map(|connection| connection.phase);
    match (phase, online.failure) {
        (Some(OnlinePhase::Checking), _) => Failure::Checking,
        (Some(OnlinePhase::AuthRequired), _) | (_, Some(ErrorKind::Login)) => Failure::Login,
        (_, Some(ErrorKind::Refused | ErrorKind::NotFound)) => Failure::Refused,
        (_, Some(ErrorKind::Elsewhere)) => Failure::Elsewhere,
        _ => Failure::Interrupted,
    }
}

#[cfg(test)]
mod tests {
    use super::{ping_points, ping_stats, signal_from_latency};

    #[test]
    fn the_ping_summary_gives_median_and_spread() {
        assert_eq!(ping_stats(&[]), None);
        assert_eq!(ping_stats(&[80., 120., 101.]), Some((101., 100., 120.)));
        let quality: Vec<usize> = [149., 150., 299., 300., 499., 500.]
            .into_iter()
            .map(signal_from_latency)
            .collect();
        assert_eq!(quality, vec![4, 3, 3, 2, 2, 1]);
    }

    #[test]
    fn the_graph_needs_two_round_trips_and_scales_to_at_least_200_ms() {
        assert!(ping_points(&[50.]).is_empty());
        assert_eq!(ping_points(&[0., 100.]), vec![(0., 1.), (1., 0.5)]);
        assert_eq!(ping_points(&[400., 200.]), vec![(0., 0.), (1., 0.5)]);
    }
}
