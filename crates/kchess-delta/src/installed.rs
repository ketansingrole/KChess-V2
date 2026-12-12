use std::ffi::OsString;
use std::path::PathBuf;

pub const MAC_BUNDLE: &str = "KChess.app";
pub const STOCKFISH: &str = "stockfish";
pub const FAIRY_STOCKFISH: &str = "fairy-stockfish";
pub const SERVICE: &str = "kchess-service";
pub const CLI: &str = "kchess-cli";
pub const VOICE: &str = "voice";
pub const VOICE_HELPER: &str = "kchess-voice";

pub fn program(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

pub const PROFILE: &str = "KChess";

pub const BUILT_FAIRY: &str = "fairy-stockfish/bin";
pub const BUILT_VOICE: &str = "voice-runtime";

pub fn own_profile(var: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    let var = |name: &str| var(name).filter(|value| !value.is_empty());
    let home = var("HOME")
        .or_else(|| var("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support").join(PROFILE)
    } else if cfg!(windows) {
        var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
            .join(PROFILE)
    } else {
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| home.join(".config"))
            .join(PROFILE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn the_own_profile_is_in_the_platforms_application_data() {
        let profile = own_profile(env(&[
            ("HOME", "/home/me"),
            ("XDG_CONFIG_HOME", "/xdg"),
            ("APPDATA", "C:/Users/me/AppData/Roaming"),
        ]));
        let expected = if cfg!(target_os = "macos") {
            "/home/me/Library/Application Support/KChess"
        } else if cfg!(windows) {
            "C:/Users/me/AppData/Roaming/KChess"
        } else {
            "/xdg/KChess"
        };
        assert_eq!(profile, PathBuf::from(expected));
        if cfg!(all(unix, not(target_os = "macos"))) {
            let relative = own_profile(env(&[("HOME", "/home/me"), ("XDG_CONFIG_HOME", "xdg")]));
            assert_eq!(relative, PathBuf::from("/home/me/.config/KChess"));
            let empty = own_profile(env(&[("HOME", "/home/me"), ("XDG_CONFIG_HOME", "")]));
            assert_eq!(empty, PathBuf::from("/home/me/.config/KChess"));
        }
    }
}
