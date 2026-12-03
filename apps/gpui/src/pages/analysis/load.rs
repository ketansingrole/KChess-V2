//! How other pages put something on the analysis board and show it.

use crate::log::ResultExt as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::*;

use kchess_contracts::calls;
use kchess_contracts::check::{GameId, LichessId, StudyId};

use kchess_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};
use kchess_contracts::{ErrorKind, Level};

use super::{AnalysisPage, Opening};
use crate::core::AppCore;
use crate::game::played::GameOrigin;
use crate::game::session::SessionSaver;
use crate::pages::Page;
use kchess_nav::link::Link;
use kchess_nav::sections::Section;

/// The analysis board, made now if it has not been shown (so analysis kept from an earlier run
/// counts).
pub fn board(window: &mut Window, cx: &mut App) -> Option<Entity<AnalysisPage>> {
    crate::shell::made::<AnalysisPage>(window, cx)
}

/// Run `then` with the analysis board once it has read the session it opens with (made now if
/// it has not been shown), so what it shows is what the profile kept. Keys the person has given
/// elsewhere meanwhile stay there (`keeping_keys_since`).
pub fn when_read(
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(Entity<AnalysisPage>, &mut Window, &mut App) + 'static,
) {
    let Some(analysis) = board(window, cx) else {
        return;
    };
    let asked = window.focused(cx);
    analysis.update(cx, |page, cx| {
        SessionSaver::when_read(
            page,
            move |_, window, cx| {
                let analysis = cx.entity();
                window.defer(cx, move |window, cx| {
                    crate::shell::keeping_keys_since(asked, window, cx, |window, cx| {
                        then(analysis, window, cx)
                    })
                });
            },
            window,
            cx,
        );
    });
}

/// The games fetched to open on the analysis board (from Lichess or the explorer): they arrive
/// in any order, so only the latest asked for opens, and anything put on the board since
/// supersedes them all. Game A asked for, then game B, opened B and then A over it.
#[derive(Default)]
struct Opens(crate::loading::Epoch);

impl Global for Opens {}

/// A game to open is being fetched: one fetched before it no longer opens.
pub fn start_open(cx: &mut App) -> crate::loading::Turn {
    cx.default_global::<Opens>().0.start()
}

/// Nothing was asked to open or put on the board since `turn` was.
pub fn is_latest_open(turn: crate::loading::Turn, cx: &App) -> bool {
    cx.try_global::<Opens>()
        .is_some_and(|opens| opens.0.is_current(turn))
}

/// Put something else on the analysis board and show it, asking first while the board holds
/// moves no study keeps. `load` says whether the board took it.
pub fn replace(
    window: &mut Window,
    cx: &mut App,
    load: impl Fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>) -> bool + 'static,
) {
    cx.default_global::<Opens>().0.invalidate();
    when_read(window, cx, move |analysis, window, cx| {
        replace_read(analysis, window, cx, load)
    });
}

pub fn replace_read(
    analysis: Entity<AnalysisPage>,
    window: &mut Window,
    cx: &mut App,
    load: impl Fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>) -> bool + 'static,
) {
    let load = std::rc::Rc::new(load);
    let run = {
        let analysis = analysis.clone();
        move |load: &dyn Fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>) -> bool,
              window: &mut Window,
              cx: &mut App| {
            if analysis.update(cx, |analysis, cx| load(analysis, window, cx)) {
                crate::shell::open(Page::Analysis, window, cx);
            }
        }
    };
    if !analysis.read(cx).unsaved() {
        run(&*load, window, cx);
        return;
    }
    crate::widgets::confirm_danger(
        window,
        cx,
        "Replace the unsaved analysis?",
        "The analysis board has moves that are not saved as a study",
        "Replace",
        move |window, cx| run(&*load, window, cx),
    );
}

/// An empty analysis board.
pub fn new_board(window: &mut Window, cx: &mut App) {
    replace(window, cx, |analysis, _, cx| {
        analysis.load(None, cx);
        true
    });
}

/// Practise a reviewed game's positions on the analysis board; another game replaces the
/// board's only after asking, when that would lose unsaved analysis.
pub fn practise_game(
    game: kchess_contracts::types::MistakeGame,
    items: Vec<kchess_contracts::types::Drill>,
    window: &mut Window,
    cx: &mut App,
) {
    when_read(window, cx, move |analysis, window, cx| {
        if analysis.read(cx).mainline_key() == game.key {
            analysis.update(cx, |analysis, cx| analysis.practise_game(&game, items, cx));
            crate::shell::open(Page::Analysis, window, cx);
            return;
        }
        replace_read(analysis, window, cx, move |analysis, _, cx| {
            analysis.practise_game(&game, items.clone(), cx)
        });
    });
}

/// Analyse a line from the starting position.
pub fn open_line(moves: Vec<String>, window: &mut Window, cx: &mut App) {
    replace(window, cx, move |analysis, _, cx| {
        analysis.load_line(&moves, cx);
        true
    });
}

/// Study an earlier puzzle on the analysis board, asking first when that would replace unsaved
/// analysis.
pub fn analyse_puzzle(
    puzzle: kchess_contracts::types::Puzzle,
    wrong_moves: Vec<kchess_contracts::types::PuzzleWrongMove>,
    window: &mut Window,
    cx: &mut App,
) {
    replace(window, cx, move |analysis, _, cx| {
        analysis.open_puzzle(&puzzle, &wrong_moves, cx)
    });
}

/// A finished Lichess game, fetched as PGN (`exportGame`), on the analysis board facing
/// `orientation`; asks first when that replaces unsaved analysis.
pub fn open_exported(
    id: &str,
    white: String,
    black: String,
    orientation: shakmaty::Color,
    window: &mut Window,
    cx: &mut App,
) {
    let origin = GameOrigin {
        white: Some(white),
        black: Some(black),
        ..GameOrigin::lichess(id)
    };
    open_exported_at(id, origin, orientation, 0, None, window, cx);
}

/// A Lichess game by its link (`crate::game::game_link`), from the side and at the move it names.
/// A plain link names a challenge as it does a game: one Lichess has no game for is shown as the
/// challenge it may be, to answer, once an account is connected.
pub fn open_linked(link: &crate::game::GameLink, window: &mut Window, cx: &mut App) {
    let connected = crate::accounts::handle(cx)
        .read(cx)
        .active(cx)
        .is_some_and(|account| !account.is_empty());
    let challenge =
        (connected && link.ply.is_none() && link.id.len() == 8).then(|| link.id.clone());
    open_exported_at(
        &link.id,
        GameOrigin::lichess(&link.id),
        link.orientation,
        link.ply.unwrap_or(0),
        challenge,
        window,
        cx,
    );
}

/// A Lichess game by its id, from `orientation` at `ply`; a `challenge` id is shown as a challenge
/// when Lichess has no game for it.
fn open_exported_at(
    id: &str,
    origin: GameOrigin,
    orientation: shakmaty::Color,
    ply: usize,
    challenge: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let turn = start_open(cx);
    let export = cx.global::<AppCore>().request(calls::ExportGame {
        id: GameId(id.to_string()),
    });
    let opening = Opening {
        ply,
        orientation: Some(orientation),
        origin: Some(origin),
        review: false,
    };
    let pgn = async move {
        match (export.await, challenge) {
            (Ok(pgn), _) => Ok(pgn),
            (Err(cause), Some(id)) if cause.kind == Some(ErrorKind::NotFound) => {
                Err(Unfetched::Challenge(id))
            }
            (Err(cause), _) => Err(Unfetched::Message(format!(
                "Could not open the game: {}",
                kchess_app::loading::failure("analysis", &cause)
            ))),
        }
    };
    open_fetched(turn, pgn, opening, window, cx);
}

/// A public Lichess study's chapter (its first when `chapter` is empty), from the side the study
/// shows it.
pub fn open_study(study: &str, chapter: &str, window: &mut Window, cx: &mut App) {
    let turn = start_open(cx);
    let fetch = cx.global::<AppCore>().request(calls::LichessStudyChapter {
        id: LichessId(study.to_string()),
        chapter: StudyId(chapter.to_string()),
    });
    window
        .spawn(cx, async move |cx| {
            let pgn = match fetch.await {
                Ok(found) => Some(found.pgn),
                Err(_) if !cx.update(|_, cx| is_latest_open(turn, cx)).unwrap_or(false) => return,
                Err(cause) => {
                    let message = format!(
                        "Could not open the study: {}",
                        kchess_app::loading::failure("analysis", &cause)
                    );
                    cx.update(|window, cx| window.push_notification(message, cx))
                        .ok();
                    return;
                }
            };
            cx.update(|window, cx| {
                let orientation = pgn.as_deref().and_then(crate::game::pgn_orientation);
                let pgn = async move {
                    pgn.ok_or_else(|| Unfetched::Message("That study could not be read".into()))
                };
                let opening = Opening {
                    orientation,
                    ..Opening::default()
                };
                open_fetched(turn, pgn, opening, window, cx);
            })
            .ok();
        })
        .detach();
}

/// Why a game fetched for the analysis board did not come.
enum Unfetched {
    /// Said in a notification.
    Message(String),
    /// Lichess has no game by this id: it is shown as the challenge it names.
    Challenge(String),
}

/// Open a game fetched from Lichess on the analysis board (asking first when the board holds
/// unsaved work), or say why it cannot be opened.
fn open_fetched(
    turn: crate::loading::Turn,
    pgn: impl std::future::Future<Output = Result<String, Unfetched>> + 'static,
    opening: Opening,
    window: &mut Window,
    cx: &mut App,
) {
    window
        .spawn(cx, async move |cx| {
            let pgn = pgn.await;
            cx.update(|window, cx| match pgn {
                _ if !is_latest_open(turn, cx) => {}
                Ok(pgn) => show_fetched(pgn, opening, window, cx),
                Err(Unfetched::Message(message)) => window.push_notification(message, cx),
                Err(Unfetched::Challenge(id)) => {
                    kchess_nav::link::follow(Link::Challenge(id), window, cx)
                }
            })
            .ok();
        })
        .detach();
}

/// A fetched game on the analysis board. A variant the board cannot play (Crazyhouse,
/// Atomic…) is said so before asking to replace anything.
fn show_fetched(pgn: String, opening: Opening, window: &mut Window, cx: &mut App) {
    if !crate::game::pgn_analysable(&pgn) || crate::game::tree::TreeNode::from_pgn(&pgn).is_none() {
        window.push_notification("The analysis board cannot open this game", cx);
        return;
    }
    crate::pages::analysis::replace(window, cx, move |analysis, _, cx| {
        analysis.open_pgn(&pgn, opening.clone(), cx)
    });
}

/// A synced game a pasted Chess.com link names (`kchess_domain::chesscom::pasted_game_link`),
/// from the side its player played. One not synced here is said so, with Sync (or, with no
/// Chess.com player yet, a way to add one).
pub fn open_synced(id: &str, window: &mut Window, cx: &mut App) {
    let turn = start_open(cx);
    let read = cx.global::<AppCore>().request(calls::SyncedGame {
        id: GameId(id.to_string()),
    });
    window
        .spawn(cx, async move |cx| {
            let read = read.await;
            cx.update(|window, cx| match read {
                _ if !is_latest_open(turn, cx) => {}
                Ok(Some(game)) if game.pgn.is_some() => {
                    let opening = Opening {
                        ply: 0,
                        orientation: Some(game.color),
                        origin: Some(GameOrigin::synced(&game)),
                        review: false,
                    };
                    show_fetched(game.pgn.unwrap_or_default(), opening, window, cx);
                }
                Ok(_) => not_synced(window, cx),
                Err(cause) => window.push_notification(
                    format!(
                        "Could not open the game: {}",
                        kchess_app::loading::failure("analysis", &cause)
                    ),
                    cx,
                ),
            })
            .ok();
        })
        .detach();
}

/// A Chess.com game that is not among the synced ones: Sync fetches the players' new games;
/// with no player to sync, Add player opens where one is added.
fn not_synced(window: &mut Window, cx: &mut App) {
    let note = Notification::new().message("That game isn’t in your synced Chess.com games");
    let note = if crate::accounts::handle(cx).read(cx).chesscom().is_empty() {
        crate::widgets::action_notification(
            note,
            "chesscom-link-add",
            "Add player",
            |window, cx| kchess_nav::shell::open_settings(Section::Accounts, window, cx),
        )
    } else {
        crate::widgets::action_notification(note, "chesscom-link-sync", "Sync", |window, cx| {
            crate::accounts::handle(cx)
                .update(cx, |accounts, cx| accounts.sync_chesscom(None, window, cx))
        })
    };
    window.push_notification(note, cx);
}

/// Show a library study; never silently throw away an unsaved board.
fn open_library_study(id: String, window: &mut Window, cx: &mut App) {
    when_read(window, cx, move |analysis, window, cx| {
        if analysis.read(cx).study_id() == id {
            crate::shell::open(Page::Analysis, window, cx);
            return;
        }
        replace_read(
            analysis,
            window,
            cx,
            move |analysis, window, cx| match analysis.open_study(&id, None, cx) {
                Ok(()) => true,
                Err(cause) => {
                    window.push_notification(Notification::error(cause), cx);
                    false
                }
            },
        );
    });
}

/// Chapter `chapter` of library study `id` at the end of `moves`, those it lacks added to it. A
/// board showing that chapter goes there; another board is replaced, asking first if unsaved.
fn open_study_line(
    id: String,
    chapter: String,
    moves: Vec<String>,
    window: &mut Window,
    cx: &mut App,
) {
    when_read(window, cx, move |analysis, window, cx| {
        let shown = {
            let board = analysis.read(cx);
            board.study_id() == id && board.chapter_id() == chapter
        };
        if shown {
            analysis.update(cx, |analysis, cx| analysis.show_line(&moves, cx));
            crate::shell::open(Page::Analysis, window, cx);
            return;
        }
        replace_read(
            analysis,
            window,
            cx,
            move |analysis, window, cx| match analysis.open_study(&id, Some(&chapter), cx) {
                Ok(()) => {
                    analysis.show_line(&moves, cx);
                    true
                }
                Err(cause) => {
                    window.push_notification(Notification::error(cause), cx);
                    false
                }
            },
        );
    });
}

/// A new study named `name`: an empty board, kept as a study at once.
fn new_study(name: String, window: &mut Window, cx: &mut App) {
    replace(window, cx, move |analysis, window, cx| {
        analysis.load(None, cx);
        let saved = analysis.save_as_study(name.clone(), cx);
        window
            .spawn(cx, async move |cx| {
                if let Err(cause) = saved.await {
                    crate::log::write(
                        Level::Warn,
                        "studies",
                        &format!("Could not save study: {cause}"),
                    );
                    cx.update(|window, cx| {
                        window.push_notification(Notification::error(cause), cx)
                    })
                    .ok();
                }
            })
            .detach();
        true
    });
}

/// A library study was replaced: shown again if the board shows it, unless the board has unsaved
/// edits to it, which are saved over it instead.
fn study_changed(saved: String, window: &mut Window, cx: &mut App) {
    if let Some(analysis) = board(window, cx)
        && analysis.read(cx).study_id() == saved
    {
        let chapter = analysis.read(cx).chapter_id().to_string();
        analysis.update(cx, |analysis, cx| {
            // Edits made while the cloud copy downloaded are not replaced by it: their
            // save, refused against the new copy, keeps them as an unsaved copy.
            if analysis.unsaved_study_edits() {
                drop(analysis.flush_study(cx));
            } else {
                analysis.open_study(&saved, Some(&chapter), cx).log_err();
            }
        });
    }
}

/// The analysis board as other pages reach it (`kchess_board::analysis`): each request opens as
/// this page's own entry points open it, asking first when it would replace unsaved analysis.
struct Board;

impl AnalysisBoard for Board {
    fn open(&self, open: Open, window: &mut Window, cx: &mut App) {
        match open {
            Open::Pgn {
                pgn,
                opening,
                unreadable,
            } => replace(window, cx, move |analysis, window, cx| {
                let opened = analysis.open_pgn(&pgn, opening.clone(), cx);
                if !opened && unreadable {
                    window.push_notification(
                        Notification::error("That game could not be read")
                            .title("Could not open the game"),
                        cx,
                    );
                }
                opened
            }),
            Open::Position(fen) => replace(window, cx, move |analysis, _, cx| {
                analysis.load(fen.as_deref(), cx);
                true
            }),
            Open::Import(text) => replace(window, cx, move |analysis, window, cx| {
                analysis.import_text(text.clone(), window, cx);
                true
            }),
            Open::Played { game, review } => replace(window, cx, move |analysis, _, cx| {
                analysis.open_played(&game, review, cx)
            }),
            Open::Setup { setup, orientation } => replace(window, cx, move |analysis, _, cx| {
                analysis.analyse_setup(&setup, orientation, cx)
            }),
            Open::Line(moves) => open_line(moves, window, cx),
            Open::Study(id) => open_library_study(id, window, cx),
            Open::NewStudy(name) => new_study(name, window, cx),
            Open::StudyLine {
                study,
                chapter,
                moves,
            } => open_study_line(study, chapter, moves, window, cx),
            Open::StudyChanged(id) => study_changed(id, window, cx),
            Open::LichessChapter { study, chapter } => open_study(&study, &chapter, window, cx),
            Open::Linked(link) => open_linked(&link, window, cx),
            Open::Exported {
                id,
                white,
                black,
                orientation,
            } => open_exported(&id, white, black, orientation, window, cx),
            Open::Puzzle {
                puzzle,
                wrong_moves,
            } => analyse_puzzle(puzzle, wrong_moves, window, cx),
            Open::Practise { game, items } => practise_game(game, items, window, cx),
        }
    }

    fn shown(&self, window: &mut Window, cx: &mut App) -> Option<Shown> {
        let board = board(window, cx)?;
        let board = board.read(cx);
        Some(Shown {
            study_id: board.study_id().to_string(),
            pgn: board.pgn(),
            event: board.header("Event"),
        })
    }

    fn save_study(&self, window: &mut Window, cx: &mut App) -> Option<Saving> {
        let board = board(window, cx)?;
        let saving = board.update(cx, |board, cx| board.flush_study(cx));
        Some(Box::pin(saving))
    }
}

/// Let other pages reach the analysis board.
pub fn init(cx: &mut App) {
    cx.set_global(Analysis(std::rc::Rc::new(Board)));
}
