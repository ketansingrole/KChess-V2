//! View preferences (tabs, layouts, toggles): kept by the core (`viewPreferences`), so a page
//! opens as it was left in any app on the profile. Read as fields (`get(cx).watch_tab`), changed
//! one at a time (`set(cx, ViewPreference::WatchTab(…))`, `None` forgets it). Another app's change
//! is taken when it is reported (`profile:changed`), unless this app changed that preference since.

use kchess_contracts::calls;
use kchess_ui::text;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use gpui_kit::{App, Context, Global};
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
            Some(cause) => Err(text::services::a_view_preference_could_not_be(&cause)),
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
    prefs.writes = Some(Writer::start(
        saving,
        text::services::VIEW_PREFERENCES_ARE_CLOSED.as_str(),
        cx,
    ));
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
            if prefs.reads == read {
                prefs.adopt(saved, since);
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
    let prefs = cx.default_global::<Preferences>();
    if change.current(&prefs.values) == change && !prefs.unsaved(change.key()) {
        return;
    }
    change.clone().apply(&mut prefs.values);
    prefs.write(change);
}

pub fn observe<V: 'static, K: PartialEq + 'static>(
    cx: &mut Context<V>,
    read: impl Fn(&ViewPreferences) -> K + 'static,
) {
    let mut shown = read(get(cx));
    cx.observe_global::<Preferences>(move |_, cx| {
        let now = read(get(cx));
        if now != shown {
            shown = now;
            cx.notify();
        }
    })
    .detach();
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
        set(cx, change);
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
        prefs.write(WatchTab(Some(kchess_contracts::types::WatchTab::Tv)));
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
                WatchTab(Some(kchess_contracts::types::WatchTab::Tv)),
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
        prefs.values.watch_tab = Some(kchess_contracts::types::WatchTab::Tv);
        prefs.values.book_page = Some(1);
        let since = prefs.changes;
        prefs.values.studies_tab = Some(kchess_contracts::types::StudiesTab::Device);
        prefs.write(StudiesTab(Some(
            kchess_contracts::types::StudiesTab::Device,
        )));
        let saved = ViewPreferences {
            watch_tab: Some(kchess_contracts::types::WatchTab::Broadcasts),
            studies_tab: Some(kchess_contracts::types::StudiesTab::Lichess),
            chat_open: Some(true),
            ..ViewPreferences::default()
        };
        assert!(prefs.adopt(saved.clone(), since));
        assert_eq!(
            prefs.values.watch_tab,
            Some(kchess_contracts::types::WatchTab::Broadcasts)
        );
        assert_eq!(prefs.values.chat_open, Some(true));
        assert_eq!(
            prefs.values.studies_tab,
            Some(kchess_contracts::types::StudiesTab::Device)
        );
        assert_eq!(prefs.values.book_page, None);
        // A read begun after the change still waits for the write's answer.
        assert!(!prefs.adopt(saved, prefs.changes));
        assert_eq!(
            prefs.values.studies_tab,
            Some(kchess_contracts::types::StudiesTab::Device)
        );
        prefs.writes = None;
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

    struct Reader;

    #[gpui_kit::test]
    fn a_change_notifies_the_views_that_read_it(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.update(|cx| cx.set_global(Preferences::default()));
        let reader = cx.new(|cx| {
            observe(cx, |prefs| prefs.watch_tab);
            Reader
        });
        let notified = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|cx| {
            let notified = std::rc::Rc::clone(&notified);
            cx.observe(&reader, move |_, _| notified.set(notified.get() + 1))
                .detach();
        });
        cx.update(|cx| set(cx, BookPage(Some(3))));
        cx.run_until_parked();
        assert_eq!(notified.get(), 0, "another preference changed");

        cx.update(|cx| set(cx, WatchTab(Some(kchess_contracts::types::WatchTab::Tv))));
        cx.run_until_parked();
        assert_eq!(notified.get(), 1);

        let saved = ViewPreferences {
            watch_tab: Some(kchess_contracts::types::WatchTab::Broadcasts),
            ..ViewPreferences::default()
        };
        cx.update(|cx| {
            let prefs = cx.default_global::<Preferences>();
            let since = prefs.changes;
            prefs.adopt(saved, since)
        });
        cx.run_until_parked();
        assert_eq!(notified.get(), 2, "another app's change");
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
