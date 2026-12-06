//! View preferences (tabs, layouts, toggles): kept by the core (`viewPreferences`), so a page
//! opens as it was left in any app on the profile. Read as fields (`get(cx).watch_tab`), changed
//! one at a time (`set(cx, ViewPreference::WatchTab(…))`, `None` forgets it). Another app's change
//! is taken when it is reported (`profile:changed`), unless this app changed that preference since.

use kchess_contracts::calls;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use gpui_kit::{App, Global};
use kchess_contracts::Level;
use kchess_contracts::types::ProfileArea;
pub use kchess_contracts::types::{ViewPreference, ViewPreferences};

use crate::core::AppCore;
use crate::quit::{BoxedSave, Saved};
use crate::writer::{Store, Writer};

/// The view preferences this app shows, and its writes of them on their way to the core.
#[derive(Default)]
pub struct Preferences {
    values: ViewPreferences,
    /// Preferences whose latest write the core refused, with that write: retried as the app quits.
    failed: Failed,
    /// Writes, sent in order by one writer off the UI thread (`Writer`).
    writes: Option<Writer<ViewPreference>>,
    /// Writes of each preference the core has not answered yet.
    sending: Sending,
    /// Local changes made so far, and the latest one of each preference, so an older read never
    /// undoes it.
    changes: u64,
    changed_at: HashMap<&'static str, u64>,
    /// Reads of the saved preferences started; only the newest one is taken.
    reads: u64,
    /// Whether the profile held any preference when this start first read them (`used`).
    used: bool,
}

type Failed = Arc<Mutex<HashMap<&'static str, (ViewPreference, String)>>>;
type Sending = Arc<Mutex<HashMap<&'static str, usize>>>;

impl Global for Preferences {}

impl Preferences {
    /// The preferences this start read from the core.
    fn read(values: ViewPreferences) -> Preferences {
        Preferences {
            used: values.any_kept,
            values,
            ..Preferences::default()
        }
    }

    /// The core refused the latest write of `key`: the shown value is not what the profile keeps.
    fn unsaved(&self, key: &str) -> bool {
        self.failed
            .lock()
            .is_ok_and(|failed| failed.contains_key(key))
    }

    fn write(&mut self, change: ViewPreference) {
        let key = change.key();
        self.changes += 1;
        self.changed_at.insert(key, self.changes);
        if let Some(writes) = &self.writes
            && writes.send(change)
            && let Ok(mut sending) = self.sending.lock()
        {
            *sending.entry(key).or_default() += 1;
        }
    }

    /// Take the core's preferences read after `since` changes, leaving those this app changed
    /// since then or has still to save. Returns whether any shown preference changed.
    fn adopt(&mut self, saved: ViewPreferences, since: u64) -> bool {
        let mut changed = false;
        for kept in saved.each() {
            let key = kept.key();
            let sending = self
                .sending
                .lock()
                .is_ok_and(|sending| sending.contains_key(key));
            if sending
                || self.unsaved(key)
                || self.changed_at.get(key).is_some_and(|at| *at > since)
                || kept.current(&self.values) == kept
            {
                continue;
            }
            kept.apply(&mut self.values);
            changed = true;
        }
        changed
    }

    /// Every write so far reached the profile, or why one did not.
    fn flushed(&self) -> BoxedSave {
        match &self.writes {
            Some(writes) => writes.flushed(),
            None => Box::pin(async { Ok(()) }),
        }
    }
}

/// The preferences' writes (`Writer`): a refused one is kept until a later write of its
/// preference succeeds, and tried again when the app quits, which reports it if it fails again.
struct Saving<F> {
    failed: Failed,
    sending: Sending,
    save: F,
}

impl<F> Saving<F> {
    fn record(&self, change: ViewPreference, result: Result<(), String>) {
        if let Ok(mut failed) = self.failed.lock() {
            match result {
                Ok(()) => failed.remove(change.key()),
                Err(cause) => failed.insert(change.key(), (change, cause)),
            };
        }
    }
}

impl<F, Fut> Store for Saving<F>
where
    F: Fn(ViewPreference) -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), String>> + Send + 'static,
{
    type Write = ViewPreference;

    async fn write(&mut self, change: ViewPreference) {
        let result = (self.save)(change.clone()).await;
        if let Ok(mut sending) = self.sending.lock()
            && let Some(count) = sending.get_mut(change.key())
        {
            *count -= 1;
            if *count == 0 {
                sending.remove(change.key());
            }
        }
        self.record(change, result);
    }

    async fn flush(&mut self, retry: bool) -> Saved {
        let again: Vec<ViewPreference> = match self.failed.lock() {
            Ok(failed) if retry => failed.values().map(|(change, _)| change.clone()).collect(),
            _ => Vec::new(),
        };
        for change in again {
            let result = (self.save)(change.clone()).await;
            self.record(change, result);
        }
        let cause = self
            .failed
            .lock()
            .ok()
            .and_then(|failed| failed.values().next().map(|(_, cause)| cause.clone()));
        match cause {
            Some(cause) => Err(format!("A view preference could not be saved: {cause}")),
            None => Ok(()),
        }
    }
}

/// Read the saved preferences before the window opens.
#[cfg(any(test, feature = "test-support"))]
pub fn init(cx: &mut App) {
    let values = cx
        .global::<AppCore>()
        .bridge
        .request_now(calls::ViewPreferences {});
    start(values, cx);
}

/// Start from the saved preferences, as the app's startup read them (`startup::check`); ones
/// that could not be read start from the defaults.
pub fn start(values: Result<ViewPreferences, kchess_contracts::CoreError>, cx: &mut App) {
    let values = match values {
        Ok(values) => values,
        Err(cause) => {
            crate::log::write(
                Level::Warn,
                "view-preferences",
                &format!("Loading saved view preferences failed: {}", cause.message),
            );
            ViewPreferences::default()
        }
    };
    let mut prefs = Preferences::read(values);
    let core = cx.global::<AppCore>().clone();
    let saving = Saving {
        failed: Arc::clone(&prefs.failed),
        sending: Arc::clone(&prefs.sending),
        save: move |change: ViewPreference| {
            let key = change.key();
            let save = core.request(calls::SetViewPreference { preference: change });
            async move {
                save.await.map(|_| ()).map_err(|cause| {
                    crate::log::write(
                        Level::Warn,
                        "view-preferences",
                        &format!("Saving a view preference failed: {key} {}", cause.message),
                    );
                    cause.message
                })
            }
        },
    };
    prefs.writes = Some(Writer::start(saving, "View preferences are closed", cx));
    cx.set_global(prefs);
    crate::quit::on_quit(cx, |cx| {
        cx.try_global::<Preferences>().map(Preferences::flushed)
    });
    crate::core::on_profile_change(cx, &[ProfileArea::ViewPreferences], reload);
}

/// Read the saved preferences again: another app changed them, or this one reconnected.
fn reload(cx: &mut App) {
    let prefs = cx.default_global::<Preferences>();
    prefs.reads += 1;
    let (read, since) = (prefs.reads, prefs.changes);
    let saved = cx.global::<AppCore>().request(calls::ViewPreferences {});
    cx.spawn(async move |cx| {
        let saved = match saved.await {
            Ok(saved) => saved,
            Err(cause) => {
                return crate::log::write(
                    Level::Warn,
                    "view-preferences",
                    &format!("Reading view preferences failed: {}", cause.message),
                );
            }
        };
        cx.update(|cx| {
            let prefs = cx.default_global::<Preferences>();
            if prefs.reads == read && prefs.adopt(saved, since) {
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

/// The preferences: a field is `None` until it is chosen, or when what is kept is unreadable,
/// where the page's default applies.
pub fn get(cx: &App) -> &ViewPreferences {
    static NONE: LazyLock<ViewPreferences> = LazyLock::new(ViewPreferences::default);
    cx.try_global::<Preferences>()
        .map_or(&*NONE, |prefs| &prefs.values)
}

/// Whether any preference was saved on this profile: it was in use before this start. Read as
/// this start first read them, so what it saves since (an earlier release's files moved in,
/// where the window was left) does not count.
pub fn used(cx: &App) -> bool {
    cx.try_global::<Preferences>()
        .is_some_and(|prefs| prefs.used)
}

/// Remember a preference for every KChess app on this profile, or forget it (`None`): its
/// default applies again. Choosing the shown value again writes it again when the core refused it.
pub fn set(cx: &mut App, change: ViewPreference) {
    if store(cx, change) {
        // Views read preferences while rendering without observing them; a cached one shows the
        // change only when the windows redraw past their caches.
        cx.refresh_windows();
    }
}

/// Remember a preference no view draws from (where the window was left): as `set`, without
/// redrawing every window.
pub fn keep(cx: &mut App, change: ViewPreference) {
    store(cx, change);
}

/// Store `change` unless it is already kept; whether it changed.
fn store(cx: &mut App, change: ViewPreference) -> bool {
    let prefs = cx.default_global::<Preferences>();
    if change.current(&prefs.values) == change && !prefs.unsaved(change.key()) {
        return false;
    }
    change.clone().apply(&mut prefs.values);
    prefs.write(change);
    true
}

/// Move a setting an earlier release kept in its own profile file into its preference, once:
/// `read` turns the file's text into the change (`None` when it is damaged). A file there was
/// written by an earlier release after the preference (one opened on the profile again), so it
/// wins. Read before the window opens; the file goes once the profile kept the value. It went at
/// once, while the value was only on its way: a quit before it arrived lost both.
#[track_caller]
pub fn take_file(cx: &mut App, file: &Path, read: impl FnOnce(&str) -> Option<ViewPreference>) {
    crate::slow_calls::call("an earlier release's profile file (prefs::take_file)");
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return,
        Err(cause) => {
            crate::log::write(
                Level::Warn,
                "view-preferences",
                &format!("{} unreadable: {cause}", file.display()),
            );
            return;
        }
    };
    if let Some(change) = read(&text) {
        keep(cx, change);
    }
    let kept = cx.try_global::<Preferences>().map(Preferences::flushed);
    let file = file.to_path_buf();
    cx.spawn(async move |cx| {
        if let Some(kept) = kept
            && let Err(cause) = kept.await
        {
            // Taken again at the next start.
            return crate::log::write(
                Level::Warn,
                "view-preferences",
                &format!("{} kept: its value was not saved: {cause}", file.display()),
            );
        }
        let removed = gpui_kit::AppContext::background_spawn(&*cx, {
            let file = file.clone();
            async move { std::fs::remove_file(file) }
        })
        .await;
        if let Err(cause) = removed {
            crate::log::write(
                Level::Warn,
                "view-preferences",
                &format!("{} not removed: {cause}", file.display()),
            );
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use ViewPreference::{AnalysisLines, BookPage, PuzzleMode, StudiesTab, WatchTab};
    use futures::executor::LocalPool;
    use futures::task::LocalSpawnExt as _;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// A refused write (a set, then a forget) was dropped: the core never heard of it again, and
    /// quitting reported success. It is kept, tried again at quit once the core recovers, and a
    /// later write of the key replaces it.
    #[test]
    fn refused_writes_are_retried_at_quit_until_the_profile_keeps_them() {
        let refuse = Arc::new(AtomicBool::new(true));
        let stored = Arc::new(Mutex::new(Vec::<ViewPreference>::new()));
        let failed = Failed::default();
        let (writes, queue) = Writer::queued("closed");
        let mut pool = LocalPool::new();
        let saving = Saving {
            failed: Arc::clone(&failed),
            sending: Sending::default(),
            save: {
                let refuse = Arc::clone(&refuse);
                let stored = Arc::clone(&stored);
                move |change| {
                    let result = if refuse.load(Ordering::SeqCst) {
                        Err("disk full".to_string())
                    } else {
                        stored.lock().unwrap().push(change);
                        Ok(())
                    };
                    async move { result }
                }
            },
        };
        pool.spawner()
            .spawn_local(crate::writer::write_in_order(saving, queue))
            .unwrap();
        let mut prefs = Preferences {
            failed: Arc::clone(&failed),
            writes: Some(writes),
            ..Preferences::default()
        };
        prefs.write(WatchTab(Some("games".into())));
        prefs.write(PuzzleMode(None));
        prefs.write(BookPage(Some(1)));
        pool.run_until_stalled();
        assert!(prefs.unsaved("kchess:watch-tab") && prefs.unsaved("kchess:puzzle-mode"));
        let quit = pool.run_until(prefs.flushed());
        assert!(quit.unwrap_err().contains("disk full"));

        refuse.store(false, Ordering::SeqCst);
        // A later write of a key replaces its refused one.
        prefs.write(BookPage(Some(2)));
        pool.run_until_stalled();
        assert!(!prefs.unsaved("kchess:book-page"));
        assert_eq!(pool.run_until(prefs.flushed()), Ok(()));
        let mut kept = stored.lock().unwrap().clone();
        kept.sort_by_key(ViewPreference::key);
        assert_eq!(
            kept,
            [
                BookPage(Some(2)),
                PuzzleMode(None),
                WatchTab(Some("games".into())),
            ]
        );
        assert!(failed.lock().unwrap().is_empty());
        prefs.writes = None;
    }

    /// Another app's change stayed unseen until restart. It is taken, except where this app
    /// changed the preference after the read began or has a write still unanswered.
    #[test]
    fn takes_another_apps_preferences_but_keeps_newer_local_changes() {
        let (writes, _queue) = Writer::queued("closed");
        let mut prefs = Preferences {
            writes: Some(writes),
            ..Preferences::default()
        };
        prefs.values.watch_tab = Some("games".into());
        prefs.values.book_page = Some(1);
        let since = prefs.changes;
        prefs.values.studies_tab = Some("local".into());
        prefs.write(StudiesTab(Some("local".into())));
        let saved = ViewPreferences {
            watch_tab: Some("studies".into()),
            studies_tab: Some("older".into()),
            chat_open: Some(true),
            ..ViewPreferences::default()
        };
        assert!(prefs.adopt(saved.clone(), since));
        assert_eq!(prefs.values.watch_tab.as_deref(), Some("studies"));
        assert_eq!(prefs.values.chat_open, Some(true));
        assert_eq!(prefs.values.studies_tab.as_deref(), Some("local"));
        assert_eq!(prefs.values.book_page, None);
        // A read begun after the change still waits for the write's answer.
        assert!(!prefs.adopt(saved, prefs.changes));
        assert_eq!(prefs.values.studies_tab.as_deref(), Some("local"));
        prefs.writes = None;
    }

    /// A view that reads a preference while rendering, counting its renders.
    struct Reader {
        renders: std::rc::Rc<std::cell::Cell<u32>>,
        shown: std::rc::Rc<std::cell::Cell<usize>>,
    }

    impl gpui_kit::Render for Reader {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            self.renders.set(self.renders.get() + 1);
            self.shown.set(get(cx).analysis_lines.unwrap_or(0));
            gpui_kit::div()
        }
    }

    /// Holds the reader as a cached view, as the shell holds the page and pages hold the board.
    struct Holder(gpui_kit::Entity<Reader>);

    impl gpui_kit::Render for Holder {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::{ParentElement as _, Styled as _};
            let mut style = gpui_kit::StyleRefinement::default();
            style.size.width = Some(gpui_kit::relative(1.).into());
            style.size.height = Some(gpui_kit::relative(1.).into());
            gpui_kit::div()
                .size_full()
                .child(self.0.clone().cached(style))
        }
    }

    /// Views read preferences without observing them; once they are cached, a changed
    /// preference showed only after something else redrew them (a page tab stayed on the old one).
    #[gpui_kit::test]
    fn a_changed_preference_reaches_cached_views(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.update(|cx| cx.set_global(Preferences::default()));
        let renders = std::rc::Rc::new(std::cell::Cell::new(0));
        let shown = std::rc::Rc::new(std::cell::Cell::new(usize::MAX));
        let reader = cx.new(|_| Reader {
            renders: renders.clone(),
            shown: shown.clone(),
        });
        let window = cx.add_window(|_, _| Holder(reader));
        let draw = |cx: &mut gpui_kit::TestAppContext| {
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, cx| window.draw(cx).clear(cx))
                .unwrap();
        };
        draw(cx);
        assert_eq!(shown.get(), 0);

        // The holder redrawing alone reuses the cached reader.
        let before = renders.get();
        window.update(cx, |_, _, cx| cx.notify()).unwrap();
        draw(cx);
        assert_eq!(renders.get(), before, "the cached reader drew again");

        cx.update(|cx| set(cx, AnalysisLines(Some(5))));
        draw(cx);
        assert_eq!(shown.get(), 5);

        cx.update(|cx| set(cx, AnalysisLines(None)));
        draw(cx);
        assert_eq!(shown.get(), 0);

        // The value already shown, set again, redraws nothing.
        cx.update(|cx| set(cx, AnalysisLines(Some(7))));
        draw(cx);
        let before = renders.get();
        cx.update(|cx| set(cx, AnalysisLines(Some(7))));
        draw(cx);
        assert_eq!(renders.get(), before, "an unchanged preference redrew");

        // One no view draws from (where the window was left) is kept without redrawing.
        cx.update(|cx| keep(cx, BookPage(Some(3))));
        draw(cx);
        assert_eq!(renders.get(), before, "a kept preference redrew");
        assert_eq!(cx.update(|cx| get(cx).book_page), Some(3));
    }

    /// A profile counts as used from what this start read, not from what it saved since (the
    /// window's place, kept as it opens, made a new profile look used and show release notes).
    #[gpui_kit::test]
    fn a_profile_is_used_by_what_this_start_read(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Preferences::read(ViewPreferences::default()));
            keep(cx, BookPage(Some(1)));
            assert!(!used(cx));
            let saved = ViewPreferences {
                watch_tab: Some("games".into()),
                any_kept: true,
                ..ViewPreferences::default()
            };
            cx.set_global(Preferences::read(saved));
            assert!(used(cx));
            assert_eq!(get(cx).watch_tab.as_deref(), Some("games"));
            // Kept preferences this release cannot read count too: the profile was in use.
            let unread = ViewPreferences::from_stored(
                serde_json::json!({ "kchess:from-a-later-release": 1 })
                    .as_object()
                    .expect("an object"),
            );
            cx.set_global(Preferences::read(unread));
            assert!(used(cx));
        });
    }

    /// The app starts with what the core keeps, and its changes reach the core.
    #[gpui_kit::test]
    fn the_preferences_are_read_from_the_core_and_saved_to_it(cx: &mut gpui_kit::TestAppContext) {
        let _core = cx.update(crate::tests::start_core);
        let core = cx.update(|cx| cx.global::<AppCore>().bridge.clone());
        core.request_now(calls::SetViewPreference {
            preference: StudiesTab(Some("games".into())),
        })
        .expect("saved");
        cx.update(init);
        cx.update(|cx| {
            assert_eq!(get(cx).studies_tab.as_deref(), Some("games"));
            assert!(used(cx));
            set(cx, StudiesTab(Some("studies".into())));
        });
        let flushed = cx.update(|cx| cx.global::<Preferences>().flushed());
        cx.executor().allow_parking();
        assert_eq!(cx.foreground_executor().block_test(flushed), Ok(()));
        let saved = core
            .request_now(calls::ViewPreferences {})
            .expect("the preferences");
        assert_eq!(saved.studies_tab.as_deref(), Some("studies"));
    }

    /// A file that is not there is no trouble; one that cannot be read is logged and left.
    #[gpui_kit::test]
    fn only_a_file_that_cannot_be_read_is_logged(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().expect("a folder");
        // The process's log, in the tests' folder that outlives this test: starting it here, in
        // `dir`, sent every later test's lines to a folder deleted when this one ended.
        crate::tests::logged();
        let missing = dir.path().join("missing-old-setting.json");
        // A folder where the file should be: there, but not readable as text.
        let unreadable = dir.path().join("unreadable-old-setting.json");
        std::fs::create_dir(&unreadable).expect("the folder");
        let read = |text: &str| Some(AnalysisLines(Some(text.parse().ok()?)));
        cx.update(|cx| {
            cx.set_global(Preferences::default());
            take_file(cx, &missing, read);
            take_file(cx, &unreadable, read);
            assert_eq!(get(cx).analysis_lines, None);
        });
        let log = crate::log::read().join("");
        assert!(!log.contains("missing-old-setting"), "{log}");
        assert!(
            log.contains("unreadable-old-setting.json unreadable"),
            "{log}"
        );
        assert!(unreadable.exists());
    }

    /// An earlier release's file becomes the preference, wins over one saved before it, and is
    /// removed; a damaged one is removed without changing anything.
    #[gpui_kit::test]
    fn an_earlier_releases_file_becomes_the_preference_once(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().expect("a folder");
        let file = dir.path().join("old.json");
        let read = |text: &str| Some(AnalysisLines(Some(text.parse().ok()?)));
        cx.update(|cx| {
            cx.set_global(Preferences::default());
            set(cx, AnalysisLines(Some(1)));
            take_file(cx, &file, read);
            assert_eq!(get(cx).analysis_lines, Some(1), "no file changes nothing");

            std::fs::write(&file, "2").expect("the file");
            take_file(cx, &file, read);
            assert_eq!(get(cx).analysis_lines, Some(2));
        });
        cx.run_until_parked();
        assert!(!file.exists());
        cx.update(|cx| {
            std::fs::write(&file, "damaged").expect("the file");
            take_file(cx, &file, read);
            assert_eq!(get(cx).analysis_lines, Some(2));
        });
        cx.run_until_parked();
        assert!(!file.exists());
    }

    /// An earlier release's file stays until the profile kept its value: it was removed as the
    /// value set off, and a quit before it arrived lost the setting. Taken again next start.
    #[gpui_kit::test]
    fn an_earlier_releases_file_stays_until_its_value_is_saved(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().expect("a folder");
        let file = dir.path().join("old.json");
        std::fs::write(&file, "2").expect("the file");
        let failed = Failed::default();
        let (writes, queue) = Writer::queued("closed");
        let saving = Saving {
            failed: Arc::clone(&failed),
            sending: Sending::default(),
            save: |_change| async { Err::<(), _>("disk full".to_string()) },
        };
        cx.foreground_executor()
            .spawn(crate::writer::write_in_order(saving, queue))
            .detach();
        cx.update(|cx| {
            cx.set_global(Preferences {
                failed,
                writes: Some(writes),
                ..Preferences::default()
            });
            take_file(cx, &file, |text| {
                Some(AnalysisLines(Some(text.parse().ok()?)))
            });
        });
        cx.run_until_parked();
        assert!(file.exists(), "kept for the next start");
    }
}
