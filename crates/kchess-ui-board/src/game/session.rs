use std::time::Duration;

use gpui_kit::*;
use kchess_contracts::types::{SessionDocument, SessionKind, Sessions};
use kchess_contracts::{CoreError, Level, calls};
use kchess_ui::text;

use crate::core::AppCore;
use crate::played::PlayedHandle;

pub const SAVE_DELAY: Duration = Duration::from_millis(150);

pub trait Resumes: Sized + 'static {
    fn saver(&mut self) -> &mut SessionSaver<Self>;

    fn snapshot(&mut self, cx: &mut Context<Self>) -> SessionDocument;

    fn resume(&mut self, saved: Option<Sessions>, window: &mut Window, cx: &mut Context<Self>);
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Resume {
    Reading,
    Ready,
    Failed(String),
}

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
    waiting: Vec<Waiting<V>>,
    saved: Option<SessionDocument>,
}

impl<V: Resumes> SessionSaver<V> {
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

    pub fn loaded(&self) -> bool {
        self.state == Resume::Ready
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn forget(&mut self) {
        self.state = Resume::Reading;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn answer(this: &mut V, window: &mut Window, cx: &mut Context<V>) {
        this.saver().state = Resume::Ready;
        Self::run_waiting(this, window, cx);
    }

    fn run_waiting(this: &mut V, window: &mut Window, cx: &mut Context<V>) {
        let waiting = std::mem::take(&mut this.saver().waiting);
        for work in waiting {
            work(this, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn failure(&self) -> Option<&str> {
        match &self.state {
            Resume::Failed(cause) => Some(cause),
            _ => None,
        }
    }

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

    pub fn open(&mut self) {
        if matches!(self.state, Resume::Failed(_)) {
            self.state = Resume::Ready;
        }
    }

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

    pub fn changed(this: &mut V, cx: &mut Context<V>) {
        if !this.saver().loaded() {
            return;
        }
        this.saver().save = Some(kchess_ui_app::timer::after(SAVE_DELAY, cx, |this, cx| {
            Self::write_now(this, cx)
        }));
    }

    fn save_before_quit(this: &mut V, cx: &mut Context<V>) -> crate::quit::BoxedSave {
        if this.saver().state != Resume::Reading {
            Self::write_if_changed(this, cx);
            return cx.global::<PlayedHandle>().0.read(cx).flushed();
        }
        let (done, read) = futures::channel::oneshot::channel();
        this.saver().waiting.push(Box::new(move |this, _, cx| {
            Self::write_now(this, cx);
            done.send(cx.global::<PlayedHandle>().0.read(cx).flushed())
                .ok();
        }));
        Box::pin(async move {
            match read.await {
                Ok(flushed) => flushed.await,
                Err(_) => Ok(()),
            }
        })
    }

    pub(crate) fn write_now(this: &mut V, cx: &mut Context<V>) {
        if !this.saver().loaded() {
            return;
        }
        let snapshot = this.snapshot(cx);
        Self::send(this, snapshot, cx);
    }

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
