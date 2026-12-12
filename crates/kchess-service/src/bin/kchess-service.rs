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
    let Serve {
        profile,
        config,
        idle,
        runtime: runtime_dir,
    } = match serve_arguments(args) {
        Ok(arguments) => arguments,
        Err(wrong) => {
            report_not_started(&StartReport::failed(
                kchess_contracts::said::the_kchess_core_could_not_start(wrong.clone()),
            ));
            return std::process::ExitCode::from(2);
        }
    };
    let runtime = match kchess_service::core_runtime() {
        Ok(runtime) => runtime,
        Err(error) => {
            return not_started(&StartReport::failed(
                kchess_contracts::said::the_kchess_core_could_not_start(error.to_string()),
            ));
        }
    };
    if let Some(root) = runtime_dir.or_else(kchess_service::discovery::runtime_dir) {
        kchess_service::runtime::remove_other_releases(&root);
    }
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

struct Serve {
    profile: PathBuf,
    config: Config,
    idle: Duration,
    runtime: Option<PathBuf>,
}

fn serve_arguments(mut args: impl Iterator<Item = String>) -> Result<Serve, String> {
    let (mut profile, mut config, mut idle, mut runtime) = (None, Config::default(), IDLE, None);
    while let Some(flag) = args.next() {
        let value = args.next();
        match (flag.as_str(), value) {
            ("--profile", Some(path)) => profile = Some(PathBuf::from(path)),
            ("--config", Some(json)) => {
                config = serde_json::from_str(&json)
                    .map_err(|error| format!("invalid --config: {error}"))?;
            }
            ("--runtime", Some(path)) => runtime = Some(PathBuf::from(path)),
            ("--idle-ms", Some(ms)) => {
                let ms = ms
                    .parse::<u64>()
                    .map_err(|error| format!("invalid --idle-ms: {error}"))?;
                idle = Duration::from_millis(ms);
            }
            (flag, _) => return Err(format!("unknown or incomplete option {flag}")),
        }
    }
    let profile = profile.ok_or("--profile is required")?;
    Ok(Serve {
        profile,
        config,
        idle,
        runtime,
    })
}

fn report(started: &StartReport) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(started.line().as_bytes());
    let _ = out.flush();
}

fn not_started(started: &StartReport) -> std::process::ExitCode {
    report_not_started(started);
    std::process::ExitCode::FAILURE
}

fn report_not_started(started: &StartReport) {
    report(started);
    match started {
        StartReport::Failed { message, .. } => eprintln!("kchess-service: {message}"),
        StartReport::AlreadyRunning => {
            eprintln!("kchess-service: A KChess core is already running for this profile.");
        }
        StartReport::Ready => {}
    }
}
