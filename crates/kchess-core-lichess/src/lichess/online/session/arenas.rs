use tokio::time::{Duration, Instant};

use super::super::state::OnlineSession;
use crate::time::now_ms;

impl OnlineSession {
    pub fn arenas_reading(&self) -> u64 {
        let mut st = self.st();
        st.arenas_read += 1;
        st.arenas_read
    }

    pub fn set_arenas(&self, read: u64, ends_at_ms: Vec<f64>) {
        let now = (now_ms() as f64, Instant::now());
        let arenas: Vec<Instant> = ends_at_ms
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
        if changed {
            self.refresh_assistance();
        }
    }
}

impl super::super::state::State {
    pub(crate) fn in_arena(&self) -> bool {
        let now = Instant::now();
        self.arenas.iter().any(|until| *until > now)
    }
}
