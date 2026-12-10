use std::ffi::OsString;

pub fn var_os(name: &str) -> Option<OsString> {
    #[expect(
        clippy::disallowed_methods,
        reason = "the one read of the environment"
    )]
    std::env::var_os(name)
}

pub fn var(name: &str) -> Option<String> {
    var_os(name).and_then(|value| value.into_string().ok())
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
