//! The arenas an account is in and not paused: Lichess pairs it as soon as it is free, and the
//! event stream that announces the game can take up to a minute to say so when it fell silent,
//! so help stays locked for as long as the account is in one (`Assistance::Arena`). 2026-12-03:
//! help was lent in the seconds between a pairing and its start reaching KChess
//! (`simulation::tournaments`).
//!
//! The memberships are the library's (`joinTournament` keeps one, a pause or the arena's end
//! forgets it); the core hands each new reading of them to the session (`Core::sync_arenas`).
//! A reading started before another but answered after it is stale and changes nothing.

use tokio::time::{Duration, Instant};

use super::super::state::OnlineSession;
use crate::time::now_ms;

impl OnlineSession {
    /// A reading of the memberships begins: its number, for `set_arenas`.
    pub fn arenas_reading(&self) -> u64 {
        let mut st = self.st();
        st.arenas_read += 1;
        st.arenas_read
    }

    /// The arenas reading `read` found, as when each ends (on the wall clock, in milliseconds).
    /// An older reading than one already taken changes nothing.
    pub fn set_arenas(&self, read: u64, ends: Vec<f64>) {
        let now = (now_ms() as f64, Instant::now());
        let arenas: Vec<Instant> = ends
            .into_iter()
            .filter(|until| *until > now.0)
            .map(|until| now.1 + Duration::from_millis((until - now.0) as u64))
            .collect();
        let changed = {
            let mut st = self.st();
            if read <= st.arenas_applied {
                return;
            }
            st.arenas_applied = read;
            let any = !arenas.is_empty();
            let was = st.in_arena();
            st.arenas = arenas;
            if let Some(expiry) = st.arenas_expiry.take() {
                expiry.abort();
            }
            if any {
                // An arena that ends without anyone looking it up ends its lock with it.
                let this = self.clone();
                st.arenas_expiry = Some(crate::tasks::spawn(async move {
                    loop {
                        let next = this.st().arenas.iter().min().copied();
                        let Some(next) = next else {
                            return;
                        };
                        tokio::time::sleep_until(next).await;
                        let now = Instant::now();
                        let ended = {
                            let mut st = this.st();
                            let was = st.in_arena();
                            st.arenas.retain(|until| *until > now);
                            was != st.in_arena()
                        };
                        if ended {
                            this.refresh_assistance();
                        }
                    }
                }));
            }
            was != st.in_arena()
        };
        // Only a change is reported: each run of the state hook supersedes the engine's search.
        if changed {
            self.refresh_assistance();
        }
    }
}

impl super::super::state::State {
    /// Whether an account is in an arena now, not paused.
    pub(crate) fn in_arena(&self) -> bool {
        let now = Instant::now();
        self.arenas.iter().any(|until| *until > now)
    }
}
