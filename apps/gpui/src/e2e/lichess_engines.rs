//! Engines registered on Lichess, signed in to the stand-in Lichess: Settings registers this
//! computer's, renames, serves and deletes it, and the analysis board analyses with one.

use std::sync::atomic::Ordering;

use gpui_kit::test::TestQueryExt as _;
use serde_json::json;

use super::Harness;
use super::fake_lichess::ENGINE_ANALYSES;

fn wait_for_write(app: &mut Harness, lichess: &super::fake_lichess::Handle, write: &str) {
    app.wait_for(&format!("{write:?} to reach Lichess"), |_, _| {
        lichess
            .lock()
            .writes
            .iter()
            .any(|sent| sent.starts_with(write))
    });
}

/// Settings → Chess engine registers this computer's engine on the account, marks it as this
/// computer's and serves it, renames it, stops and starts serving it, and deletes it once
/// confirmed.
#[gpui_kit::test]
fn settings_registers_renames_serves_and_deletes_this_computers_engine(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    app.open_settings("Chess engine");
    // Register stays disabled until the account's engines are read: a click before that does
    // nothing, as it did on a slow Windows runner.
    app.wait_for_app("the account's engines to be read", |cx| {
        crate::lichess_engines::handle(cx)
            .read(cx)
            .engines
            .is_some()
    });
    app.click_label("Register this computer");
    wait_for_write(&mut app, &lichess, "POST /api/external-engine");
    app.find("lichess-engine-rename-eei_e2e1");
    app.wait_for_app("the engine marked as this computer's", |cx| {
        crate::lichess_engines::handle(cx)
            .read(cx)
            .engines
            .as_ref()
            .is_some_and(|engines| engines.iter().any(|registered| registered.engine.here))
    });

    app.click_label("Rename KChess");
    app.fill_in_dialog("Name", "Study desk");
    app.press("enter");
    wait_for_write(
        &mut app,
        &lichess,
        "PUT /api/external-engine/eei_e2e1 \"Study desk\"",
    );
    app.wait_for("the new name", |window, _| {
        window.try_find_by_label("Delete Study desk").is_some()
    });

    // Registering serves it from here; the switch stops and starts that.
    let serving = |cx: &mut gpui_kit::App| crate::lichess_engines::handle(cx).read(cx).serving;
    app.wait_for_app("this computer to serve", serving);
    app.click("lichess-engine-serve");
    app.wait_for_app("serving to stop", |cx| !serving(cx));
    app.click("lichess-engine-serve");
    app.wait_for_app("serving to start again", serving);

    app.click_label("Delete Study desk");
    app.click_label("Delete");
    wait_for_write(&mut app, &lichess, "DELETE /api/external-engine/eei_e2e1");
    app.wait_gone("lichess-engine-rename-eei_e2e1");
    // Its last engine gone, this computer stops answering for it.
    app.wait_for_app("serving to stop", |cx| {
        !crate::lichess_engines::handle(cx).read(cx).serving
    });
}

/// An engine registered on Lichess, chosen for the analysis board, analyses the position there:
/// the board shows its lines and asks Lichess's engine host, not this computer's engine.
#[gpui_kit::test]
fn the_analysis_board_analyses_with_an_engine_registered_on_lichess(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut app, lichess) = Harness::signed_in(cx, false);
    let username = lichess.lock().username.clone();
    lichess.lock().engines.push(json!({
        "id": "eei_e2eDesk", "name": "Desk", "maxThreads": 8, "maxHash": 512,
        "variants": ["chess"], "clientSecret": "ees_e2e", "userId": username.to_lowercase(),
    }));
    app.cx.update(|cx| {
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::AnalysisLichessEngine(Some(
                kchess_contracts::types::LichessEngineChoice {
                    account: username.clone(),
                    id: "eei_e2eDesk".into(),
                },
            )),
        )
    });
    let asked = ENGINE_ANALYSES.load(Ordering::SeqCst);
    app.open("Analysis board");
    app.find("chess-board");
    app.wait_for("the Lichess engine's finished search", |_, cx| {
        crate::shell::view::<crate::pages::analysis::AnalysisPage>(cx)
            .is_some_and(|page| page.read(cx).engine_text(cx).starts_with("Depth 26/26"))
    });
    assert!(ENGINE_ANALYSES.load(Ordering::SeqCst) > asked);
    // The engine settings name the engine chosen.
    app.click("engine-settings-button");
    app.click_label("Engine: Desk");
}
