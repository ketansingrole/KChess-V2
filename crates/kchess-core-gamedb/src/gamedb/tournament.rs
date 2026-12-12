//! A Lichess arena's or Swiss event's games, downloaded into a database chosen for them: one
//! already on this computer (Your games aside), or a new one named here.
//!
//! As a player's download does (`player`), the games arrive as PGN into a `.partial` file in the
//! databases folder, counted as they come, and are read in once all have arrived; a failure or a
//! cancellation removes the download and leaves every database as it was.

use std::fs::File;
use std::future::Future;

use super::player::{Partial, Sink};
use super::{GameDbService, Reporter, import, new_id, own};
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{DatabaseSource, GameDbImported, GameDbPhase as Phase};

impl GameDbService {
    /// Downloads an event's games into the database `into`, or a new one named `name`: `fetch`
    /// writes them to the sink it is given as they arrive and gives it back once all have.
    /// `label` names the download in the log. Progress arrives as `gamedb:progress`; Cancel stops
    /// it, leaving every database as it was.
    pub async fn tournament_install<F, Fut>(
        &self,
        label: &str,
        into: Option<String>,
        name: Option<String>,
        fetch: F,
    ) -> Result<GameDbImported>
    where
        F: FnOnce(Sink) -> Fut,
        Fut: Future<Output = Result<Sink>>,
    {
        let id = match (&into, &name) {
            (Some(id), None) => own::refuse(
                id,
                kchess_contracts::said::YOUR_GAMES_HOLDS_ONLY_YOUR_OWN_GAMES,
            )
            .and_then(|()| {
                if self.inner.file(id).is_file() {
                    Ok(id.clone())
                } else {
                    Err(CoreError::new(
                        kchess_contracts::said::THAT_DATABASE_IS_NOT_ON_THIS_COMPUTER,
                    ))
                }
            }),
            (None, Some(name)) => Ok(new_id(name)),
            _ => Err(CoreError::new(
                kchess_contracts::said::CHOOSE_A_DATABASE_OR_NAME_A_NEW,
            )),
        };
        let id = self.inner.logged("tournament download", id)?;
        let target_id = id.clone();
        self.download_run("tournament download", &id, |running| async move {
            let id = target_id;
            let inner = &self.inner;
            std::fs::create_dir_all(&inner.dir).map_err(|e| {
                CoreError::caused_by(
                    kchess_contracts::said::COULD_NOT_CREATE_THE_DATABASES_FOLDER,
                    e,
                )
            })?;
            let partial = Partial(inner.dir.join(format!("{id}.pgn.partial")));
            let file = File::create(&partial.0).map_err(Sink::saved)?;
            let mut reporter = Reporter::new(&inner.host, &id, &running.cancel);
            reporter.send(Phase::Downloading, import::Count::default(), true);
            let fetched = fetch(Sink::new(file, reporter)).await;
            if running.cancel.is_cancelled() {
                return Err(super::cancelled());
            }
            let (games, mut reporter) = fetched?.finish()?;
            if games == 0 {
                return Err(CoreError::new(
                    kchess_contracts::said::THIS_TOURNAMENT_HAS_NO_GAMES_YET,
                ));
            }
            let target = match (into, name) {
                (Some(_), _) => import::Target::Existing {
                    file: inner.file(&id),
                },
                (None, name) => inner.new_target(
                    &id,
                    name.unwrap_or_default(),
                    DatabaseSource::Imported,
                    None,
                ),
            };
            reporter.send(Phase::Reading, import::Count::default(), true);
            let (path, label) = (partial.0.clone(), label.to_string());
            let count = inner
                .run_import(target, PgnPacking::Plain, reporter, move || {
                    import::Source::downloaded(&path, &label)
                })
                .await?;
            drop(partial);
            // The last position search's games may not include these.
            inner.listed.forget();
            Ok(count)
        })
        .await
    }
}
