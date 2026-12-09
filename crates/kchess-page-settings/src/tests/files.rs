//! What Settings asks the system's file dialogs for: the diagnostics and voice history saved
//! where the player chooses, and an engine file chosen.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use kchess_contracts::calls;
use kchess_contracts::types::EngineStatus;

use super::{Section, Settings, engine_status, open, open_with};

/// A folder of the test's own, removed when it ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let path =
            std::env::temp_dir().join(format!("kchess-settings-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder");
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn diagnostics_note(settings: &mut Settings) -> Option<String> {
    let page = settings.page.clone();
    settings
        .app
        .cx()
        .update(|cx| page.read(cx).exports.diagnostics_note.clone())
        .map(|note| note.to_string())
}

/// Export diagnostics asks where to save them and saves this build's facts there; cancelled, it
/// says nothing.
#[gpui_kit::test]
fn diagnostics_are_saved_where_chosen(cx: &mut gpui_kit::TestAppContext) {
    let folder = Folder::new("diagnostics");
    let file = folder.0.join("diagnostics.json");
    let mut settings = open(cx);
    settings.show(Section::Storage);
    settings.click("data-diagnostics");
    assert!(settings.app.cx().did_prompt_for_new_path());
    settings.app.cx().simulate_new_path_selection(|_| None);
    settings.drawn(|_, _| ());
    assert_eq!(diagnostics_note(&mut settings), None, "cancelled");

    settings.click("data-diagnostics");
    let chosen = file.clone();
    settings
        .app
        .cx()
        .simulate_new_path_selection(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    assert_eq!(
        diagnostics_note(&mut settings).as_deref(),
        Some("Diagnostics exported")
    );
    let saved = std::fs::read_to_string(&file).expect("the diagnostics");
    let report: serde_json::Value = serde_json::from_str(&saved).expect("JSON");
    assert_eq!(report["client"], "gpui");
    assert!(report["logs"].is_array());
}

#[gpui_kit::test]
fn settings_are_backed_up_and_restored_from_files_chosen(cx: &mut gpui_kit::TestAppContext) {
    let folder = Folder::new("backup");
    let file = folder.0.join("kchess-settings.json");
    let mut settings = open(cx);
    settings.script.answer::<calls::SettingsExport>(());
    settings.show(Section::Storage);
    settings.click("data-back-up-settings");
    let chosen = file.clone();
    settings
        .app
        .cx()
        .simulate_new_path_selection(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    let exported = settings.script.calls::<calls::SettingsExport>();
    assert_eq!(
        exported[0][0].as_str(),
        Some(file.to_string_lossy().as_ref())
    );
    assert!(settings.shows("show-in-folder"));

    let restored = kchess_contracts::defaults::default_settings().expect("defaults");
    settings.script.answer::<calls::SettingsImport>(restored);
    settings.click("data-restore-settings");
    settings.app.cx().run_until_parked();
    assert!(settings.app.cx().did_prompt_for_paths());
    let chosen = vec![file.clone()];
    settings
        .app
        .cx()
        .simulate_path_prompt_response(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    assert_eq!(settings.script.count::<calls::SettingsImport>(), 1);

    settings
        .script
        .fail::<calls::SettingsImport>("That file is not a KChess settings backup.");
    settings.click("data-restore-settings");
    settings.app.cx().run_until_parked();
    let chosen = vec![file.clone()];
    settings
        .app
        .cx()
        .simulate_path_prompt_response(move |_| Some(chosen));
    settings.drawn(|_, _| ());
    let note = settings.app.cx().update({
        let page = settings.page.clone();
        move |cx| page.read(cx).exports.backup_note.clone()
    });
    assert_eq!(
        note.as_deref(),
        Some("That file is not a KChess settings backup.")
    );
}
