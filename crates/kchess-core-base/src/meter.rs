use kchess_contracts::types::UsageKind;

pub trait Meter: Send + Sync {
    fn count(&self, account: &str, kind: UsageKind, requests: u64, bytes: u64);
}

pub struct Unmetered;

impl Meter for Unmetered {
    fn count(&self, _: &str, _: UsageKind, _: u64, _: u64) {}
}
