#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    App,
    Ui,
    Page,
    Program,
    Library,
    AppLibrary,
    Tooling,
    TestSupport,
    Hack,
}

pub const APP: &str = "kchess-gpui";

pub const APP_SOURCES: [&str; 29] = [
    "apps/gpui/src",
    "crates/kchess-ui/src",
    "crates/kchess-ui-app/src",
    "crates/kchess-ui-audio/src",
    "crates/kchess-ui-data/src",
    "crates/kchess-ui-board/src",
    "crates/kchess-ui-nav/src",
    "crates/kchess-ui-explorer/src",
    "crates/kchess-ui-reader/src",
    "crates/kchess-page-analysis/src",
    "crates/kchess-page-books/src",
    "crates/kchess-page-computer/src",
    "crates/kchess-page-puzzles/src",
    "crates/kchess-page-history/src",
    "crates/kchess-page-insights/src",
    "crates/kchess-page-database/src",
    "crates/kchess-page-editor/src",
    "crates/kchess-page-friends/src",
    "crates/kchess-page-home/src",
    "crates/kchess-page-local/src",
    "crates/kchess-page-online/src",
    "crates/kchess-page-openings/src",
    "crates/kchess-page-players/src",
    "crates/kchess-page-practice/src",
    "crates/kchess-page-settings/src",
    "crates/kchess-page-studies/src",
    "crates/kchess-page-teams/src",
    "crates/kchess-page-tournaments/src",
    "crates/kchess-page-watch/src",
];

const ROLES: [(&str, Role); 40] = [
    (APP, Role::App),
    ("kchess-ui", Role::Ui),
    ("kchess-ui-app", Role::Ui),
    ("kchess-ui-audio", Role::Ui),
    ("kchess-ui-data", Role::Ui),
    ("kchess-ui-board", Role::Ui),
    ("kchess-ui-nav", Role::Ui),
    ("kchess-ui-explorer", Role::Ui),
    ("kchess-ui-reader", Role::Ui),
    ("kchess-page-analysis", Role::Page),
    ("kchess-page-books", Role::Page),
    ("kchess-page-computer", Role::Page),
    ("kchess-page-puzzles", Role::Page),
    ("kchess-page-history", Role::Page),
    ("kchess-page-insights", Role::Page),
    ("kchess-page-database", Role::Page),
    ("kchess-page-editor", Role::Page),
    ("kchess-page-friends", Role::Page),
    ("kchess-page-home", Role::Page),
    ("kchess-page-local", Role::Page),
    ("kchess-page-online", Role::Page),
    ("kchess-page-openings", Role::Page),
    ("kchess-page-players", Role::Page),
    ("kchess-page-practice", Role::Page),
    ("kchess-page-settings", Role::Page),
    ("kchess-page-studies", Role::Page),
    ("kchess-page-teams", Role::Page),
    ("kchess-page-tournaments", Role::Page),
    ("kchess-page-watch", Role::Page),
    ("kchess-background", Role::AppLibrary),
    ("kchess-books", Role::AppLibrary),
    ("kchess-recognise", Role::AppLibrary),
    ("kchess-updater", Role::AppLibrary),
    ("kchess-service", Role::Program),
    ("kchess-cli", Role::Program),
    ("kchess-voice", Role::Program),
    ("xtask", Role::Tooling),
    ("kchess-standin", Role::Tooling),
    ("kchess-core-testkit", Role::TestSupport),
    ("kchess-hack", Role::Hack),
];

pub fn role(name: &str) -> Role {
    ROLES
        .iter()
        .find(|(member, _)| *member == name)
        .map_or(Role::Library, |(_, role)| *role)
}

pub fn shipped() -> impl Iterator<Item = &'static str> {
    ROLES
        .iter()
        .filter(|(_, role)| matches!(role, Role::App | Role::Program))
        .map(|(name, _)| *name)
}

pub fn uncovered() -> impl Iterator<Item = &'static str> {
    ROLES
        .iter()
        .filter(|(_, role)| {
            matches!(
                role,
                Role::App | Role::Ui | Role::Page | Role::Tooling | Role::TestSupport
            )
        })
        .map(|(name, _)| *name)
}

#[cfg(test)]
pub fn test_support() -> impl Iterator<Item = &'static str> {
    ROLES
        .iter()
        .filter(|(_, role)| *role == Role::TestSupport)
        .map(|(name, _)| *name)
}

pub fn is_manifest(file: &str) -> bool {
    file == "Cargo.lock" || file == "Cargo.toml" || file.ends_with("/Cargo.toml")
}

pub fn ui() -> impl Iterator<Item = &'static str> {
    ROLES
        .iter()
        .filter(|(_, role)| matches!(role, Role::Ui | Role::Page))
        .map(|(name, _)| *name)
}

pub fn headless(name: &str) -> bool {
    matches!(role(name), Role::Program | Role::Library)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name_fits(name: &str, role: Role) -> bool {
        let layer = |prefix: &str| {
            name == prefix
                || name
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('-'))
        };
        let (ui, page, core) = (
            layer("kchess-ui"),
            layer("kchess-page"),
            layer("kchess-core"),
        );
        match role {
            Role::Ui => ui,
            Role::Page => page && name != "kchess-page",
            Role::Library => !ui && !page,
            Role::TestSupport => !ui && !page && name.ends_with("-testkit"),
            Role::App | Role::Program | Role::AppLibrary | Role::Tooling | Role::Hack => {
                !ui && !page && !core
            }
        }
    }

    #[test]
    fn the_table_names_workspace_members() {
        let members = crate::check::members().unwrap();
        for (name, _) in ROLES {
            assert!(members.iter().any(|member| member == name), "{name}");
        }
        assert_eq!(role("kchess-core"), Role::Library);
        assert!(headless("kchess-core") && headless("kchess-cli"));
        assert!(!headless(APP) && !headless("xtask") && !headless("kchess-hack"));
        assert!(!headless("kchess-standin") && !headless("kchess-core-testkit"));
        assert!(
            !headless("kchess-ui") && !headless("kchess-ui-app") && !headless("kchess-ui-board")
        );
        assert!(!headless("kchess-ui-audio") && !headless("kchess-ui-data"));
        assert!(!headless("kchess-ui-nav") && !headless("kchess-page-puzzles"));
        assert!(!headless("kchess-ui-explorer") && !headless("kchess-page-analysis"));
        assert!(!headless("kchess-page-history") && !headless("kchess-page-home"));
        assert!(!headless("kchess-page-database") && !headless("kchess-page-insights"));
        assert!(!headless("kchess-page-local") && !headless("kchess-page-practice"));
        assert!(!headless("kchess-page-studies") && !headless("kchess-page-watch"));
        assert!(!headless("kchess-page-teams") && !headless("kchess-page-friends"));
        assert!(!headless("kchess-page-tournaments") && !headless("kchess-page-settings"));
        assert!(!headless("kchess-page-online"));
        assert!(!headless("kchess-background") && !headless("kchess-books"));
        assert!(!headless("kchess-recognise") && !headless("kchess-ui-reader"));
        assert!(!headless("kchess-updater") && !headless("kchess-page-openings"));
        assert!(
            !headless("kchess-page-players")
                && !headless("kchess-page-computer")
                && !headless("kchess-page-editor")
                && !headless("kchess-page-books")
        );
    }

    #[test]
    fn every_members_name_says_its_layer() {
        let wrong: Vec<String> = crate::check::members()
            .unwrap()
            .into_iter()
            .filter(|name| !name_fits(name, role(name)))
            .map(|name| format!("{name} ({:?})", role(&name)))
            .collect();
        assert!(
            wrong.is_empty(),
            "named against its role (ARCHITECTURE.md, Crate names): {wrong:?}"
        );
    }

    #[test]
    fn each_crates_folder_is_its_name() {
        let crates = crate::util::root().join("crates");
        for entry in std::fs::read_dir(&crates).unwrap() {
            let folder = entry.unwrap().path();
            let Ok(text) = std::fs::read_to_string(folder.join("Cargo.toml")) else {
                continue;
            };
            let name = folder.file_name().unwrap().to_string_lossy().into_owned();
            assert!(
                text.lines()
                    .any(|line| line == format!("name = \"{name}\"")),
                "crates/{name} holds another package"
            );
        }
    }

    #[test]
    fn every_headless_library_root_warns_of_unreachable_pub() {
        const WARN: &str = "#![warn(unreachable_pub)]";
        let missing: Vec<String> = crate::check::members()
            .unwrap()
            .into_iter()
            .filter(|name| headless(name))
            .filter(|name| {
                let lib = crate::util::root().join(format!("crates/{name}/src/lib.rs"));
                std::fs::read_to_string(lib)
                    .is_ok_and(|text| !text.lines().any(|line| line == WARN))
            })
            .collect();
        assert!(missing.is_empty(), "{missing:?} lack {WARN:?}");
    }

    #[test]
    fn every_ui_page_and_app_library_root_warns_of_unreachable_pub() {
        const WARN: &str = "#![warn(unreachable_pub)]";
        let held: Vec<&str> = ROLES
            .iter()
            .filter(|(_, role)| matches!(role, Role::Ui | Role::Page | Role::AppLibrary))
            .map(|(name, _)| *name)
            .collect();
        for name in [
            "kchess-ui",
            "kchess-ui-app",
            "kchess-ui-audio",
            "kchess-ui-data",
            "kchess-ui-board",
            "kchess-ui-nav",
            "kchess-ui-explorer",
            "kchess-ui-reader",
            "kchess-page-practice",
            "kchess-background",
            "kchess-books",
            "kchess-recognise",
            "kchess-updater",
        ] {
            assert!(held.contains(&name), "{name}");
        }
        let missing: Vec<&str> = held
            .into_iter()
            .filter(|name| {
                let lib = crate::util::root().join(format!("crates/{name}/src/lib.rs"));
                !std::fs::read_to_string(lib)
                    .unwrap()
                    .lines()
                    .any(|line| line == WARN)
            })
            .collect();
        assert!(missing.is_empty(), "{missing:?} lack {WARN:?}");
    }

    #[test]
    fn the_app_sources_are_the_apps() {
        let manifest = crate::util::root()
            .join(APP_SOURCES[0])
            .with_file_name("Cargo.toml");
        let text = std::fs::read_to_string(manifest).unwrap();
        assert!(text.contains(&format!("name = \"{APP}\"")));
    }
}
