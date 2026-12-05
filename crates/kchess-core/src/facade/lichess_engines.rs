//! Engines registered on Lichess: listing an account's, registering this computer's engine and
//! serving it, renaming and unregistering one, and analysing with one. The provider secret that
//! serves them and the client secrets that ask them stay in the core.

use std::sync::Arc;

use kchess_contracts::error::{CoreError, ErrorKind, Result};
use kchess_contracts::types::{LichessEngine, Reply};

use crate::core::Core;
use crate::engine::analysis::Remote;
use crate::engine::provider::{self, ProviderParts};
use crate::host::Level;
use crate::lichess::external_engine::{Registered, Registration};
use crate::store::engine_provider::{self as stored, ProviderState};

/// What `providerData` says of an engine registered from KChess.
const PROVIDER_DATA: &str = "kchess";
const UNREADABLE: &str = "The engine's registration saved in this profile could not be read.";

impl Core {
    async fn provider_state(&self) -> Result<ProviderState> {
        self.database.read_async(stored::provider).await
    }

    async fn save_provider_state(&self, state: ProviderState) -> Result<()> {
        self.database
            .write_async(move |ctx| stored::save_provider(ctx, &state))
            .await
    }

    /// The provider secret, made and sealed the first time.
    async fn provider_secret(&self, state: &mut ProviderState) -> Result<String> {
        if let Some(sealed) = &state.sealed {
            return self
                .capabilities
                .decrypt(sealed)
                .await
                .map_err(|_| CoreError::new(UNREADABLE));
        }
        let mut bytes = [0u8; 24];
        getrandom::fill(&mut bytes)
            .map_err(|_| CoreError::new("The engine could not be registered."))?;
        let secret = kchess_delta::hex(&bytes);
        state.sealed = Some(self.capabilities.encrypt(&secret).await?);
        // Kept before Lichess hears of it: a registration cancelled after Lichess made it, its
        // answer lost, is still this profile's to serve. A new secret was once made next time.
        self.save_provider_state(state.clone()).await?;
        Ok(secret)
    }

    fn provider_parts(&self) -> ProviderParts {
        let database = Arc::clone(&self.database);
        ProviderParts {
            host: Arc::new(self.services.engine_host().clone()),
            configured: Arc::new(move || {
                let database = Arc::clone(&database);
                Box::pin(async move {
                    Ok(database
                        .read_async(|ctx| crate::store::games::get_settings(ctx.db))
                        .await?
                        .core
                        .engine_path)
                })
            }),
            blocked: self.engines_blocked(),
        }
    }

    /// Serves again what was served when the profile was last open.
    pub(crate) fn resume_serving(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (database, capabilities, host) = (
            Arc::clone(&self.database),
            Arc::clone(&self.capabilities),
            Arc::clone(&self.host),
        );
        let (provider, parts) = (self.provider.clone(), self.provider_parts());
        let edits = Arc::clone(&self.provider_edits);
        let closed = Arc::clone(&self.closed);
        crate::tasks::spawn_on(&runtime, async move {
            let resumed = async {
                // One change at a time with the person's: serving turned off while this read
                // the saved state was once turned on again from what it had read.
                let _editing = edits.lock().await;
                let state = database.read_async(stored::provider).await?;
                let (true, Some(sealed)) = (state.serving, state.sealed) else {
                    return Ok(());
                };
                let secret = capabilities.decrypt(&sealed).await?;
                // The core closing meanwhile stopped a provider that was not yet serving: it
                // stays stopped (closing takes the same lock to stop it).
                if closed.load(std::sync::atomic::Ordering::SeqCst) {
                    return Ok(());
                }
                provider.start(secret, parts);
                Ok::<(), CoreError>(())
            };
            if let Err(cause) = resumed.await {
                host.log(
                    Level::Warn,
                    "engine-provider",
                    &format!("Serving could not resume: {}", cause.message),
                );
            }
        });
    }

    async fn serve(&self, state: &mut ProviderState) -> Result<()> {
        let secret = self.provider_secret(state).await?;
        state.serving = true;
        self.save_provider_state(state.clone()).await?;
        self.provider.start(secret, self.provider_parts());
        Ok(())
    }

    fn mark_here(state: &ProviderState, registered: Registered) -> LichessEngine {
        let mut engine = registered.engine;
        engine.here = state.engines.contains(&engine.id);
        engine
    }

    pub(crate) async fn list_lichess_engines(
        &self,
        account: &str,
    ) -> Result<Reply<Vec<LichessEngine>>> {
        let state = self.provider_state().await?;
        Ok(
            match self.services.lichess().external_engines(account).await? {
                Reply::Done(list) => Reply::Done(
                    list.into_iter()
                        .map(|registered| Self::mark_here(&state, registered))
                        .collect(),
                ),
                Reply::NeedsReconnect => Reply::NeedsReconnect,
            },
        )
    }

    pub(crate) async fn get_lichess_engine(
        &self,
        account: &str,
        id: &str,
    ) -> Result<Reply<LichessEngine>> {
        let state = self.provider_state().await?;
        Ok(
            match self.services.lichess().external_engine(account, id).await? {
                Reply::Done(registered) => Reply::Done(Self::mark_here(&state, registered)),
                Reply::NeedsReconnect => Reply::NeedsReconnect,
            },
        )
    }

    /// Registers this computer's engine and serves it from here.
    pub(crate) async fn register_this_engine(&self, account: &str) -> Result<Reply<LichessEngine>> {
        let _editing = self.provider_edits.lock().await;
        let mut state = self.provider_state().await?;
        let secret = self.provider_secret(&mut state).await?;
        let threads = kchess_host::env::cores();
        let registration = Registration {
            name: "KChess".to_string(),
            max_threads: u32::try_from(threads).unwrap_or(1),
            max_hash: provider::MAX_HASH,
            variants: provider::variants(),
            provider_secret: secret,
            provider_data: PROVIDER_DATA.to_string(),
        };
        let reply = self
            .services
            .lichess()
            .register_external_engine(account, &registration)
            .await?;
        let Reply::Done(registered) = reply else {
            return Ok(Reply::NeedsReconnect);
        };
        state.engines.push(registered.engine.id.clone());
        self.serve(&mut state).await?;
        Ok(Reply::Done(Self::mark_here(&state, registered)))
    }

    /// Renames an engine. Lichess takes a registration whole, with a provider secret: this
    /// profile's, so the engine is served from here afterwards.
    pub(crate) async fn rename_engine(
        &self,
        account: &str,
        id: &str,
        name: &str,
    ) -> Result<Reply<LichessEngine>> {
        let _editing = self.provider_edits.lock().await;
        let lichess = self.services.lichess();
        let Reply::Done(current) = lichess.external_engine(account, id).await? else {
            return Ok(Reply::NeedsReconnect);
        };
        let mut state = self.provider_state().await?;
        let secret = self.provider_secret(&mut state).await?;
        let registration = Registration {
            name: name.to_string(),
            max_threads: current.engine.max_threads.max(1),
            max_hash: current.engine.max_hash.max(1),
            variants: current.engine.variants,
            provider_secret: secret,
            provider_data: PROVIDER_DATA.to_string(),
        };
        let Reply::Done(updated) = lichess
            .update_external_engine(account, id, &registration)
            .await?
        else {
            return Ok(Reply::NeedsReconnect);
        };
        if !state.engines.iter().any(|known| known == id) {
            state.engines.push(id.to_string());
        }
        if self.provider.serving() {
            self.save_provider_state(state.clone()).await?;
        } else {
            self.serve(&mut state).await?;
        }
        Ok(Reply::Done(Self::mark_here(&state, updated)))
    }

    /// Unregisters an engine; with none left to serve, serving stops.
    pub(crate) async fn unregister_engine(&self, account: &str, id: &str) -> Result<Reply<bool>> {
        let _editing = self.provider_edits.lock().await;
        let reply = self
            .services
            .lichess()
            .delete_external_engine(account, id)
            .await?;
        if reply == Reply::Done(true) {
            let mut state = self.provider_state().await?;
            state.engines.retain(|known| known != id);
            if state.engines.is_empty() {
                state.serving = false;
                self.provider.stop();
            }
            self.save_provider_state(state).await?;
        }
        Ok(reply)
    }

    pub(crate) async fn set_serving(&self, on: bool) -> Result<bool> {
        let _editing = self.provider_edits.lock().await;
        let mut state = self.provider_state().await?;
        if on {
            self.serve(&mut state).await?;
        } else {
            state.serving = false;
            self.save_provider_state(state).await?;
            self.provider.stop();
        }
        Ok(self.provider.serving())
    }

    /// The registered engine an analysis request names, with the secret that asks it.
    pub(crate) async fn remote_engine(&self, account: &str, id: &str) -> Result<Remote> {
        let Reply::Done(registered) = self.services.lichess().external_engine(account, id).await?
        else {
            return Err(
                CoreError::new("Reconnect your Lichess account to use this engine.")
                    .with_kind(ErrorKind::Login),
            );
        };
        Ok(Remote {
            host: Arc::new(self.services.engine_host().clone()),
            id: registered.engine.id,
            client_secret: registered.client_secret,
            max_threads: registered.engine.max_threads,
            max_hash: registered.engine.max_hash,
        })
    }
}
