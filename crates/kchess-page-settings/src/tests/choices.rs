//! The settings themselves: choices in each category, switches that depend on another, the
//! computer levels, saving through the core and opening again as saved, the search's revealed
//! row, ChatGPT, and the updater's switches.

use std::sync::{Arc, Mutex};

use gpui_kit::AppContext as _;
use kchess_contracts::calls;
use kchess_contracts::types::{
    AiConnection, AiEffort, AiModel, AiModelList, CloseAction, CoordinateMode, PieceAnimation,
};

use super::{Section, Settings, open, open_with};
use crate::SettingsPage;

/// The page opened again in a window of its own, over the same app, at `section`: whether its
/// switch `id` is on.
fn reopened_checked(settings: &mut Settings, section: Section, id: &'static str) -> Option<bool> {
    let (window, page) = settings.app.open_window(Default::default(), |window, cx| {
        cx.new(|cx| SettingsPage::new(window, cx))
    });
    settings
        .app
        .cx()
        .update(|cx| page.update(cx, |page, cx| page.show(section, cx)));
    settings.app.cx().run_until_parked();
    settings
        .app
        .cx()
        .update_window(window, |_, window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            window.simulate_next_frame(cx);
            window.render_frame(cx);
            window.find(id).checked()
        })
        .expect("the window")
}

fn chatgpt(connected: bool) -> AiConnection {
    AiConnection {
        connected,
        registered: true,
        email: connected.then(|| "player@example.org".into()),
        model: None,
        effort: AiEffort::Auto,
        effort_refused: false,
    }
}

/// ChatGPT connects, shows its model and effort, and disconnects.
#[gpui_kit::test]
fn chatgpt_connects_and_disconnects(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::AiStatus>(chatgpt(false))
            .answer::<calls::AiConnect>(chatgpt(true))
            .answer::<calls::AiDisconnect>(chatgpt(false))
            .answer::<calls::AiModels>(AiModelList::Listed {
                models: vec![AiModel {
                    slug: "gpt-5".into(),
                    name: "GPT-5".into(),
                }],
            });
    });
    settings.show(Section::Ai);
    settings.click("ai-connect");
    assert_eq!(settings.script.count::<calls::AiConnect>(), 1);
    assert!(!settings.asking(), "registered before: nothing to explain");
    assert!(settings.shows("ai-disconnect"));
    assert!(!settings.shows("ai-connect"));
    let page = settings.page.clone();
    let model = settings.app.cx().update(|cx| {
        page.read(cx)
            .ai_model
            .read(cx)
            .selected_index(cx)
            .map(|index| index.row)
    });
    assert_eq!(model, Some(0), "the account's first model");
    settings.click("ai-disconnect");
    assert_eq!(settings.script.count::<calls::AiDisconnect>(), 1);
    assert!(settings.shows("ai-connect"));
}

