//! The breakdowns' cards: result rows, time use, tactics, endgames, pawn structures and openings.

use super::*;
use crate::draw::figure;
use crate::figures::{Rows, blunder_rate, record, seconds};

/// Time use: the clock against the opponent's, blunders short of time, and time by phase;
/// `theirs` for a downloaded player's.
pub(crate) fn time_use(
    time: Option<&TimeUseReport>,
    theirs: bool,
    palette: &Palette,
) -> Option<AnyElement> {
    let time = time?;
    let games = time.games as f64;
    let clock_at = time.clock_at.iter().map(|entry| {
        figure(
            &format!("Clock at move {}", entry.at_move),
            format!("{}% left", entry.player.round()),
            Some(format!("Opponent {}%", entry.opponent.round())),
            palette,
        )
    });
    let blunders = time.blunders.as_ref().and_then(|blunders| {
        let short = blunder_rate(&blunders.short);
        let spare = blunder_rate(&blunders.spare);
        let (value, sub) = match (short, spare) {
            (Some(short), spare) => (
                format!("{short:.1}"),
                spare.map(|spare| format!("{spare:.1} with time to spare")),
            ),
            (None, Some(spare)) => ("–".into(), Some(format!("{spare:.1} with time to spare"))),
            (None, None) => return None,
        };
        Some(figure(
            "Blunders per 100 moves short of time",
            value,
            sub,
            palette,
        ))
    });
    let phases = time.phases.iter().map(|entry| {
        let name = match entry.phase {
            Phase::Opening => "Opening",
            Phase::Middlegame => "Middlegame",
            Phase::Endgame => "Endgame",
        };
        let mut detail = format!("{} a move", seconds(entry.seconds));
        if let Some(share) = entry.share {
            let whose = if theirs { "their" } else { "your" };
            detail.push_str(&format!(" · {}% of {whose} time", share.round()));
        }
        h_flex()
            .justify_between()
            .gap(px(12.))
            .py(px(4.))
            .text_size(px(13.))
            .child(div().child(name))
            .child(
                div()
                    .text_color(palette.text_muted)
                    .font_features(widgets::tabular())
                    .child(detail),
            )
    });
    Some(
        widgets::card(palette)
            .id("insights-time-use")
            .test_support()
            .gap(px(8.))
            .child(widgets::heading("Time use", palette))
            .child(widgets::hint(
                widgets::format_counted(games, "game with clocks", "games with clocks"),
                palette,
            ))
            .child(
                h_flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(32.))
                    .py(px(4.))
                    .children(clock_at)
                    .children(blunders),
            )
            .child(v_flex().max_w(px(480.)).children(phases))
            .into_any_element(),
    )
}

/// A breakdown's entries as result rows.
pub(crate) fn result_rows(rows: Rows, palette: &Palette) -> Vec<AnyElement> {
    rows.into_iter()
        .map(|(label, record)| widgets::result_row(label, None, record, palette).into_any_element())
        .collect()
}

/// One breakdown: its title and its rows.
pub(crate) fn section(title: &'static str, rows: Vec<AnyElement>, palette: &Palette) -> Div {
    widgets::card(palette)
        .w_full()
        .gap(px(8.))
        .child(div().mb(px(4.)).child(widgets::heading(title, palette)))
        .children(rows)
}

/// A result row that opens something: a button named `label`.
fn opening_row(
    id: impl Into<ElementId>,
    label: String,
    row: impl IntoElement,
    palette: &Palette,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .px(px(6.))
        .mx(px(-6.))
        .rounded(theme::radii::BOX)
        .cursor_pointer()
        .pressable(palette)
        .child(row)
        .on_click(move |_, window, cx| open(window, cx))
        .into_any_element()
}

/// The pawn structures the player had and played against, each a result row that opens its
/// games on the Database page in `own`: Your games, when there is one, or the downloaded
/// player's database (`theirs`).
pub(crate) fn structure_parts(
    structures: Option<&StructureReport>,
    own: Option<&str>,
    player: &str,
    theirs: bool,
    palette: &Palette,
) -> Vec<(&'static str, Vec<AnyElement>)> {
    let Some(structures) = structures else {
        return Vec::new();
    };
    let rows = |lines: &[StructureRecord], id: &'static str| -> Vec<AnyElement> {
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let name = line.structure.label();
                let row =
                    widgets::result_row(name.to_string(), None, record(&line.record), palette);
                let Some(own) = own else {
                    return div().child(row).into_any_element();
                };
                let (own, player, structure) =
                    (own.to_string(), player.to_string(), line.structure);
                opening_row(
                    (id, index),
                    name.to_string(),
                    row,
                    palette,
                    move |window, cx| {
                        let link = Link::GamesWithStructure {
                            database: own.clone(),
                            player: player.clone(),
                            structure,
                        };
                        follow(link, window, cx)
                    },
                )
            })
            .collect()
    };
    // A downloaded player's are theirs, and their opponents' the others.
    let (mine, others) = if theirs {
        ("Their pawn structures", "Opponents' pawn structures")
    } else {
        ("Your pawn structures", "Their pawn structures")
    };
    [
        (mine, rows(&structures.yours, "insights-structure-yours")),
        (
            others,
            rows(&structures.theirs, "insights-structure-theirs"),
        ),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .collect()
}

/// The tactics behind the player's mistakes and blunders, each kind a result row of the games
/// it was in, which opens that kind's positions in Your mistakes (from `query`'s games; a
/// downloaded player's, with none, are no positions of yours to practise).
pub(crate) fn tactic_parts(
    tactics: Option<&TacticsReport>,
    query: Option<&InsightsQuery>,
    palette: &Palette,
) -> Vec<(&'static str, Vec<AnyElement>)> {
    let Some(tactics) = tactics.filter(|tactics| !tactics.kinds.is_empty()) else {
        return Vec::new();
    };
    let rows = tactics
        .kinds
        .iter()
        .enumerate()
        .map(|(index, kind)| {
            let label = kind.tactic.label();
            let times = match kind.moves {
                1 => "once".to_string(),
                moves => format!("{moves} times"),
            };
            let row = widgets::result_row(
                label.to_string(),
                Some(times.clone()),
                record(&kind.record),
                palette,
            );
            let Some(query) = query else {
                return div().child(row).into_any_element();
            };
            let (query, tactic) = (query.clone(), kind.tactic);
            opening_row(
                ("insights-tactic", index),
                format!("{label}: {times}"),
                row,
                palette,
                move |window, cx| {
                    let query = query.clone();
                    follow(Link::PractiseTactic { query, tactic }, window, cx)
                },
            )
        })
        .collect();
    vec![("Tactics you miss", rows)]
}

/// The endgames the tablebases decide, won ones and drawn ones, each kind of endgame a result
/// row; one whose win or draw a move of yours let go opens those positions in Your endgames
/// (a downloaded player's, `theirs`, are no positions of yours to practise). Without the
/// tablebases, the way to them.
pub(crate) fn endgame_parts(
    endgames: Option<&EndgameReport>,
    theirs: bool,
    palette: &Palette,
) -> Vec<(&'static str, Vec<AnyElement>)> {
    let Some(endgames) = endgames else {
        return Vec::new();
    };
    if !endgames.tables {
        let get = Button::new("insights-endgame-tablebases")
            .small()
            .outline()
            .label("Get the tablebases")
            .on_click(|_, window, cx| {
                kchess_ui_nav::shell::open_settings(
                    kchess_ui_nav::sections::Section::Storage,
                    window,
                    cx,
                )
            });
        return vec![("Endgames", vec![h_flex().child(get).into_any_element()])];
    }
    let rows = |lines: &[EndgameRecord], id: &'static str| -> Vec<AnyElement> {
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                let let_go = line.let_go.len();
                let row = widgets::result_row(
                    line.material.clone(),
                    (let_go > 0).then(|| format!("{let_go} let go")),
                    record(&line.record),
                    palette,
                );
                if let_go == 0 || theirs {
                    return div().child(row).into_any_element();
                }
                let positions = line.let_go.clone();
                opening_row(
                    (id, index),
                    format!("{}: {let_go} let go", line.material),
                    row,
                    palette,
                    move |window, cx| follow(Link::YourEndgames(positions.clone()), window, cx),
                )
            })
            .collect()
    };
    [
        ("Won endgames", rows(&endgames.won, "insights-endgame-won")),
        (
            "Drawn endgames",
            rows(&endgames.drawn, "insights-endgame-drawn"),
        ),
    ]
    .into_iter()
    .filter(|(_, rows)| !rows.is_empty())
    .collect()
}

/// The openings played, with the best and weakest.
pub(crate) fn openings_card(
    openings: &[OpeningRecord],
    best: Option<(String, String)>,
    palette: &Palette,
) -> Div {
    widgets::card(palette)
        .gap(px(8.))
        .child(widgets::heading("Openings", palette))
        .children(best.map(|(top, bottom)| {
            widgets::hint(
                format!("Best: {top} · weakest: {bottom} (at least 5 games)"),
                palette,
            )
        }))
        .when(openings.is_empty(), |list| {
            list.child(widgets::hint(
                "No opening has two synced games yet",
                palette,
            ))
        })
        .child(
            h_flex()
                .flex_wrap()
                .gap_x(px(40.))
                .children(openings.iter().map(|entry| {
                    div().flex_1().min_w(px(360.)).child(widgets::result_row(
                        entry.name.clone(),
                        Some(format!("{} as White", entry.as_white)),
                        record(&entry.record),
                        palette,
                    ))
                })),
        )
}
