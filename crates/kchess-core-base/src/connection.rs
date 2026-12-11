use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::tasks::lock;

pub const APP: u64 = 0;

pub const NOBODY: u64 = u64::MAX;

pub use kchess_contracts::Capability;

#[derive(Clone, Debug)]
pub struct ClientInfo {
    pub kind: String,
    pub release: String,
    pub capabilities: Vec<Capability>,
}

impl ClientInfo {
    pub fn app() -> ClientInfo {
        ClientInfo {
            kind: "app".into(),
            release: String::new(),
            capabilities: vec![Capability::Browser, Capability::Focus, Capability::Secrets],
        }
    }
}

struct Client {
    info: ClientInfo,
    focused_at: u64,
    connected_at: u64,
}

pub struct Connections {
    clients: Mutex<BTreeMap<u64, Client>>,
    next: AtomicU64,
    clock: AtomicU64,
}

impl Default for Connections {
    fn default() -> Connections {
        Connections::new()
    }
}

impl Connections {
    pub fn new() -> Connections {
        let connections = Connections {
            clients: Mutex::new(BTreeMap::new()),
            next: AtomicU64::new(APP + 1),
            clock: AtomicU64::new(1),
        };
        connections.insert(APP, ClientInfo::app());
        connections
    }

    fn insert(&self, id: u64, info: ClientInfo) {
        let connected_at = self.clock.fetch_add(1, Ordering::SeqCst);
        lock(&self.clients).insert(
            id,
            Client {
                info,
                focused_at: 0,
                connected_at,
            },
        );
    }

    pub fn connect(&self, info: ClientInfo) -> u64 {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        self.insert(id, info);
        id
    }

    pub fn disconnect(&self, id: u64) {
        if id == APP {
            return;
        }
        lock(&self.clients).remove(&id);
    }

    pub fn set_app(&self, info: ClientInfo) {
        self.insert(APP, info);
    }

    pub fn without_app(&self) {
        lock(&self.clients).remove(&APP);
    }

    pub fn focus(&self, id: u64, focused: bool) {
        let at = self.clock.fetch_add(1, Ordering::SeqCst);
        if let Some(client) = lock(&self.clients).get_mut(&id) {
            client.focused_at = if focused { at } else { 0 };
        }
    }

    pub fn ids(&self) -> Vec<u64> {
        lock(&self.clients).keys().copied().collect()
    }

    pub fn info(&self, id: u64) -> Option<ClientInfo> {
        lock(&self.clients)
            .get(&id)
            .map(|client| client.info.clone())
    }

    pub fn alert_owner(&self) -> Option<u64> {
        lock(&self.clients)
            .iter()
            .filter(|(_, client)| client.info.capabilities.contains(&Capability::Focus))
            .max_by_key(|(_, client)| (client.focused_at, client.connected_at))
            .map(|(id, _)| *id)
    }

    pub fn route(&self, capability: Capability, caller: Option<u64>) -> Option<u64> {
        let can = |id: u64| {
            self.info(id)
                .is_some_and(|info| info.capabilities.contains(&capability))
        };
        if let Some(caller) = caller.filter(|id| can(*id)) {
            return Some(caller);
        }
        if let Some(owner) = self.alert_owner().filter(|id| can(*id)) {
            return Some(owner);
        }
        self.ids().into_iter().find(|id| can(*id))
    }
}

tokio::task_local! {
    static CURRENT: u64;
}

pub async fn scope<F: Future>(connection: u64, work: F) -> F::Output {
    CURRENT.scope(connection, work).await
}

pub fn current() -> Option<u64> {
    CURRENT.try_with(|id| *id).ok()
}

pub fn current_or_app() -> u64 {
    current().unwrap_or(APP)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(kind: &str) -> ClientInfo {
        ClientInfo {
            kind: kind.into(),
            release: "2026.10.12".into(),
            capabilities: vec![Capability::Browser, Capability::Focus],
        }
    }

    #[test]
    fn host_requests_go_to_a_client_that_can_answer() {
        let connections = Connections::new();
        connections.without_app();
        let gpui = connections.connect(window("gpui"));
        let cli = connections.connect(ClientInfo {
            kind: "cli".into(),
            release: String::new(),
            capabilities: Vec::new(),
        });
        assert_eq!(
            connections.route(Capability::Browser, Some(cli)),
            Some(gpui)
        );
        assert_eq!(
            connections.route(Capability::Browser, Some(gpui)),
            Some(gpui)
        );
        assert_eq!(connections.route(Capability::Secrets, Some(gpui)), None);
        let sealer = connections.connect(ClientInfo {
            capabilities: vec![Capability::Focus, Capability::Secrets],
            ..window("gpui")
        });
        assert_eq!(
            connections.route(Capability::Secrets, Some(gpui)),
            Some(sealer)
        );
    }
}
