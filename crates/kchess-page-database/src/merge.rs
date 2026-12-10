//! Merge into a study: the games a search finds as one chapter whose moves are all of theirs,
//! the most played the main line (`gameDbMergeGames`), in a new study or one picked; the chapter
//! then opens on the analysis board.

use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, LibraryId, StudyName};
use kchess_contracts::types::{DatabaseInfo, GameDbMerged};
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui_app::studies::StudyHandle;
use kchess_ui_board::analysis::Open;
use kchess_ui_board::widgets;
use kchess_ui_data::game_db::Chosen;

use crate::core::AppCore;
use crate::loading;
use crate::target;

/// Asks which study, then merges the `chosen` games of `from` into a new chapter of it.
pub(crate) fn merge(from: DatabaseInfo, chosen: Chosen, window: &mut Window, cx: &mut App) {
    let library = cx.global::<StudyHandle>().0.read(cx);
    let ask = target::Ask {
        title: "Merge into a study",
        choices: target::study_targets(library.items()),
        kind: "Study",
        first: None,
        name: library.fresh_name(&from.name),
        confirm: "Merge".to_string(),
        glyph: "book-plus",
    };
    target::open(ask, window, cx, move |into, name, window, cx| {
        start(from.id.clone(), chosen.clone(), into, name, window, cx);
    });
}

fn start(
    database: String,
    chosen: Chosen,
    study: Option<String>,
    name: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let (games, search) = chosen.parts();
    let request = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::build(|| {
            Ok(calls::GameDbMergeGames {
                database: DatabaseId::new(database)?,
                games,
                search,
                study: study.map(LibraryId::new).transpose()?,
                name: name.map(StudyName::new).transpose()?,
            })
        }))
    }));
    window
        .spawn(cx, async move |cx| {
            let answer = request.await;
            cx.update(|window, cx| match answer {
                Ok(merged) => {
                    let library = cx.global::<StudyHandle>().0.clone();
                    library.update(cx, |library, cx| {
                        library.apply(&merged.saved);
                        cx.notify();
                    });
                    let name = library
                        .read(cx)
                        .study(&merged.study)
                        .map(|study| study.name.clone())
                        .unwrap_or_default();
                    window.push_notice(Notice::success(summary(&merged, &name)), cx);
                    kchess_ui_board::analysis::open(
                        Open::StudyLine {
                            study: merged.study,
                            chapter: merged.chapter,
                            moves: Vec::new(),
                        },
                        window,
                        cx,
                    );
                }
                Err(cause) => kchess_ui_app::notifications::error(
                    Some("Could not merge the games"),
                    loading::failure("database", &cause),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
}

/// What the merge did: "Merged 12 games into “Najdorf games”", and the games left out when some
/// were.
pub(crate) fn summary(merged: &GameDbMerged, study: &str) -> String {
    let mut text = format!(
        "Merged {} into “{study}”",
        widgets::format_counted(merged.merged as f64, "game", "games")
    );
    if merged.left_out > 0 {
        text.push_str(&format!(
            ". {} from another position left out",
            merged.left_out
        ));
    }
    if merged.no_room > 0 {
        text.push_str(&format!(
            ". {} more did not fit in one chapter",
            merged.no_room
        ));
    }
    text
}
