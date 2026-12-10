//! A page's unfinished session (Play with computer, Over the board, the analysis board): read
//! off the UI thread to resume it, then saved shortly after each change, and before the app
//! quits, through the played games' ordered writer (`played.rs`).
//!
//! Nothing is saved before the session is read, so a slow read never has the page's fresh start
//! replace the saved game. A read that fails is said on the page and keeps the profile's session
//! as it is, until the player starts a game of their own (`SessionSaver::open`).

use std::time::Duration;

use gpui_kit::*;
use kchess_contracts::types::{SessionDocument, SessionKind, Sessions};
use kchess_contracts::{CoreError, Level, calls};
use kchess_ui::text;

use crate::core::AppCore;
use crate::played::PlayedHandle;

/// Saves wait this long for more changes.
pub const SAVE_DELAY: Duration = Duration::from_millis(150);

/// A page that keeps an unfinished session.
pub trait Resumes: Sized + 'static {
    fn saver(&mut self) -> &mut SessionSaver<Self>;

    /// The session to save now.
    fn snapshot(&mut self, cx: &mut Context<Self>) -> SessionDocument;

    /// The saved sessions were read: its own and its places in Game history, each none when
    /// there is none; `None` when the read failed, which the saver says on the page.
    fn resume(&mut self, saved: Option<Sessions>, window: &mut Window, cx: &mut Context<Self>);
}

/// Where the read of the saved session is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Resume {
    Reading,
    /// Read (or replaced by a game the player started): changes are saved.
    Ready,
    /// The read failed, for this reason: nothing is saved over the profile's session.
    Failed(String),
}

/// What the reads' answers mean for the page: the sessions to resume, or why there are none to
/// trust. A failed read is never taken for an empty profile.
pub(crate) fn resumed(
    reads: Vec<(SessionKind, Result<Option<SessionDocument>, CoreError>)>,
) -> Result<Sessions, String> {
    let mut sessions = Sessions::default();
    for (kind, read) in reads {
        let session =
            read.map_err(|cause| text::board::your_unfinished_game_could_not_be(&cause.message))?;
        if let Some(session) = session {
            sessions.insert(kind, session);
        }
    }
    Ok(sessions)
}

type Waiting<V> = Box<dyn FnOnce(&mut V, &mut Window, &mut Context<V>)>;

pub struct SessionSaver<V> {
    kind: SessionKind,
    state: Resume,
    save: Option<Task<()>>,
    /// Work that needs the saved session, run once it is read.
    waiting: Vec<Waiting<V>>,
    /// The session as the page showed it once read, then as last saved: quitting saves only a
    /// page changed since, so an idle window never replaces a game continued elsewhere.
    saved: Option<SessionDocument>,
}

impl<V: Resumes> SessionSaver<V> {
    /// Read the `kind` session for page `V`, and the `also` sessions it resumes with (its places
    /// in Game history); the page resumes them once read. Its changes are saved as `kind` from
    /// then on, and before the app quits.
    pub fn start(
        kind: SessionKind,
        also: &[SessionKind],
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Self {
        let core = cx.global::<AppCore>();
        let reads: Vec<_> = std::iter::once(kind)
            .chain(also.iter().copied())
            .map(|kind| {
                let read = core.request(calls::Session { kind });
                async move { (kind, read.await) }
            })
            .collect();
        // gpui-lints: allow(unguarded_answer) read once, as the view is built: no later read can overtake it
        cx.spawn_in(window, async move |this, cx| {
            let reads = futures::future::join_all(reads).await;
            let own = reads
                .iter()
                .find(|(read, _)| *read == kind)
                .and_then(|(_, read)| read.as_ref().ok().cloned());
            let read = resumed(reads);
            this.update_in(cx, |this, window, cx| {
                cx.global::<PlayedHandle>()
                    .0
                    .read(cx)
                    .read_session(kind, read.is_ok().then_some(own).flatten());
                let saved = match read {
                    Ok(saved) => {
                        this.saver().state = Resume::Ready;
                        Some(saved)
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "library",
                            &format!("{}: {cause}", kind.as_str()),
                        );
                        this.saver().state = Resume::Failed(cause);
                        None
                    }
                };
                this.resume(saved, window, cx);
                if this.saver().loaded() {
                    let shown = this.snapshot(cx);
                    this.saver().saved = Some(shown);
                }
                Self::run_waiting(this, window, cx);
            })
            .ok();
        })
        .detach();
        let page = cx.entity().downgrade();
        crate::quit::on_quit(cx, move |cx| {
            let page = page.upgrade()?;
            Some(page.update(cx, Self::save_before_quit))
        });
        SessionSaver {
            kind,
            state: Resume::Reading,
            save: None,
            waiting: Vec::new(),
            saved: None,
        }
    }

    /// The saved session has been read, and changes are saved.
    pub fn loaded(&self) -> bool {
        self.state == Resume::Ready
    }

    /// Back to before the read, as on a profile slow to answer. The test answers it (`answer`)
    /// before it ends: quitting waits for the read, as for a real one.
    #[cfg(any(test, feature = "test-support"))]
    pub fn forget(&mut self) {
        self.state = Resume::Reading;
    }

    /// The read after `forget` answers now, with nothing to resume: the work waiting runs.
    #[cfg(any(test, feature = "test-support"))]
    pub fn answer(this: &mut V, window: &mut Window, cx: &mut Context<V>) {
        this.saver().state = Resume::Ready;
        Self::run_waiting(this, window, cx);
    }

    /// The work that waited for the read, now it is done.
    fn run_waiting(this: &mut V, window: &mut Window, cx: &mut Context<V>) {
        let waiting = std::mem::take(&mut this.saver().waiting);
        for work in waiting {
            work(this, window, cx);
        }
        cx.notify();
    }

    /// Why the saved session could not be read, while that stands.
    pub(crate) fn failure(&self) -> Option<&str> {
        match &self.state {
            Resume::Failed(cause) => Some(cause),
            _ => None,
        }
    }

    /// What the page says of its saving: a session it could not read, a save that failed.
    pub fn problems(&self, cx: &App) -> Vec<SharedString> {
        let saving = cx
            .global::<PlayedHandle>()
            .0
            .read(cx)
            .error
            .as_ref()
            .map(|cause| SharedString::from(text::board::automatic_saving(cause)));
        self.failure()
            .map(|cause| SharedString::from(cause.to_string()))
            .into_iter()
            .chain(saving)
            .collect()
    }

    /// The player starts a game of their own: after a failed read, it is saved from now on.
    pub fn open(&mut self) {
        if matches!(self.state, Resume::Failed(_)) {
            self.state = Resume::Ready;
        }
    }

    /// Run `work` once the saved session is read: now, if it has been.
    pub fn when_read(
        this: &mut V,
        work: impl FnOnce(&mut V, &mut Window, &mut Context<V>) + 'static,
        window: &mut Window,
        cx: &mut Context<V>,
    ) {
        if this.saver().state == Resume::Reading {
            this.saver().waiting.push(Box::new(work));
        } else {
            work(this, window, cx);
        }
    }

    /// The page changed: save it shortly.
    pub fn changed(this: &mut V, cx: &mut Context<V>) {
        if !this.saver().loaded() {
            return;
        }
        this.saver().save = Some(kchess_ui_app::timer::after(SAVE_DELAY, cx, |this, cx| {
            Self::write_now(this, cx)
        }));
    }

    /// Save the page before the app quits. One whose session is still being read saves once the
    /// read is in: what the player did meanwhile is kept (`Resumes::resume`), and was lost when
    /// the app quit first (2026-11-20). One whose read failed saves nothing over the profile's.
    fn save_before_quit(this: &mut V, cx: &mut Context<V>) -> crate::quit::BoxedSave {
        if this.saver().state != Resume::Reading {
            Self::write_if_changed(this, cx);
            return cx.global::<PlayedHandle>().0.read(cx).flushed();
        }
        let (done, read) = futures::channel::oneshot::channel();
        this.saver().waiting.push(Box::new(move |this, _, cx| {
            Self::write_now(this, cx);
            // The quit no longer waits when the app closed without it: nothing to tell.
            done.send(cx.global::<PlayedHandle>().0.read(cx).flushed())
                .ok();
        }));
        Box::pin(async move {
            match read.await {
                Ok(flushed) => flushed.await,
                // The page closed before its read was in: it had nothing it could save.
                Err(_) => Ok(()),
            }
        })
    }

    /// Save the page now, after the writes sent before it.
    pub(crate) fn write_now(this: &mut V, cx: &mut Context<V>) {
        if !this.saver().loaded() {
            return;
        }
        let snapshot = this.snapshot(cx);
        Self::send(this, snapshot, cx);
    }

    /// Save the page if it changed since it was read or last saved.
    fn write_if_changed(this: &mut V, cx: &mut Context<V>) {
        if !this.saver().loaded() {
            return;
        }
        let snapshot = this.snapshot(cx);
        if this.saver().save.is_none() && this.saver().saved.as_ref() == Some(&snapshot) {
            return;
        }
        Self::send(this, snapshot, cx);
    }

    fn send(this: &mut V, snapshot: SessionDocument, cx: &mut Context<V>) {
        this.saver().save = None;
        this.saver().saved = Some(snapshot.clone());
        let kind = this.saver().kind;
        cx.global::<PlayedHandle>()
            .0
            .read(cx)
            .save_session(kind, snapshot);
    }
}

#[cfg(test)]
mod tests {
    use super::resumed;
    use kchess_contracts::CoreError;
    use kchess_contracts::types::{HistoryKind, SessionDocument, SessionKind};
    use kchess_domain::games::archive::Identity;
    use kchess_domain::games::local::LocalGame;

    /// A session that could not be read is not an empty profile: the page says so, rather than
    /// starting a new game over the saved one.
    #[test]
    fn a_failed_read_is_not_a_fresh_start() {
        let mut game = LocalGame::resume(None, 0.).expect("a new game");
        game.play("e2e4", 1.);
        let local = game.session(1.);
        let mut read = resumed(vec![
            (
                SessionKind::Local,
                Ok(Some(SessionDocument::Local(local.clone()))),
            ),
            (SessionKind::ArchiveBoard, Ok(None)),
        ])
        .expect("both read");
        assert_eq!(read.local.take(), Some(local));
        assert_eq!(read.take_identity(HistoryKind::Board), None);
        assert_eq!(read.take_identity(HistoryKind::Clock), None);
        let identity = Identity {
            id: "g".into(),
            started_at: 5.,
        };
        let mut read = resumed(vec![(
            SessionKind::ArchiveClock,
            Ok(Some(SessionDocument::Archive(identity.clone()))),
        )])
        .expect("read");
        assert_eq!(read.take_identity(HistoryKind::Clock), Some(identity));
        let failed = resumed(vec![
            (SessionKind::Local, Ok(None)),
            (
                SessionKind::ArchiveBoard,
                Err(CoreError::new(kchess_contracts::said::Said::data(
                    "the profile is locked",
                ))),
            ),
        ]);
        assert_eq!(
            failed.err().as_deref(),
            Some("Your unfinished game could not be read: the profile is locked")
        );
    }
}
