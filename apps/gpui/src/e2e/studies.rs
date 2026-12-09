//! Studies: made, annotated and kept.

use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

use super::Harness;
use crate::pages::studies::StudiesPage;
use gpui_kit::{InputEvent as _, px};

/// Choose the chapter at `row` (from 0) in the open study's chapter select, by keyboard.
fn choose_chapter(app: &mut Harness, row: usize) {
    app.click_label("Study chapter");
    app.settle();
    for _ in 0..row {
        app.press("down");
    }
    app.press("enter");
}

/// Wait until the Studies page lists exactly these studies, by name.
fn wait_for_listed(app: &mut Harness, expected: &[&str]) {
    app.wait_for(&format!("the studies {expected:?}"), |window, _| {
        let mut names: Vec<String> = window
            .elements()
            .iter()
            .filter_map(|element| element.label()?.strip_prefix("Actions for "))
            .map(str::to_string)
            .collect();
        names.sort();
        names == expected
    });
}

/// Wait until the labelled input holds `expected`, or the select shows it chosen.
fn wait_for_value(app: &mut Harness, label: &str, expected: &str) {
    app.wait_for(&format!("{label:?} to hold {expected:?}"), |window, _| {
        window
            .try_find_by_label(label)
            .is_some_and(|input| input.value() == Some(expected))
    });
}

/// Name a study in the dialog the app opened for it, and wait for the dialog to close: it stays
/// up until the core has the name.
fn name_in_dialog(app: &mut Harness, name: &str) {
    app.find("name-confirm");
    let mut last = None;
    app.wait_for("the dialog to stop moving", |window, _| {
        let bounds = window
            .try_find("name-confirm")
            .map(|button| button.bounds());
        let still = bounds.is_some() && bounds == last;
        last = bounds;
        still
    });
    app.press("secondary-a");
    app.type_text(name);
    app.click("name-confirm");
    app.wait_gone("name-confirm");
}

const TWO_CHAPTERS: &str = "[Event \"King pawn\"]\n\n1. e4 e5 *\n\n[Event \"Queen pawn\"]\n\n1. d4 {Offline notes} d5 (1... Nf6) *";

/// Import a study named `name` from PGN and open it, from the Studies page.
fn import_study(app: &mut Harness, name: &str, pgn: &str) {
    app.open("Studies");
    let empty = app.shows("empty-import");
    app.click(if empty { "empty-import" } else { "import-pgn" });
    app.fill_in_dialog("PGN", pgn);
    app.fill_in_dialog("Study name", name);
    app.click("import-run");
    app.find("open-imported");
}

/// A new study through the empty Studies page, which opens it on the analysis board.
///
/// A new study, once the core has made it: its bar shows at once, but its menu offers the study's
/// own actions only from then on. A menu opened before that had no "Delete study", and Windows
/// CI failed `a_study_deleted_from_the_board_is_gone_from_the_list` waiting for it now and then.
fn new_study(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Studies");
    app.click("empty-new-study");
    app.find("study-actions");
    wait_for_value(&mut app, "Study name", "Untitled study");
    app
}

fn refused_save_then_another_chapter(cx: &mut gpui_kit::TestAppContext, autosaving: bool) {
    let mut app = Harness::start(cx);
    import_study(&mut app, "Pawn openings", TWO_CHAPTERS);
    app.click("open-imported");
    wait_for_value(&mut app, "Study chapter", "1. Chapter 1");
    app.find("tree-e2e4 e7e5");
    // Another window writes the chapter (this connection's own write is not shown here).
    let (study, chapter) = app.cx.update(|cx| {
        let page = crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .expect("the analysis board");
        let page = page.read(cx);
        (page.study_id().to_string(), page.chapter_id().to_string())
    });
    let written = std::rc::Rc::new(std::cell::Cell::new(false));
    app.cx.update(|cx| {
        let save =
            cx.global::<crate::core::AppCore>()
                .request(kchess_contracts::calls::StudyCommand {
                    command: kchess_contracts::types::StudyCommand::Save {
                        name: "Pawn openings".into(),
                        pgn: "1. c4 *".into(),
                        id: Some(study.clone()),
                        chapter_id: Some(chapter.clone()),
                    },
                    incremental: None,
                    based_on: None,
                });
        let written = written.clone();
        cx.spawn(async move |_| {
            save.await.expect("the other window's save");
            written.set(true);
        })
        .detach();
    });
    app.wait_for("the other window's save", |_, _| written.get());
    // The edit and the chapter switch come before the edit's own delayed save.
    app.with_window(|_, cx| {
        let page = crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .expect("the analysis board");
        let next = cx
            .global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .study(&study)
            .and_then(|found| Some(found.chapters.get(1)?.id.clone()))
            .expect("the second chapter");
        assert!(page.update(cx, |page, cx| page.play_for_test("g1f3", cx)));
        if autosaving {
            page.update(cx, |page, cx| page.autosave_for_test(cx));
        }
        let bar = page.read(cx).study_bar();
        bar.update(cx, |bar, cx| bar.select_chapter(next, cx));
    });
    app.settle();
    app.find("tree-g1f3");
    assert!(
        !app.shows("tree-d2d4"),
        "the edits were dropped for chapter 2"
    );
}

/// Waits until a request starting with `start` reached the stand-in Lichess.
fn wait_for_sent(app: &mut Harness, lichess: &super::fake_lichess::Handle, start: &str) {
    app.wait_for(&format!("{start} to reach Lichess"), |_, _| {
        lichess
            .lock()
            .writes
            .iter()
            .any(|write| write.starts_with(start))
    });
}

/// The offline copy of the account's Lichess study `remote`, once kept.
fn offline_copy(app: &mut Harness, remote: &str) -> kchess_contracts::types::Study {
    let remote = remote.to_string();
    app.wait_for(&format!("{remote} kept offline"), |_, cx| {
        cx.global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .items()
            .iter()
            .any(|study| study.cloud.as_ref().is_some_and(|cloud| cloud.id == remote))
    });
    app.with_window(|_, cx| {
        cx.global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .items()
            .iter()
            .find(|study| study.cloud.as_ref().is_some_and(|cloud| cloud.id == remote))
            .cloned()
            .expect("kept")
    })
}

/// Studies → Lichess, the account's studies listed.
fn open_lichess_studies(app: &mut Harness) {
    use gpui_kit::component::WindowExt as _;
    app.open("Studies");
    app.click(("studies-tabs", 1usize));
    app.find(format!("keep-{}", super::fake_lichess::OWN_STUDIES[0]));
    app.with_window(|window, cx| window.clear_notifications(cx));
}

/// Deletes the first chapter of an offline study on Lichess, doing `edit` on the emptied board
/// while Lichess answers; the board's PGN once Lichess answered, the study left off it.
fn edited_while_lichess_deletes_a_chapter(
    cx: &mut gpui_kit::TestAppContext,
    edit: impl FnOnce(&mut Harness),
) -> String {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    open_lichess_studies(&mut app);
    let remote = super::fake_lichess::OWN_STUDIES[0];
    app.click(format!("keep-{remote}"));
    let id = offline_copy(&mut app, remote).id;
    let open = id.clone();
    app.with_window(move |window, cx| {
        kchess_ui_board::analysis::open(kchess_ui_board::analysis::Open::Study(open), window, cx)
    });
    wait_for_value(&mut app, "Study name", "Tester's openings");
    lichess.lock().hold_study_deletes = true;
    app.press("secondary-k");
    app.type_text(">Delete chapter on Lichess");
    super::palette::wait_for_first(&mut app, "Delete chapter on Lichess");
    app.press("enter");
    super::palette::wait_until_closed(&mut app);
    app.click("ok");
    wait_for_sent(
        &mut app,
        &lichess,
        &format!("DELETE /api/study/{remote}/kcChap01"),
    );
    edit(&mut app);
    lichess.lock().hold_study_deletes = false;
    app.wait_for("one chapter left", |_, cx| {
        cx.global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .study(&id)
            .is_some_and(|study| study.chapters.len() == 1)
    });
    app.settle();
    app.with_window(|_, cx| {
        let analysis =
            crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx).expect("Analysis");
        let analysis = analysis.read(cx);
        assert_eq!(analysis.study_id(), "", "the study opened over the edit");
        analysis.pgn()
    })
}

