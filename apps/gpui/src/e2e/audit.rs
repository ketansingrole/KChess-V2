//! Every page's controls at the minimum, a mid and the default window size: each has an accessible
//! name, lies inside the window across (a page scrolls only down), and overlaps no other control.
//! No control is under 24 px (WCAG 2.5.8). A button or select in a row with a bar of pills is the
//! bar's height: History's Export was 24 px beside a 30 px bar.

use std::fmt::Write as _;

use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Role, px, size};

use super::{Harness, SIZES};
use crate::pages::Page;

const CONTROLS: [Role; 15] = [
    Role::Button,
    Role::Link,
    Role::Tab,
    Role::TextInput,
    Role::PasswordInput,
    Role::MultilineTextInput,
    Role::SearchInput,
    Role::ComboBox,
    Role::Switch,
    Role::CheckBox,
    Role::RadioButton,
    Role::Slider,
    Role::SpinButton,
    Role::MenuItem,
    Role::ListBoxOption,
];

/// The fields among them: text a person types.
const FIELDS: [Role; 4] = [
    Role::TextInput,
    Role::PasswordInput,
    Role::MultilineTextInput,
    Role::SearchInput,
];

/// The controls a person can reach: while Settings' dialog is open, only its own, as the page
/// under its overlay takes no clicks. A notice's own Close (GPUI Kit's toast, which shows it
/// only while the pointer is over the notice, and hides the notice by itself) is not the page's.
fn in_front(elements: Vec<ElementSnapshot>) -> Vec<ElementSnapshot> {
    let toasts = gpui_kit::ElementId::from("notification-list");
    let in_toast = |e: &ElementSnapshot| {
        e.path().iter().any(|id| match id {
            gpui_kit::ElementId::NamedInteger(name, _) => {
                gpui_kit::ElementId::Name(name.clone()) == toasts
            }
            _ => false,
        })
    };
    let elements = elements.into_iter().filter(|e| !in_toast(e));
    let dialog = gpui_kit::ElementId::from("settings-dialog");
    let elements: Vec<ElementSnapshot> = elements.collect();
    if !elements.iter().any(|e| e.path().contains(&dialog)) {
        return elements;
    }
    elements
        .into_iter()
        .filter(|e| e.path().contains(&dialog))
        .collect()
}

#[derive(Default)]
struct Findings {
    problems: Vec<String>,
    small: Vec<String>,
}

/// Every page at each of the audit's window sizes, as it opens.
fn every_page(app: &mut Harness) -> Findings {
    let mut findings = Findings::default();
    let pages: Vec<(Page, &'static str)> =
        Page::all().map(|page| (page, page.info().label)).collect();
    for (width, height) in SIZES {
        app.cx
            .simulate_window_resize(app.window, size(px(width), px(height)));
        for &(page, label) in &pages {
            app.with_window(|window, cx| crate::shell::open(page, window, cx));
            app.settle();
            let controls = app.with_window(|window, _| in_front(window.elements()));
            check(
                &format!("{label} at {width}×{height}"),
                width,
                &controls,
                &mut findings,
            );
        }
    }
    findings
}

fn check(page: &str, width: f32, elements: &[ElementSnapshot], findings: &mut Findings) {
    let controls: Vec<&ElementSnapshot> = elements
        .iter()
        .filter(|e| e.visible() && e.role().is_some_and(|role| CONTROLS.contains(&role)))
        .collect();
    for (index, control) in controls.iter().enumerate() {
        let name = describe(control);
        let bounds = control.bounds();
        if control.label().is_none_or(str::is_empty) {
            findings
                .problems
                .push(format!("{page}: {name} has no name"));
        }
        if f32::from(bounds.left()) < -0.5 || f32::from(bounds.right()) > width + 0.5 {
            findings.problems.push(format!(
                "{page}: {name} is cut off at the side ({bounds:?})"
            ));
        }
        // A field's accessible element is its editor's text line, not the box around it (GPUI
        // Kit 0.9 marks the frame presentational), so only its width says how big it is.
        let reach = if control.role().is_some_and(|role| FIELDS.contains(&role)) {
            bounds.size.width
        } else {
            bounds.size.width.min(bounds.size.height)
        };
        if f32::from(reach) < 24. {
            findings
                .small
                .push(format!("{page}: {name} {:?}", bounds.size));
        }
        for other in &controls[index + 1..] {
            let (a, b) = (bounds, other.bounds());
            let across = f32::from(a.right().min(b.right()) - a.left().max(b.left()));
            let down = f32::from(a.bottom().min(b.bottom()) - a.top().max(b.top()));
            let nested = contains(a, b) || contains(b, a);
            if across > 1. && down > 1. && !nested {
                findings
                    .problems
                    .push(format!("{page}: {name} overlaps {}", describe(other)));
            }
        }
    }
    check_rows(page, elements, findings);
}

/// Buttons and selects in a row with a bar of pills: centred on the bar's middle and near it.
/// Each is the bar's height. A field is left out: its element is its text line, not its box.
fn check_rows(page: &str, elements: &[ElementSnapshot], findings: &mut Findings) {
    let shown = |role: Role| {
        elements
            .iter()
            .filter(move |e| e.visible() && e.role() == Some(role))
    };
    for bar in shown(Role::TabList) {
        let row = bar.bounds();
        for control in shown(Role::Button).chain(shown(Role::ComboBox)) {
            let bounds = control.bounds();
            let middle = f32::from(bounds.center().y - row.center().y).abs();
            let apart = f32::from((bounds.left() - row.right()).max(row.left() - bounds.right()));
            if contains(row, bounds) || middle > 2. || apart > 320. {
                continue;
            }
            if f32::from(bounds.size.height - row.size.height).abs() > 0.5 {
                findings.problems.push(format!(
                    "{page}: {} is {:?} tall beside a bar of pills {:?} tall",
                    describe(control),
                    bounds.size.height,
                    row.size.height
                ));
            }
        }
    }
}

fn contains(
    outer: gpui_kit::Bounds<gpui_kit::Pixels>,
    inner: gpui_kit::Bounds<gpui_kit::Pixels>,
) -> bool {
    outer.left() <= inner.left()
        && outer.top() <= inner.top()
        && outer.right() >= inner.right()
        && outer.bottom() >= inner.bottom()
}

fn describe(control: &ElementSnapshot) -> String {
    match control.label() {
        Some(label) => format!("{:?} {label:?}", control.role()),
        None => format!("{:?} {:?}", control.role(), control.path().last()),
    }
}

fn every_tab_and_settings_section_lays_out_its_controls(
    cx: &mut gpui_kit::TestAppContext,
    (width, height): (f32, f32),
) {
    let (mut app, _lichess) = Harness::signed_in(cx, false);
    let mut findings = Findings::default();
    let settle = |app: &mut Harness| {
        app.settle();
    };
    {
        app.cx
            .simulate_window_resize(app.window, size(px(width), px(height)));
        for page in Page::in_sidebar() {
            let label = page.info().label;
            app.with_window(|window, cx| crate::shell::open(page, window, cx));
            settle(&mut app);
            let tabs = app.with_window(|window, _| {
                window
                    .elements()
                    .into_iter()
                    .filter(|e| e.visible() && e.role() == Some(Role::Tab))
                    .filter_map(|e| Some((e.path().last()?.clone(), e.label()?.to_string())))
                    .collect::<Vec<_>>()
            });
            for (id, tab) in tabs {
                let shown = app.with_window(|window, cx| {
                    let shown = window.try_find(id.clone()).is_some();
                    if shown {
                        window.click(id.clone(), cx);
                    }
                    shown
                });
                if !shown {
                    continue;
                }
                settle(&mut app);
                let controls = app.with_window(|window, _| in_front(window.elements()));
                check(
                    &format!("{label} → {tab} at {width}×{height}"),
                    width,
                    &controls,
                    &mut findings,
                );
            }
        }
        for (section, label) in crate::pages::settings::Section::ALL.map(|s| (s, s.label())) {
            let states = if section == crate::pages::settings::Section::Voice {
                microphone_states()
            } else {
                vec![(kchess_ui_board::microphone::Host::TEST, String::new())]
            };
            for (host, state) in states {
                app.set_microphone(host);
                app.with_window(|window, cx| crate::shell::open_settings(section, window, cx));
                settle(&mut app);
                let controls = app.with_window(|window, _| in_front(window.elements()));
                check(
                    &format!("Settings → {label}{state} at {width}×{height}"),
                    width,
                    &controls,
                    &mut findings,
                );
            }
        }
    }
    findings.problems.sort();
    findings.problems.dedup();
    findings.small.sort();
    findings.small.dedup();
    assert!(
        findings.problems.is_empty() && findings.small.is_empty(),
        "behind a tab:\n  {}",
        findings
            .problems
            .iter()
            .chain(&findings.small)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n  ")
    );
}

/// Every state Settings → Voice input shows the microphone in, on every machine: the one a test
/// ran on once decided which was checked, and Allow microphone pushed Privacy settings past a
/// 640 px window's side only while macOS had not asked yet, which no CI runner reports.
fn microphone_states() -> Vec<(kchess_ui_board::microphone::Host, String)> {
    use kchess_ui_board::microphone::{Access, Host};
    let mut states = Vec::new();
    for access in [
        Access::NotDetermined,
        Access::Denied,
        Access::Granted,
        Access::Restricted,
        Access::Unknown,
    ] {
        for from_terminal in [false, true] {
            for privacy_settings in [Host::TEST.privacy_settings, None] {
                let host = Host {
                    access,
                    from_terminal,
                    privacy_settings,
                };
                let state = format!(
                    " (microphone {access:?}{}{})",
                    if from_terminal {
                        ", from a terminal"
                    } else {
                        ""
                    },
                    if privacy_settings.is_none() {
                        ", no privacy settings"
                    } else {
                        ""
                    },
                );
                states.push((host, state));
            }
        }
    }
    states
}

/// Games, a puzzle attempt and a study, kept by the core before the pages are opened.
fn seed(app: &mut Harness) {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    app.cx.update(|cx| {
        let played = cx.global::<crate::played::PlayedHandle>().0.clone();
        played.update(cx, |played, cx| {
            for (index, (variant, result)) in [
                ("standard", "1-0"),
                ("atomic", "0-1"),
                ("standard", "1/2-1/2"),
            ]
            .into_iter()
            .enumerate()
            {
                played.save(
                    serde_json::from_value(serde_json::json!({
                        "id": format!("audit-{index}"),
                        "source": "computer",
                        "setup": { "variant": variant, "fen": start },
                        "moves": ["e2e4", "e7e5", "d1h5", "b8c6", "f1c4", "g8f6", "h5f7"],
                        "white": "You",
                        "black": "Stockfish · Club Player",
                        "result": result,
                        "reason": "checkmate",
                        "finished": true,
                        "timeControl": "300+3",
                        "startedAt": 1_790_000_000_000u64 + index as u64 * 90_000_000,
                        "updatedAt": 1_790_000_000_000u64 + index as u64 * 90_000_000,
                    }))
                    .expect("a played game"),
                    cx,
                );
            }
        });
    });
    let day = crate::game::puzzle::local_day();
    let attempt = serde_json::json!({
        "puzzle": {
            "id": "aaaaa",
            "fen": "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5Q2/PPPP1PPP/RNB1K1NR w KQkq - 2 4",
            "solution": ["f3f7", "e8f7"],
            "rating": 1500,
            "themes": ["mateIn1", "short", "opening"],
        },
        "mode": "practice", "retry": false, "win": false, "revealed": false,
        "hinted": false, "found": 1, "wrong": 1, "total": 2, "day": day,
    });
    app.request(kchess_contracts::calls::RecordPuzzleAttempt {
        attempt: serde_json::from_value(attempt).expect("an attempt"),
    });
    let command = serde_json::json!({
        "op": "saveChapters",
        "name": "A study with a fairly long name to wrap",
        "chapters": [
            { "name": "King pawn", "pgn": "1. e4 e5 *" },
            { "name": "Queen pawn", "pgn": "1. d4 d5 *" },
        ],
    });
    app.request(kchess_contracts::calls::StudyCommand {
        command: serde_json::from_value(command).expect("a study command"),
        incremental: None,
        based_on: None,
    });
}

/// Played games, a study and an analysis line, each with the longest realistic text.
fn seed_longest(app: &mut Harness) {
    const WHITE: &str = "GM Aleksandra Wiśniewska-Kowalczyk (Northwind Chess Club)";
    const BLACK: &str = "Bartholomew Fitzgerald-Montgomery III";
    const STUDY: &str =
        "Najdorf Sicilian, English Attack with 6.Be3 e5 7.Nb3: every critical line after 8.f3 Be7";
    const CHAPTER: &str =
        "Chapter 12: 9.Qd2 O-O 10.O-O-O Nbd7 11.g4 b5 12.g5 Nh5 13.Kb1 Nb6 14.Na5 Qc7 15.Nd5";
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    app.cx.update(|cx| {
        let played = cx.global::<crate::played::PlayedHandle>().0.clone();
        played.update(cx, |played, cx| {
            for index in 0..3 {
                played.save(
                    serde_json::from_value(serde_json::json!({
                        "id": format!("longest-{index}"),
                        "source": "computer",
                        "setup": { "variant": "standard", "fen": start },
                        "moves": ["e2e4", "c7c5", "g1f3", "d7d6", "d2d4", "c5d4"],
                        "white": WHITE,
                        "black": BLACK,
                        "result": "1/2-1/2",
                        "reason": "agreement",
                        "finished": true,
                        "timeControl": "5400+30",
                        "startedAt": 1_790_000_000_000u64 + index as u64 * 90_000_000,
                        "updatedAt": 1_790_000_000_000u64 + index as u64 * 90_000_000,
                    }))
                    .expect("a played game"),
                    cx,
                );
            }
        });
    });
    // A study imported as a person would, three games each named at the length limit.
    let game = format!(
        "[Event \"{CHAPTER}\"]\n[White \"{WHITE}\"]\n[Black \"{BLACK}\"]\n\n1. e4 c5 2. Nf3 d6 *"
    );
    app.open("Studies");
    app.click("empty-import");
    app.fill_in_dialog("PGN", &[game.as_str(); 3].join("\n\n"));
    app.fill_in_dialog("Study name", STUDY);
    app.click("import-run");
    // Its notice stays over every page until taken up.
    app.click("open-imported");
    app.wait_gone("open-imported");
}
