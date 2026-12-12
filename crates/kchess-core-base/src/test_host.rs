use std::sync::{Arc, Mutex};

use crate::tasks::lock;

use serde_json::Value;

use crate::host::{CoreEvent, Host, Level};

pub struct TestHost {
    keep: bool,
    logs: Mutex<Vec<String>>,
    events: Mutex<Vec<(String, Value)>>,
}

pub static QUIET: TestHost = TestHost::keeping(false);

impl TestHost {
    const fn keeping(keep: bool) -> TestHost {
        TestHost {
            keep,
            logs: Mutex::new(Vec::new()),
            events: Mutex::new(Vec::new()),
        }
    }

    pub fn new() -> Arc<TestHost> {
        Arc::new(TestHost::default())
    }

    pub fn quiet() -> Arc<TestHost> {
        Arc::new(TestHost::keeping(false))
    }

    pub fn logs(&self) -> Vec<String> {
        lock(&self.logs).clone()
    }

    pub fn logged(&self, needle: &str) -> bool {
        lock(&self.logs).iter().any(|line| line.contains(needle))
    }

    pub fn events(&self) -> Vec<(String, Value)> {
        lock(&self.events).clone()
    }

    pub fn named(&self, event: &str) -> Vec<Value> {
        lock(&self.events)
            .iter()
            .filter(|(name, _)| name == event)
            .map(|(_, payload)| payload.clone())
            .collect()
    }
}

impl Default for TestHost {
    fn default() -> TestHost {
        TestHost::keeping(true)
    }
}

impl Host for TestHost {
    fn log(&self, level: Level, scope: &str, message: &str) {
        if self.keep {
            lock(&self.logs).push(format!("{} [{scope}] {message}", level.name()));
        }
    }

    fn emit(&self, event: CoreEvent) {
        if self.keep {
            let name = event.name().to_string();
            match event.into_payload() {
                Ok(payload) => lock(&self.events).push((name, payload)),
                Err(cause) => lock(&self.logs).push(format!("error [test-host] {name}: {cause}")),
            }
        }
    }
}
