//! The Lichess services as one object the core owns: the Lichess service with its client, the
//! online session (with its challenge inbox), the spectator, the position explorer and the cloud
//! evaluation cache.

use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use super::accounts::Lichess;
use super::adapters::{DbExplorerLogin, DbLichessStore, DbLookups, DbTokens};
use super::client::{LichessClient, TokenSource, http_client_builder};
use super::external_engine::EngineHost;
use super::lookups::{CloudCache, Endpoints, PositionLookups};
use super::online::OnlineSession;
use super::policy::Policy;
use super::watch::Spectators;
use crate::capabilities::Capabilities;
use crate::host::Host;
use crate::store::Database;
use crate::usage::UsageBatch;

/// The Lichess services of one core.
pub struct Services {
    lichess: Arc<Lichess>,
    online: OnlineSession,
    spectator: Spectators,
    lookups: PositionLookups,
    cloud: CloudCache,
    engine_host: EngineHost,
    usage: Arc<UsageBatch>,
    lifetime: CancellationToken,
}

/// What the engines do with a live online game: `stops` ends the computer, the analysis and the
/// review engine; `busy` is set while assistance is blocked (read by the review queue).
pub struct LiveGame {
    pub stops: Arc<dyn Fn() + Send + Sync>,
    pub busy: Arc<std::sync::atomic::AtomicBool>,
}

impl Services {
    /// The services over the core's database, capabilities and host (`host` is the usage-batching
    /// host, so the policy's counters reach `kchess.db` through the batch).
    pub fn new(
        host: Arc<dyn Host>,
        database: Arc<Database>,
        capabilities: Arc<Capabilities>,
        usage: Arc<UsageBatch>,
        lifetime: CancellationToken,
        origin: Option<String>,
        live: LiveGame,
    ) -> kchess_contracts::error::Result<Services> {
        let LiveGame {
            stops: game_stops,
            busy,
        } = live;
        // A client that cannot start leaves the core unopened: one built without the host's
        // builder lacks its TLS provider, and one without the host's transport sends a
        // simulation's requests to the network.
        let http = crate::net::Http::build(http_client_builder(), None, None, host.transport())
            .map_err(|cause| {
                kchess_contracts::error::CoreError::caused_by(
                    "Could not start a connection.",
                    cause,
                )
            })?;
        let meter: Arc<dyn crate::usage::Meter> = usage.clone();
        let policy = Policy::new(
            Arc::clone(&host),
            meter.clone(),
            http.clone(),
            lifetime.clone(),
        );
        // The engine host's long polls and streamed searches each hold a request until they
        // end: under their own policy, they never take Lichess's lanes from everything else.
        let engine_policy = Policy::new(Arc::clone(&host), meter, http.clone(), lifetime.clone());
        // A test origin replaces Lichess for every request (`origin` is only set by the tests).
        let (client, endpoints, engine_host) = match &origin {
            Some(base) => (
                LichessClient::with_base(base, Arc::clone(&policy)),
                Endpoints::at(base),
                LichessClient::with_base(&format!("{base}/engine"), engine_policy),
            ),
            None => (
                LichessClient::new(Arc::clone(&policy)),
                Endpoints::default(),
                LichessClient::with_base(crate::sources::LICHESS_ENGINE.url, engine_policy),
            ),
        };
        let tokens: Arc<dyn TokenSource> = Arc::new(DbTokens::new(
            Arc::clone(&database),
            Arc::clone(&capabilities),
        ));
        let store = Arc::new(DbLichessStore::new(Arc::clone(&database)));
        let lichess = Arc::new(Lichess::new(
            client,
            Arc::clone(&capabilities),
            store,
            Arc::clone(&tokens),
            Arc::clone(&host),
        ));
        let online = OnlineSession::new(Arc::clone(&lichess));
        let spectator = Spectators::new(Arc::clone(&lichess), host.clone());
        // Before each state is reported: a live game (or the startup check) stops the engines and the
        // watch, and the engines' busy state is taken from the session as it now is.
        {
            let watch = spectator.clone();
            online.set_state_hook(Arc::new(move |live_game, blocked| {
                adopt_state(live_game, blocked, &busy, &*game_stops, &|| watch.stop());
            }));
        }
        let lookups = PositionLookups::new(
            Arc::clone(&host),
            http,
            endpoints,
            Arc::new(DbLookups::new(Arc::clone(&database))),
            Arc::new(crate::time::now_ms),
            lifetime.clone(),
            super::lookups::LOOKUP_TIMEOUT,
        )
        .with_login(Arc::new(DbExplorerLogin::new(
            Arc::clone(&database),
            tokens,
        )));
        Ok(Services {
            lichess,
            online,
            spectator,
            lookups,
            cloud: CloudCache::default(),
            engine_host: EngineHost::new(engine_host),
            usage,
            lifetime,
        })
    }

    /// The Lichess service, for the review queue's analysis fetch.
    pub fn lichess(&self) -> &Arc<Lichess> {
        &self.lichess
    }

    /// Lichess's external engine host.
    pub fn engine_host(&self) -> &EngineHost {
        &self.engine_host
    }

    /// The online session, for the engines' busy check and the facade.
    pub fn online(&self) -> &OnlineSession {
        &self.online
    }

    /// The spectator (the watch of a TV channel, a game or a broadcast round).
    pub fn spectator(&self) -> &Spectators {
        &self.spectator
    }

    /// Cancels the Lichess requests and streams in flight when the core closes. The usage still
    /// pending is kept for the core to flush.
    /// Cancelled when the core closes (`abort`): what lives as long as the services stops then.
    pub fn lifetime(&self) -> CancellationToken {
        self.lifetime.clone()
    }

    pub fn abort(&self) {
        self.lifetime.cancel();
    }

    pub fn lookups(&self) -> &PositionLookups {
        &self.lookups
    }

    pub fn cloud(&self) -> &CloudCache {
        &self.cloud
    }

    /// Forgets the cloud evaluations and the Lichess session state, once the core closed.
    pub fn reset(&self) {
        self.cloud.clear();
        self.lichess.reset();
    }

    /// Forgets the usage of accounts that were signed out: traffic still in flight
    /// for them is no longer counted, and what is pending is dropped.
    pub fn forget_usage(&self, accounts: &[String]) {
        self.lichess.client().policy().forget_usage(accounts);
        self.usage.forget(accounts);
    }
}

/// The state hook: a live game (or the startup check) stops the engines and the watch, and
/// assistance becoming blocked otherwise (a game played elsewhere) stops the engines too; then
/// the engines' busy state is the session's. A game played elsewhere once only blocked new
/// help, and an analysis already running went on through it.
fn adopt_state(
    live_game: bool,
    blocked: bool,
    busy: &std::sync::atomic::AtomicBool,
    stop_engines: &dyn Fn(),
    stop_watch: &dyn Fn(),
) {
    let was_blocked = busy.load(std::sync::atomic::Ordering::SeqCst);
    if live_game {
        stop_engines();
        stop_watch();
    } else if blocked && !was_blocked {
        stop_engines();
    }
    busy.store(blocked, std::sync::atomic::Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::adopt_state;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// Help becoming blocked without a game here (one played elsewhere) stops the engines once;
    /// staying blocked, or lent again, stops nothing more, and the watch goes on.
    #[test]
    fn help_becoming_blocked_stops_the_engines() {
        let busy = AtomicBool::new(false);
        let (engines, watch) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let state = |live_game, blocked| {
            adopt_state(
                live_game,
                blocked,
                &busy,
                &|| {
                    engines.fetch_add(1, Ordering::SeqCst);
                },
                &|| {
                    watch.fetch_add(1, Ordering::SeqCst);
                },
            );
        };
        state(false, true);
        assert_eq!(
            engines.load(Ordering::SeqCst),
            1,
            "a game elsewhere stops them"
        );
        assert!(busy.load(Ordering::SeqCst));
        state(false, true);
        state(false, false);
        assert_eq!(
            engines.load(Ordering::SeqCst),
            1,
            "only when help becomes blocked"
        );
        assert_eq!(watch.load(Ordering::SeqCst), 0, "the watch goes on");
        state(true, true);
        assert_eq!(
            (engines.load(Ordering::SeqCst), watch.load(Ordering::SeqCst)),
            (2, 1),
            "a live game here stops both"
        );
    }
}
