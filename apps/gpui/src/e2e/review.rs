//! Game review on the analysis board, by the scripted engine: started, finished and kept.

use super::Harness;

/// A drill answered twice in quick succession: the first answer's list, arriving last, undid
/// the second answer.
#[gpui_kit::test]
fn an_earlier_drill_answer_does_not_undo_a_later_one(cx: &mut gpui_kit::TestAppContext) {
    use crate::pages::analysis::AnalysisPage;
    use gpui_kit::test::TestWindowExt as _;
    // A blunder the tablebases judge, whose drill has their move to find.
    let mut app = Harness::start_with(cx, super::practice::with_tablebases);
    app.open("Analysis board");
    super::analysis::import(
        &mut app,
        "[SetUp \"1\"]\n[FEN \"8/8/8/8/8/8/1k6/R3K3 w - - 0 1\"]\n\n1. Ra2+ Kxa2 1/2-1/2",
    );
    app.wait_gone("import-run");
    app.click(("analysis-tools", 1usize));
    app.click("review-start");
    app.wait_for("the review to finish", |window, cx| {
        window.try_find("review-stop").is_none()
            && window.try_find("review-start").is_none()
            && crate::shell::view::<AnalysisPage>(cx)
                .is_some_and(|page| page.read(cx).finished_review(cx).is_some())
    });
    let key = app.with_window(|_, cx| {
        crate::shell::view::<AnalysisPage>(cx)
            .expect("the analysis board")
            .read(cx)
            .mainline_key()
    });
    let added = app.request(kchess_contracts::calls::build(|| {
        Ok(kchess_contracts::calls::AddMistakes {
            review_key: kchess_contracts::check::ReviewKey::new(key)?,
            color: None,
        })
    }));
    let drill = added.items.first().cloned().expect("a mistake to practise");
    let drills = |cx: &gpui_kit::App| {
        crate::shell::view::<AnalysisPage>(cx)
            .map(|page| serde_json::to_value(page.read(cx).drills()).expect("drills"))
    };
    let answer = |app: &mut Harness, clean: bool| {
        let drill = drill.clone();
        app.cx.update(|cx| {
            crate::shell::view::<AnalysisPage>(cx)
                .expect("the analysis board")
                .update(cx, |page, cx| page.answer_drill(&drill, clean, cx))
        });
    };
    let before = app.cx.update(|cx| drills(cx));
    let early = app.hold_answers::<kchess_contracts::calls::AnswerMistake>();
    answer(&mut app, false);
    early.stop_holding();
    answer(&mut app, true);
    app.wait_for("the second answer", |_, cx| drills(cx) != before);
    let latest = app.cx.update(|cx| drills(cx));
    early.release();
    app.holds_for_a_while("the second answer", |_, cx| drills(cx) == latest);
}
