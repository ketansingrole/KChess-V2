#![expect(
    clippy::disallowed_methods,
    reason = "Cargo hands a build script its variables in the environment"
)]

fn main() {
    for (variable, cfg) in [
        ("KCHESS_ENGINE_PATH", "kchess_stockfish"),
        ("KCHESS_VARIANT_ENGINE_PATH", "kchess_fairy_stockfish"),
    ] {
        println!("cargo::rerun-if-env-changed={variable}");
        println!("cargo::rustc-check-cfg=cfg({cfg})");
        if std::env::var_os(variable).is_some_and(|path| !path.is_empty()) {
            println!("cargo::rustc-cfg={cfg}");
        }
    }
}
