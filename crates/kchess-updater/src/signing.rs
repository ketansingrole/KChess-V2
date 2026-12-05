//! Whether a downloaded package is signed as the running app is: the same signer, so an update
//! never swaps in a build someone else made.

use super::*;

/// Who signed a program: whether its signature holds, the signer (a macOS team or a Windows
/// certificate's subject; none when ad hoc or unsigned) and, on macOS, the app's identifier.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Signer {
    pub(crate) valid: bool,
    pub(crate) identity: Option<String>,
    pub(crate) app: Option<String>,
}

/// An update must be signed as well as the app it replaces, by the same signer, as the same app.
/// An unsigned app (a Linux package, or a build without credentials) relies on the checksum.
pub(crate) fn signed_alike(running: &Signer, update: &Signer) -> Result<(), String> {
    if running.valid && !update.valid {
        return Err("The update's signature is not valid".into());
    }
    if running.identity.is_some() && update.identity != running.identity {
        return Err("The update is not signed by KChess's developer".into());
    }
    if running.app.is_some() && update.app != running.app {
        return Err("The update is not KChess".into());
    }
    Ok(())
}

/// The signature of `path`, a bundle or program of `package`'s kind, as `tools` read it.
pub(crate) fn signer(tools: &Tools, package: Package, path: &Path) -> Signer {
    match package {
        Package::MacZip => Signer {
            valid: succeeds(codesign_verify(tools, path, None)),
            ..codesign_details(&stderr_of(codesign_display(tools, path)))
        },
        Package::WindowsInstaller => authenticode(&stdout_of(authenticode_command(tools, path))),
        Package::AppImage | Package::Deb => Signer::default(),
    }
}

/// `codesign --verify` of the bundle at `path`, against `requirement` when there is one: whether
/// its signature holds. The path last, after every option.
pub(crate) fn codesign_verify(tools: &Tools, path: &Path, requirement: Option<&str>) -> Command {
    let mut codesign = Command::new(&tools.codesign);
    codesign.args(["--verify", "--deep", "--strict"]);
    if let Some(requirement) = requirement {
        codesign.args(["-R", requirement]);
    }
    codesign.arg(path);
    codesign
}

/// `codesign --display` of the bundle at `path`, which describes its signature on stderr.
fn codesign_display(tools: &Tools, path: &Path) -> Command {
    let mut codesign = Command::new(&tools.codesign);
    codesign.args(["--display", "--verbose=2"]).arg(path);
    codesign
}

/// The signer and the app `codesign --display --verbose=2` names: its `TeamIdentifier=` and
/// `Identifier=` lines, none when absent or `not set` (an ad hoc signature has no team).
pub(crate) fn codesign_details(details: &str) -> Signer {
    let field = |key: &str| {
        details
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "not set")
            .map(str::to_string)
    };
    Signer {
        valid: false,
        identity: field("TeamIdentifier="),
        app: field("Identifier="),
    }
}

/// PowerShell asked for the Authenticode signature of `path`: its status, then its signer's
/// certificate subject, one to a line. The path goes by the environment, never into the
/// script's text.
fn authenticode_command(tools: &Tools, path: &Path) -> Command {
    let mut powershell = Command::new(&tools.powershell);
    #[cfg(windows)]
    {
        // No console window flashes up beside the app while the signature is checked.
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        powershell.creation_flags(CREATE_NO_WINDOW);
    }
    powershell
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$s = Get-AuthenticodeSignature -LiteralPath $env:KCHESS_SIGNED; \
             \"$($s.Status)`n$($s.SignerCertificate.Subject)\"",
        ])
        .env("KCHESS_SIGNED", path);
    powershell
}

/// The signer `authenticode_command` printed: valid only when its status is `Valid`, and then
/// signed by its certificate's subject.
pub(crate) fn authenticode(output: &str) -> Signer {
    let mut lines = output.lines().map(str::trim);
    let valid = lines.next() == Some("Valid");
    Signer {
        valid,
        identity: lines
            .next()
            .filter(|subject| valid && !subject.is_empty())
            .map(str::to_string),
        app: None,
    }
}

/// Whether `command` ran and succeeded; what it printed is not wanted.
#[allow(
    clippy::disallowed_methods,
    reason = "the updater's own thread runs it (`on_runtime`); allowed, not expected, since some platforms' builds have no such call"
)]
fn succeeds(mut command: Command) -> bool {
    command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// What `command` printed on stderr; nothing when it could not run.
#[allow(
    clippy::disallowed_methods,
    reason = "the updater's own thread runs it (`on_runtime`); allowed, not expected, since some platforms' builds have no such call"
)]
fn stderr_of(mut command: Command) -> String {
    command
        .output()
        .map(|output| String::from_utf8_lossy(&output.stderr).to_string())
        .unwrap_or_default()
}

/// What `command` printed on stdout; nothing when it could not run.
#[allow(
    clippy::disallowed_methods,
    reason = "the updater's own thread runs it (`on_runtime`); allowed, not expected, since some platforms' builds have no such call"
)]
fn stdout_of(mut command: Command) -> String {
    command
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).to_string())
        .unwrap_or_default()
}

/// The running app's signature, which an update for `install` must share: on Windows its
/// program's (`exe`; unsigned when not known), elsewhere its installation's.
pub(crate) fn running_signer(tools: &Tools, install: &Install, exe: Option<&Path>) -> Signer {
    match install.package {
        Package::WindowsInstaller => exe
            .map(|exe| signer(tools, install.package, exe))
            .unwrap_or_default(),
        package => signer(tools, package, &install.path),
    }
}

/// Whether `staged`, an update for `install` of `package`'s kind, is signed as the running app.
pub(crate) fn signed_as_running(
    tools: &Tools,
    package: Package,
    install: &Install,
    staged: &Path,
) -> Result<(), String> {
    let exe = std::env::current_exe().ok();
    let running = running_signer(tools, install, exe.as_deref());
    signed_alike(&running, &signer(tools, package, staged))?;
    if package == Package::MacZip
        && let (Some(team), Some(app)) = (&running.identity, &running.app)
        && !meets_requirement(tools, staged, &developer_requirement(app, team))
    {
        return Err("The update is not signed by KChess's developer".into());
    }
    Ok(())
}

/// What a Developer ID build's update must satisfy: signed through Apple's own certificate
/// chain, as `app`, by `team`. The team and identifier `codesign --display` prints are the
/// bundle's own claims, which a self-signed certificate can make; this requirement is not.
pub(crate) fn developer_requirement(app: &str, team: &str) -> String {
    format!(
        "=anchor apple generic and identifier \"{app}\" and certificate leaf[subject.OU] = \"{team}\""
    )
}

/// Whether the bundle at `path` passes `codesign --verify` against `requirement`.
pub(crate) fn meets_requirement(tools: &Tools, path: &Path, requirement: &str) -> bool {
    succeeds(codesign_verify(tools, path, Some(requirement)))
}
