use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use kchess_delta::hex;

pub const INFO_FILE: &str = "core.json";
pub const TOKEN_FILE: &str = "core.token";
pub const START_LOCK: &str = "core.start.lock";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CoreInfo {
    pub pid: u32,
    pub socket: String,
    pub release: String,
    pub protocol: String,
    pub started_at: u64,
}

pub fn canonical(profile: &Path) -> std::io::Result<PathBuf> {
    let real = std::fs::canonicalize(profile)?;
    if cfg!(windows) {
        return Ok(plain_windows(&real.to_string_lossy()).map_or(real, PathBuf::from));
    }
    Ok(real)
}

fn plain_windows(path: &str) -> Option<String> {
    let rest = path.strip_prefix(r"\\?\")?;
    let plain = match rest.strip_prefix(r"UNC\") {
        Some(share) => format!(r"\\{share}"),
        None if matches!(rest.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic()) => {
            rest.to_string()
        }
        None => return None,
    };
    (plain.len() < 260).then_some(plain)
}

#[cfg(unix)]
fn profile_hash(profile: &Path) -> String {
    let mut hash = Sha256::new();
    hash.update(profile.to_string_lossy().as_bytes());
    hex(&hash.finalize()[..8])
}

#[cfg(unix)]
fn private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let metadata = std::fs::symlink_metadata(dir)?;
    if !metadata.is_dir() || metadata.uid() != rustix::process::getuid().as_raw() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("{} is not a folder of this user", dir.display()),
        ));
    }
    if metadata.permissions().mode() & 0o077 != 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(unix)]
pub fn socket_path(profile: &Path) -> std::io::Result<PathBuf> {
    let uid = rustix::process::getuid().as_raw();
    let name = format!("core-{}.sock", profile_hash(profile));
    let base = kchess_host::env::var_os("XDG_RUNTIME_DIR")
        .or_else(|| kchess_host::env::var_os("TMPDIR"))
        .map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
    let dir = socket_dir(&base, uid, &name, kchess_host::app_store());
    private_dir(&dir)?;
    Ok(dir.join(name))
}

#[cfg(unix)]
fn socket_dir(base: &Path, uid: u32, name: &str, sandboxed: bool) -> PathBuf {
    if sandboxed {
        return base.to_path_buf();
    }
    let dir = base.join(format!("kchess-{uid}"));
    if dir.join(name).as_os_str().len() >= 100 {
        return PathBuf::from("/tmp").join(format!("kchess-{uid}"));
    }
    dir
}

#[cfg(windows)]
#[expect(
    clippy::disallowed_methods,
    reason = "the user Windows signed in, which names the pipe; no test switches it"
)]
pub fn socket_path(profile: &Path) -> std::io::Result<PathBuf> {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let mut hash = Sha256::new();
    hash.update(user.as_bytes());
    hash.update(profile.to_string_lossy().as_bytes());
    Ok(PathBuf::from(format!(
        r"\\.\pipe\kchess-core-{}",
        hex(&hash.finalize()[..8])
    )))
}

pub use kchess_host::disk::write_private;

pub fn new_token() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(hex(&bytes))
}

#[doc(hidden)]
pub fn read_token(profile: &Path) -> std::io::Result<String> {
    Ok(std::fs::read_to_string(profile.join(TOKEN_FILE))?
        .trim()
        .to_string())
}

#[doc(hidden)]
pub fn read_info(profile: &Path) -> Option<CoreInfo> {
    let text = std::fs::read_to_string(profile.join(INFO_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn same_token(given: &str, expected: &str) -> bool {
    let (given, expected) = (given.as_bytes(), expected.as_bytes());
    given.len() == expected.len()
        && given
            .iter()
            .zip(expected)
            .fold(0u8, |difference, (a, b)| difference | (a ^ b))
            == 0
}

pub fn runtime_dir() -> Option<PathBuf> {
    if let Some(dir) = kchess_host::dev_override("KCHESS_RUNTIME_DIR") {
        return Some(PathBuf::from(dir).join("core"));
    }
    #[cfg(target_os = "macos")]
    let base = kchess_host::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support/KChess Runtime"));
    #[cfg(windows)]
    let base = kchess_host::env::var_os("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("KChess Runtime"));
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = kchess_host::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            kchess_host::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
        })
        .map(|data| data.join("kchess-runtime"));
    base.map(|base| base.join("core"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn private_files_are_owner_only_whatever_was_left() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().expect("a folder");
        let token = folder.path().join(TOKEN_FILE);
        let mut leftover = token.as_os_str().to_owned();
        leftover.push(".tmp");
        std::fs::write(&leftover, "old").expect("a leftover");
        std::fs::set_permissions(&leftover, std::fs::Permissions::from_mode(0o644))
            .expect("its mode");
        write_private(&token, b"secret").expect("written");
        let mode = std::fs::metadata(&token)
            .expect("the token")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(std::fs::read(&token).expect("the token"), b"secret");
        write_private(&folder.path().join(INFO_FILE), b"{}").expect("written beside it");
        assert_eq!(std::fs::read(&token).expect("the token"), b"secret");
    }

    #[test]
    fn tokens_compare_whole() {
        let token = new_token().expect("random bytes");
        assert_eq!(token.len(), 64);
        assert!(same_token(&token, &token));
        assert!(!same_token(&token, &token[..63]));
        assert!(!same_token("a".repeat(64).as_str(), &"b".repeat(64)));
        assert_ne!(token, new_token().expect("random bytes"));
    }

    #[test]
    fn windows_profiles_keep_their_usual_spelling() {
        assert_eq!(
            plain_windows(r"\\?\D:\a\profile").as_deref(),
            Some(r"D:\a\profile")
        );
        assert_eq!(
            plain_windows(r"\\?\UNC\server\share\profile").as_deref(),
            Some(r"\\server\share\profile")
        );
        assert_eq!(plain_windows(r"D:\a\profile"), None);
        assert_eq!(plain_windows(r"\\?\Volume{1234}\profile"), None);
        let longest = format!(r"D:\{}", "a".repeat(256));
        assert_eq!(
            plain_windows(&format!(r"\\?\{longest}")).as_deref(),
            Some(longest.as_str())
        );
        assert_eq!(plain_windows(&format!(r"\\?\{longest}a")), None);
        let long = format!(r"\\?\D:\{}", "a".repeat(300));
        assert_eq!(
            plain_windows(&long),
            None,
            "only the verbatim form reaches that far"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_profile_has_one_short_socket_in_a_private_folder() {
        use std::os::unix::fs::PermissionsExt;
        let profile = tempfile::tempdir().expect("profile");
        let path = socket_path(profile.path()).expect("socket path");
        assert_eq!(path, socket_path(profile.path()).expect("again"));
        assert!(path.as_os_str().len() < 104);
        let dir = path.parent().expect("folder");
        let mode = std::fs::metadata(dir).expect("folder").permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let other = tempfile::tempdir().expect("another profile");
        assert_ne!(path, socket_path(other.path()).expect("socket path"));
    }

    #[cfg(unix)]
    #[test]
    fn the_sandbox_puts_the_socket_in_its_own_container() {
        let container =
            Path::new("/Users/someone-with-a-long-name/Library/Containers/com.kchess.app/Data/tmp");
        let name = "core-0123456789abcdef.sock";
        assert_eq!(socket_dir(container, 501, name, true), container);
        assert!(container.join(name).as_os_str().len() < 104);
        assert_eq!(
            socket_dir(container, 501, name, false),
            Path::new("/tmp/kchess-501")
        );
        assert_eq!(
            socket_dir(Path::new("/run/user/501"), 501, name, false),
            Path::new("/run/user/501/kchess-501")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_private_folder_is_this_users_alone() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().expect("root");
        let open = root.path().join("open");
        std::fs::create_dir(&open).expect("folder");
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).expect("mode");
        private_dir(&open).expect("tightened");
        let mode = std::fs::metadata(&open)
            .expect("folder")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
        let file = root.path().join("file");
        std::fs::write(&file, b"").expect("file");
        assert!(private_dir(&file).is_err());
        assert!(private_dir(&root.path().join("missing").join("deeper")).is_err());
    }
}
