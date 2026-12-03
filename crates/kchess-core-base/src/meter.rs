//! Where metered network traffic is counted: every service that downloads reports its requests
//! and bytes to a `Meter` (the core's `usage::UsageBatch`, which keeps them in the profile).

use kchess_contracts::types::UsageKind;

/// Where metered network traffic is counted: every service that downloads reports its requests
/// and bytes here.
pub trait Meter: Send + Sync {
    fn count(&self, account: &str, kind: UsageKind, requests: u64, bytes: u64);
}

/// Traffic that is not counted.
pub struct Unmetered;

impl Meter for Unmetered {
    fn count(&self, _: &str, _: UsageKind, _: u64, _: u64) {}
}
