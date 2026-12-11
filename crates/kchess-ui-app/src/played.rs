use crate::log::ResultExt as _;
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::{App, AppContext as _, Context, Entity, Global};
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::{ArchivedGame, LibraryId, SessionBase};
use kchess_contracts::types::{Library, PlayedGame, ProfileArea, SessionDocument, SessionKind};
use kchess_ui::text;

use crate::core::{Answer, AppCore, Reads};
use crate::quit::{BoxedSave, Saved};
use crate::writer::{Store, Writer};

enum Write {
    Game(PlayedGame),
    Remove(String),
    Session(SessionKind, SessionDocument),
    Read(SessionKind, Option<Option<SessionDocument>>),
}

impl Write {
    fn key(&self) -> String {
        match self {
            Self::Game(game) => format!("game:{}", game.id),
            Self::Remove(id) => format!("game:{id}"),
            Self::Session(kind, _) | Self::Read(kind, _) => format!("session:{}", kind.as_str()),
        }
    }
}

pub struct PlayedGames {
    games: Vec<PlayedGame>,
    revision: u64,
    pub error: Option<String>,
    writes: Writer<Write>,
    reads: Reads,
}

#[derive(Clone)]
pub struct PlayedHandle(pub Entity<PlayedGames>);

impl Global for PlayedHandle {}

pub fn init(library: &Library, cx: &mut App) {
    let games = library.games.clone();
    let (outcomes, mut failed) = mpsc::unbounded::<Option<String>>();
    let saving = Saving {
        core: cx.global::<AppCore>().clone(),
        refused: Vec::new(),
        failing: false,
        outcomes,
        read: std::collections::BTreeMap::new(),
    };
    let writes = Writer::start(
        saving,
        text::services::THE_GAME_HISTORY_IS_CLOSED.as_str(),
        cx,
    );
    let entity = cx.new(|_| PlayedGames {
        games,
        revision: 0,
        error: None,
        writes,
        reads: Reads::default(),
    });
    cx.spawn({
        let entity = entity.downgrade();
        async move |cx| {
            while let Some(outcome) = failed.next().await {
                entity
                    .update(cx, |this, cx| {
                        if outcome.is_some() {
                            this.reload(cx);
                        }
                        this.error = outcome;
                        cx.notify();
                    })
                    .ok();
            }
        }
    })
    .detach();
    crate::quit::on_quit(cx, {
        let entity = entity.clone();
        move |cx| Some(entity.read(cx).flushed())
    });
    crate::core::on_profile_change(cx, &[ProfileArea::PlayedGames], {
        let entity = entity.downgrade();
        move |cx| {
            entity.update(cx, |games, cx| games.reload(cx)).ok();
        }
    });
    cx.set_global(PlayedHandle(entity));
}

struct Saving {
    core: AppCore,
    refused: Vec<(Write, String)>,
    failing: bool,
    outcomes: mpsc::UnboundedSender<Option<String>>,
    read: std::collections::BTreeMap<&'static str, Option<SessionDocument>>,
}

impl Saving {
    async fn send(&mut self, write: Write) {
        let based_on = match &write {
            Write::Read(kind, read) => {
                match read {
                    Some(session) => self.read.insert(kind.as_str(), session.clone()),
                    None => self.read.remove(kind.as_str()),
                };
                return;
            }
            Write::Session(kind, _) => self
                .read
                .get(kind.as_str())
                .map(|session| SessionBase::of(session.as_ref())),
            _ => None,
        };
        let result = send(&self.core, &write, based_on).await;
        if let (Ok(()), Write::Session(kind, session)) = (&result, &write)
            && let Some(read) = self.read.get_mut(kind.as_str())
        {
            *read = Some(session.clone());
        }
        let key = write.key();
        self.refused.retain(|(kept, _)| kept.key() != key);
        match result {
            Err(cause) => {
                crate::log::write(
                    Level::Warn,
                    "history",
                    &format!("saving a game failed: {}", cause.message),
                );
                let _ = self.outcomes.unbounded_send(Some(cause.message.clone()));
                self.refused.push((write, cause.message));
                self.failing = true;
            }
            Ok(()) if self.failing => {
                let _ = self.outcomes.unbounded_send(None);
                self.failing = false;
            }
            Ok(()) => {}
        }
    }
}

impl Store for Saving {
    type Write = Write;

    async fn write(&mut self, write: Write) {
        self.send(write).await;
    }

    async fn flush(&mut self, retry: bool) -> Saved {
        if retry {
            let again: Vec<Write> = self.refused.drain(..).map(|(write, _)| write).collect();
            for write in again {
                self.send(write).await;
            }
        }
        match self.refused.first() {
            Some((_, cause)) => Err(text::services::a_game_could_not_be_saved(cause)),
            None => Ok(()),
        }
    }
}

async fn send(
    core: &AppCore,
    write: &Write,
    based_on: Option<SessionBase>,
) -> Result<(), kchess_contracts::CoreError> {
    match write {
        Write::Game(game) => core
            .request(calls::SaveArchivedGame {
                game: ArchivedGame::of(game),
            })
            .await
            .map(drop),
        Write::Remove(id) => {
            core.request(calls::build(|| {
                Ok(calls::RemoveArchivedGame {
                    id: LibraryId::new(id.clone())?,
                })
            }))
            .await
        }
        Write::Session(kind, session) => {
            core.request(calls::SaveSession {
                kind: *kind,
                session: session.clone(),
                based_on,
            })
            .await
        }
        Write::Read(..) => Ok(()),
    }
}

impl PlayedGames {
    pub fn games(&self) -> &[PlayedGame] {
        &self.games
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn changed(&mut self) {
        self.revision += 1;
    }

    pub fn save(&mut self, game: PlayedGame, cx: &mut Context<Self>) {
        self.games.retain(|entry| entry.id != game.id);
        self.games.insert(0, game.clone());
        self.changed();
        self.reads.edited();
        self.writes.send(Write::Game(game));
        cx.notify();
    }

    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) -> Option<(usize, PlayedGame)> {
        let index = self.games.iter().position(|entry| entry.id == id)?;
        let game = self.games.remove(index);
        self.changed();
        self.reads.edited();
        self.writes.send(Write::Remove(id.to_string()));
        cx.notify();
        Some((index, game))
    }

    pub fn restore(&mut self, index: usize, game: PlayedGame, cx: &mut Context<Self>) {
        self.games.retain(|entry| entry.id != game.id);
        self.games.insert(index.min(self.games.len()), game.clone());
        self.changed();
        self.reads.edited();
        self.writes.send(Write::Game(game));
        cx.notify();
    }

    pub fn save_session(&self, kind: SessionKind, session: SessionDocument) {
        self.writes.send(Write::Session(kind, session));
    }

    pub fn read_session(&self, kind: SessionKind, read: Option<Option<SessionDocument>>) {
        self.writes.send(Write::Read(kind, read));
    }

    pub fn flushed(&self) -> BoxedSave {
        self.writes.flushed()
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let read = self.reads.start();
        let written = self.writes.written();
        cx.spawn(async move |this, cx| {
            let _ = written.await;
            let Ok(library) = this.update(cx, |_, cx| {
                cx.global::<AppCore>().request(calls::PlayedGames {})
            }) else {
                return;
            };
            if let Some(games) = library.await.warn_on_err() {
                this.update(cx, |this, cx| match this.reads.answer(read) {
                    Answer::Show => {
                        this.games = games;
                        this.changed();
                        cx.notify();
                    }
                    Answer::Again => this.reload(cx),
                    Answer::Superseded => {}
                })
                .ok();
            }
        })
        .detach();
    }
}
