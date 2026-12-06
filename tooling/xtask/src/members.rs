//! What each workspace member is: the one table `check`, `licenses`, `hack` and `package`
//! ask whether a member ships, is the app, or is tooling. A member it does not name is
//! a headless library: shipped only through the programs that depend on it, tested under the
//! coverage gate. `hack` refuses one no program depends on, which belongs here.

/// What a workspace member is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The GPUI app: shipped, its views checked by its end-to-end suite rather than by coverage,
    /// its tests under `cargo test` (one binary whose tests each start GPUI).
    App,
    /// A GPUI crate every page builds on (`kchess-ui` and `kchess-ui-*`: the design system, the
    /// app's services, the board, the lists, the shell's pages, the explorer): shipped inside the
    /// app, its views checked by the app's end-to-end suite rather than by coverage, its own tests
    /// run with the headless members'.
    Ui,
    /// One of the app's pages (`kchess-page-*`), built on the `Ui` crates and named by no other
    /// page (`boundaries`); otherwise as `Ui`.
    Page,
    /// A program every package ships beside the app.
    Program,
    /// A headless library.
    Library,
    /// A library only the app depends on (the tray, the PDF reader, the diagram reader, the
    /// updater): shipped inside it and tested under the coverage gate like a headless one, but
    /// not headless, so the hack leaves its dependencies out.
    AppLibrary,
    /// This tooling and the stand-in Lichess it shares with the app's tests (`kchess-standin`),
    /// checked by running them.
    Tooling,
    /// A library only tests link (`kchess-core-testkit`, what the core crates' tests share): only
    /// ever a dev-dependency (`dependencies`), so nothing shipped builds it, and checked by the
    /// tests that use it. It takes the prefix of the layer whose tests it serves, and fails the
    /// test that called it with `expect`, as test code does.
    TestSupport,
    /// The workspace hack (`crates/kchess-hack`): every member depends on it only so their
    /// dependencies build with one feature set; nothing ships its own dependencies.
    Hack,
}

/// The app's package.
pub const APP: &str = "kchess-gpui";

/// The app's sources from the repository root: its own and its UI crates' (`ui()`), which
/// the app's rules of look (`boundaries`) and its icons (`icons`) are read from.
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

/// The role of the member `name`.
pub fn role(name: &str) -> Role {
    ROLES
        .iter()
        .find(|(member, _)| *member == name)
        .map_or(Role::Library, |(_, role)| *role)
}

/// The crates whose programs every package ships: the app, the core service, the command line
/// and the speech helper. They are built for release, attributed (`licenses`), and checked for
/// `unwrap` (`check`).
pub fn shipped() -> impl Iterator<Item = &'static str> {
    ROLES
        .iter()
        .filter(|(_, role)| matches!(role, Role::App | Role::Program))
        .map(|(name, _)| *name)
}

/// The members outside the coverage totals: the app's views (its own and its UI crates') are
/// checked by its end-to-end suite, this tooling by running it, and the tests' own helpers by the
/// tests that use them. Their tests still run.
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

/// The members only tests link (`Role::TestSupport`): `dependencies` holds every other member to
/// naming them only as a dev-dependency.
#[cfg(test)]
pub fn test_support() -> impl Iterator<Item = &'static str> {
    ROLES
        .iter()
        .filter(|(_, role)| *role == Role::TestSupport)
        .map(|(name, _)| *name)
}

/// Whether `file` is a workspace manifest or the lock, which add and drop dependencies.
pub fn is_manifest(file: &str) -> bool {
    file == "Cargo.lock" || file == "Cargo.toml" || file.ends_with("/Cargo.toml")
}

/// The app's UI crates: those every page builds on (`Role::Ui`) and the pages (`Role::Page`).
pub fn ui() -> impl Iterator<Item = &'static str> {
    ROLES
        .iter()
        .filter(|(_, role)| matches!(role, Role::Ui | Role::Page))
        .map(|(name, _)| *name)
}

/// Whether `name` is headless: neither the app, nor its UI crates or libraries, nor tooling, nor
/// the hack. The hack never makes a headless member build the app's or xtask's dependencies.
pub fn headless(name: &str) -> bool {
    matches!(role(name), Role::Program | Role::Library)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the name `name` says its layer, as ARCHITECTURE.md's "Crate names" has it: the crates
    /// every page builds on are `kchess-ui` and `kchess-ui-*`, the pages `kchess-page-*`, and
    /// `kchess-core` and `kchess-core-*` the headless core, a library. No other member takes those
    /// prefixes, so a page, a UI crate and a core service are told apart by name alone.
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
            // The tests' helpers of a layer take its prefix: the core's are `kchess-core-testkit`.
            Role::TestSupport => !ui && !page && name.ends_with("-testkit"),
            Role::App | Role::Program | Role::AppLibrary | Role::Tooling | Role::Hack => {
                !ui && !page && !core
            }
        }
    }

    /// Every member the table names is in the workspace, so a renamed one cannot fall back to a
    /// library unnoticed.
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

    /// The app, its UI crates and this tooling are outside the coverage totals; the programs ship.
    #[test]
    fn the_app_and_tooling_are_uncovered() {
        assert_eq!(
            uncovered().collect::<Vec<_>>(),
            [
                APP,
                "kchess-ui",
                "kchess-ui-app",
                "kchess-ui-audio",
                "kchess-ui-data",
                "kchess-ui-board",
                "kchess-ui-nav",
                "kchess-ui-explorer",
                "kchess-ui-reader",
                "kchess-page-analysis",
                "kchess-page-books",
                "kchess-page-computer",
                "kchess-page-puzzles",
                "kchess-page-history",
                "kchess-page-insights",
                "kchess-page-database",
                "kchess-page-editor",
                "kchess-page-friends",
                "kchess-page-home",
                "kchess-page-local",
                "kchess-page-online",
                "kchess-page-openings",
                "kchess-page-players",
                "kchess-page-practice",
                "kchess-page-settings",
                "kchess-page-studies",
                "kchess-page-teams",
                "kchess-page-tournaments",
                "kchess-page-watch",
                "xtask",
                "kchess-standin",
                "kchess-core-testkit"
            ]
        );
        assert_eq!(test_support().collect::<Vec<_>>(), ["kchess-core-testkit"]);
        assert_eq!(
            ui().collect::<Vec<_>>(),
            [
                "kchess-ui",
                "kchess-ui-app",
                "kchess-ui-audio",
                "kchess-ui-data",
                "kchess-ui-board",
                "kchess-ui-nav",
                "kchess-ui-explorer",
                "kchess-ui-reader",
                "kchess-page-analysis",
                "kchess-page-books",
                "kchess-page-computer",
                "kchess-page-puzzles",
                "kchess-page-history",
                "kchess-page-insights",
                "kchess-page-database",
                "kchess-page-editor",
                "kchess-page-friends",
                "kchess-page-home",
                "kchess-page-local",
                "kchess-page-online",
                "kchess-page-openings",
                "kchess-page-players",
                "kchess-page-practice",
                "kchess-page-settings",
                "kchess-page-studies",
                "kchess-page-teams",
                "kchess-page-tournaments",
                "kchess-page-watch",
            ]
        );
        assert_eq!(
            shipped().collect::<Vec<_>>(),
            [APP, "kchess-service", "kchess-cli", "kchess-voice"]
        );
    }

    /// Every member's name says its layer (ARCHITECTURE.md's "Crate names"), so a page cannot
    /// be told for a service again: a new page is `kchess-page-*` and in the table, or this fails.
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
    fn a_name_against_its_role_is_refused() {
        assert!(name_fits("kchess-ui", Role::Ui) && name_fits("kchess-ui-board", Role::Ui));
        assert!(name_fits("kchess-page-puzzles", Role::Page));
        assert!(name_fits("kchess-core", Role::Library));
        assert!(name_fits("kchess-core-store", Role::Library));
        assert!(
            name_fits("kchess-domain", Role::Library) && name_fits("kchess-cli", Role::Program)
        );
        // A page or a UI crate without its prefix, as they were named before 2026-12.
        assert!(!name_fits("kchess-puzzles", Role::Page) && !name_fits("kchess-board", Role::Ui));
        assert!(!name_fits("kchess-page", Role::Page));
        // A prefix taken by a member of another layer, or only half of it.
        assert!(!name_fits("kchess-page-puzzles", Role::Ui));
        assert!(!name_fits("kchess-ui-board", Role::Library));
        assert!(!name_fits("kchess-core-ui", Role::Program));
        assert!(!name_fits("kchess-core-tray", Role::AppLibrary));
        assert!(name_fits("kchess-uikit", Role::Library) && !name_fits("kchess-uikit", Role::Ui));
        // The tests' helpers of the core take its prefix, and say what they are.
        assert!(name_fits("kchess-core-testkit", Role::TestSupport));
        assert!(!name_fits("kchess-core-store", Role::TestSupport));
        assert!(!name_fits("kchess-ui-testkit", Role::TestSupport));
    }

    /// Each crate's folder is its package's name (`crates/<name>`), so a crate is found by its name.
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

    /// Every headless library's root (`crates/<name>/src/lib.rs`) warns of a `pub` item no other
    /// crate can reach, which CI's `-D warnings` refuses, so the core's crates export only what
    /// another crate names: before this, kchess-core-gamedb exported 192 items where other crates
    /// named 66.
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

    /// The app's sources are its own and each of its UI crates', so a new page's are read too.
    #[test]
    fn the_app_sources_are_its_ui_crates() {
        let expected: Vec<String> = std::iter::once("apps/gpui/src".to_string())
            .chain(ui().map(|name| format!("crates/{name}/src")))
            .collect();
        assert_eq!(APP_SOURCES.to_vec(), expected);
    }

    /// Every root the app is built from, its UI crates' (`Role::Ui`), its pages' and the libraries
    /// only it depends on (`Role::AppLibrary`), warns of a `pub` item no other crate can reach,
    /// which CI's `-D warnings` refuses, so each exports only what another crate names: before
    /// this, Practice exported 179 items where the app named about 23.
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
