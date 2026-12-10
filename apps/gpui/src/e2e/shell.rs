//! The window and its sidebar.

use super::Harness;
use gpui_kit::test::TestQueryExt as _;

/// Quitting during a real-time Lichess game asks first: its clock keeps running on Lichess.
#[gpui_kit::test]
fn quitting_during_a_live_game_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.wait_for("the startup check to finish", |_, cx| {
        crate::online::handle(cx).read(cx).phase != crate::online::Phase::Checking
    });
    // The phase is set where the key is pressed: a later snapshot of the core's replaces it.
    app.with_window(|window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        crate::online::handle(cx).update(cx, |online, cx| {
            online.set_phase(kchess_domain::online_game::model::GamePhase::Playing, cx)
        });
        assert!(crate::online::handle(cx).read(cx).live_game_on(), "on");
        window.press("secondary-q", cx);
    });
    app.cx.run_until_parked();
    assert!(app.cx.has_pending_prompt(), "asked before quitting");
    app.cx.simulate_prompt_answer("Cancel");
    app.cx.run_until_parked();
    assert!(!app.cx.has_pending_prompt());
    // Still open.
    app.open("Home");
    app.find("home-play");
}
#[gpui_kit::test]
fn the_top_bar_names_the_page_and_goes_back_and_forward(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let title = |app: &mut Harness| app.find("page-title").label().map(str::to_string);
    assert_eq!(title(&mut app).as_deref(), Some("Home"));
    assert!(!app.enabled("go-back"));
    app.open("Puzzles");
    app.wait_for("the title to name the page and its tab", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window
            .try_find("page-title")
            .and_then(|title| title.label().map(|label| label.starts_with("Puzzles › ")))
            .unwrap_or(false)
    });
    assert!(app.enabled("go-back"));
    app.click("go-back");
    app.wait_for_page(crate::pages::Page::Dashboard);
    assert_eq!(title(&mut app).as_deref(), Some("Home"));
    assert!(app.enabled("go-forward"));
    app.click("go-forward");
    app.wait_for_page(crate::pages::Page::Puzzles);
}

#[gpui_kit::test]
fn help_opens_at_an_article_quick_pick_finds(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.press("secondary-k");
    app.type_text("?storm");
    super::palette::wait_for_first(&mut app, "Puzzles: Train, Storm, Streak and Rush");
    app.press("enter");
    app.wait_for("the puzzles article", |window, _| {
        use gpui_kit::test::TestWindowExt as _;
        window.try_find("help-article").is_some_and(|article| {
            article.label() == Some("Puzzles: Train, Storm, Streak and Rush")
        })
    });
}

#[gpui_kit::test]
fn the_close_key_closes_settings_not_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    app.press("secondary-,");
    app.find(super::SETTINGS_SHOWN);
    app.press("secondary-w");
    app.wait_gone(super::SETTINGS_SHOWN);
    let shown = app.cx.update(|cx| crate::shell::current_page(cx));
    assert_eq!(shown, Some(crate::pages::Page::Puzzles));
    assert_eq!(app.cx.update(|cx| cx.windows().len()), 1);
}

#[gpui_kit::test]
fn the_menus_follow_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    let state = |app: &mut Harness| app.cx.update(|cx| crate::menu::menu_state(cx));
    assert_eq!(state(&mut app).page, Some(crate::pages::Page::Puzzles));
    assert!(state(&mut app).sidebar_shown);
    assert!(state(&mut app).can_go_back);
    app.press(if cfg!(target_os = "macos") {
        "ctrl-cmd-s"
    } else {
        "ctrl-b"
    });
    assert!(!state(&mut app).sidebar_shown);
}

#[gpui_kit::test]
fn the_menu_button_lists_the_menus(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    if !crate::primary_menu::SHOWN {
        assert!(!app.shows("primary-menu"));
        return;
    }
    app.press("f10");
    app.wait_for("the menus listed", |window, _| {
        window.try_find_by_label("Help").is_some() && window.try_find_by_label("Edit").is_some()
    });
    app.press("escape");
    app.wait_for("the menus closed", |window, _| {
        window.try_find_by_label("Help").is_none()
    });
}

#[gpui_kit::test]
fn alt_and_a_menus_letter_open_it_and_an_items_letter_chooses_it(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut app = Harness::start(cx);
    if !crate::primary_menu::SHOWN {
        return;
    }
    app.press("alt-h");
    app.wait_for("the Help menu", |window, _| {
        window.try_find_by_label("Keyboard Shortcuts").is_some()
            && window.try_find_by_label("Edit").is_none()
    });
    app.press("s");
    app.wait_for("the shortcuts", |window, cx| {
        use gpui_kit::component::WindowExt as _;
        window.has_active_dialog(cx) && window.try_find_by_label("Keyboard Shortcuts").is_none()
    });
    app.press("escape");
    app.press("f10");
    app.press("v");
    app.wait_for("View from the menus by its letter", |window, _| {
        window.try_find_by_label("Zoom In").is_some()
    });
}

#[gpui_kit::test]
fn every_page_is_reached_from_the_sidebar_the_go_menu_and_quick_pick(
    cx: &mut gpui_kit::TestAppContext,
) {
    use crate::pages::Page;
    let mut app = Harness::start(cx);
    let menus = crate::menu::menus(&crate::menu::MenuState::default());
    let go: Vec<String> = menus
        .iter()
        .filter(|menu| menu.name == "Go")
        .flat_map(|menu| &menu.items)
        .filter_map(|item| match item {
            gpui_kit::MenuItem::Action { name, .. } => Some(name.to_string()),
            _ => None,
        })
        .collect();
    let picked = app.with_window(|_, cx| crate::palette::place_labels(cx));
    let shown_in_groups = crate::shell::nav_groups()
        .iter()
        .map(|(_, pages)| pages.len())
        .sum::<usize>();
    assert_eq!(
        shown_in_groups + Page::MORE.len(),
        Page::in_sidebar().count()
    );
    for page in Page::in_sidebar() {
        let label = page.info().label;
        assert!(
            go.iter().any(|name| name == label),
            "{label} in the Go menu"
        );
        assert!(
            picked.iter().any(|place| place == label),
            "{label} in Quick Pick: {picked:?}"
        );
        app.open(label);
        app.wait_for(label, |_, cx| crate::shell::current_page(cx) == Some(page));
    }
}

#[gpui_kit::test]
fn more_keeps_its_pages_shown_once_opened_and_while_one_is_open(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    let more = crate::shell::nav_groups().len();
    let teams = format!("{more}-5");
    assert!(!app.shows(teams.clone()));
    app.with_window(|window, cx| crate::shell::open(crate::pages::Page::Teams, window, cx));
    assert!(app.shows(teams.clone()), "shown while its page is open");
    app.open("Puzzles");
    assert!(
        !app.shows(teams.clone()),
        "folded again once its page is left"
    );
    app.click(format!("{more}-0"));
    assert!(app.shows(teams.clone()));
    app.open("Puzzles");
    assert!(app.shows(teams), "kept open as chosen");
    let kept = app.with_window(|_, cx| crate::prefs::get(cx).sidebar_more);
    assert_eq!(kept, Some(true));
}

#[gpui_kit::test]
fn an_error_stays_and_is_kept_in_the_notification_centre(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.with_window(|window, cx| {
        kchess_ui_app::notifications::error(
            Some("Could not export the game"),
            "The disk is full.",
            window,
            cx,
        )
    });
    app.wait_for("the error to be kept", |_, cx| {
        crate::notifications::centre::handle(cx)
            .read(cx)
            .entries()
            .iter()
            .any(|entry| entry.title == "Could not export the game")
    });
}

#[gpui_kit::test]
fn f6_moves_between_the_sidebar_and_the_page(cx: &mut gpui_kit::TestAppContext) {
    let mut app = Harness::start(cx);
    app.open("Puzzles");
    let page_has_keys = |app: &mut Harness| {
        app.with_window(|window, cx| crate::shell::page_holds_focus(window, cx))
    };
    assert!(page_has_keys(&mut app));
    app.press("f6");
    assert!(!page_has_keys(&mut app));
    app.press("f6");
    assert!(page_has_keys(&mut app));
}
