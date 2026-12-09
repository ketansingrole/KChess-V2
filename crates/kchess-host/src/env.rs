use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::sync::{LazyLock, PoisonError, RwLock};

type Overrides = BTreeMap<String, Option<OsString>>;

static OVERRIDES: LazyLock<RwLock<Overrides>> = LazyLock::new(RwLock::default);

pub fn var_os(name: &str) -> Option<OsString> {
    let overrides = OVERRIDES.read().unwrap_or_else(PoisonError::into_inner);
    match overrides.get(name) {
        Some(value) => value.clone(),
        #[expect(
            clippy::disallowed_methods,
            reason = "the one read of the environment, behind the overrides"
        )]
        None => std::env::var_os(name),
    }
}

pub fn var(name: &str) -> Option<String> {
    var_os(name).and_then(|value| value.into_string().ok())
}

pub fn set(name: &str, value: impl AsRef<OsStr>) {
    let mut overrides = OVERRIDES.write().unwrap_or_else(PoisonError::into_inner);
    overrides.insert(name.to_string(), Some(value.as_ref().to_os_string()));
}

pub fn unset(name: &str) {
    let mut overrides = OVERRIDES.write().unwrap_or_else(PoisonError::into_inner);
    overrides.insert(name.to_string(), None);
}

pub fn reset(name: &str) {
    let mut overrides = OVERRIDES.write().unwrap_or_else(PoisonError::into_inner);
    overrides.remove(name);
}

pub fn forward(command: &mut std::process::Command) {
    let overrides = OVERRIDES.read().unwrap_or_else(PoisonError::into_inner);
    for (name, value) in overrides.iter() {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
}

pub fn cores() -> usize {
    #[expect(
        clippy::disallowed_methods,
        reason = "the one read of the machine's core count"
    )]
    let machine = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    cores_within(machine, var("KCHESS_CORES").as_deref())
}

fn cores_within(machine: usize, setting: Option<&str>) -> usize {
    setting
        .and_then(|setting| setting.trim().parse::<usize>().ok())
        .filter(|&cores| cores > 0)
        .map_or(machine, |cores| cores.min(machine))
}

#[cfg(test)]
mod tests {
    use super::*;

}
