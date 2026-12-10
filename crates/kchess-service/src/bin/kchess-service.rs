//! `kchess-service serve --profile <dir> [--config <json>] [--idle-ms <ms>]`: the shared core
//! of one KChess profile. `kchess-service version` prints the release and protocol a client of
//! this build sends (`docs/shared-core.md`). Apps start it through
//! `kchess_service::connect_or_start`; it stops on its own once no app has used it for the idle
//! period.

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use std::io::Write as _;
use std::path::PathBuf;
use std::time::Duration;

use kchess_core::Config;
use kchess_service::protocol::StartReport;
use kchess_service::server::{ServeOptions, start};

/// The default wait after the last client leaves (a window reloading, an app restarting).
const IDLE: Duration = Duration::from_secs(10);

/// What `version` prints: what a client of this build sends in `hello`.
#[derive(serde::Serialize)]
struct Version<R, P> {
    release: R,
    protocol: P,
}

fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("serve") => {}
        // What a client of this build sends in `hello`.
        Some("version") => {
            let version = Version {
                release: kchess_service::protocol::release(),
                protocol: kchess_service::protocol::protocol(),
            };
            match serde_json::to_string(&version) {
                Ok(line) => println!("{line}"),
                Err(cause) => {
                    eprintln!("[service] The version could not be written: {cause}");
                    return std::process::ExitCode::FAILURE;
                }
            }
            return std::process::ExitCode::SUCCESS;
        }
        _ => {
            eprintln!(
                "usage: kchess-service serve --profile <dir> [--config <json>] [--idle-ms <ms>]\n       kchess-service version"
            );
            return std::process::ExitCode::from(2);
        }
    }
    let (mut profile, mut config, mut idle) = (None, Config::default(), IDLE);
    while let Some(flag) = args.next() {
        let value = args.next();
        match (flag.as_str(), value) {
            ("--profile", Some(path)) => profile = Some(PathBuf::from(path)),
            ("--config", Some(json)) => match serde_json::from_str(&json) {
                Ok(parsed) => config = parsed,
                Err(error) => {
                    eprintln!("kchess-service: invalid --config: {error}");
                    return std::process::ExitCode::from(2);
                }
            },
            ("--idle-ms", Some(ms)) => match ms.parse::<u64>() {
                Ok(ms) => idle = Duration::from_millis(ms),
                Err(error) => {
                    eprintln!("kchess-service: invalid --idle-ms: {error}");
                    return std::process::ExitCode::from(2);
                }
            },
            (flag, _) => {
                eprintln!("kchess-service: unknown or incomplete option {flag}");
                return std::process::ExitCode::from(2);
            }
        }
    }
    let Some(profile) = profile else {
        eprintln!("kchess-service: --profile is required");
        return std::process::ExitCode::from(2);
    };
    let runtime = match kchess_service::core_runtime() {
        Ok(runtime) => runtime,
        Err(error) => {
            return not_started(&StartReport::Failed {
                message: format!("The KChess core could not start: {error}"),
            });
        }
    };
    kchess_service::runtime::remove_other_releases();
    let options = ServeOptions {
        config: Config {
            data_dir: profile,
            ..config
        },
        idle,
    };
    match runtime.block_on(start(options)) {
        Ok(serving) => {
            report(&StartReport::Ready);
            runtime.block_on(serving.run());
            std::process::ExitCode::SUCCESS
        }
        Err(refused) => not_started(&refused),
    }
}

fn report(started: &StartReport) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(started.line().as_bytes());
    let _ = out.flush();
}

fn not_started(started: &StartReport) -> std::process::ExitCode {
    report(started);
    match started {
        StartReport::Failed { message } => eprintln!("kchess-service: {message}"),
        StartReport::AlreadyRunning => {
            eprintln!("kchess-service: A KChess core is already running for this profile.");
        }
        StartReport::Ready => {}
    }
    std::process::ExitCode::FAILURE
}
