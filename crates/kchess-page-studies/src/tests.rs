//! The Studies page over a scripted core, in a shell holding only it: the studies on this
//! computer listed, sorted and searched; one made, imported, opened, renamed, duplicated, deleted
//! and brought back, copied, saved and uploaded to Lichess; and the Lichess tab, whose studies are
//! listed, kept offline, downloaded again and sent the analysis board. The app's end-to-end tests
//! (`apps/gpui/src/e2e/studies.rs`) drive the same over a real core. The rules the page reads
//! (sorting, finding, the grid's rows, an import's chapters) are tested on their own at the end.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use gpui_kit::Pixels;
use gpui_kit::component::WindowExt as _;
use kchess_contracts::CoreError;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AppData, ChapterInput, Library, LichessStudy, LichessStudyCopy, LichessStudyDownload,
    ProfileArea, Reply, Study, StudyChapter, StudyCloud, StudyCommand, StudyCommandResult,
    StudyExport,
};
use kchess_ui_board::analysis::Shown;
use kchess_ui_board::testing::{Opened, PageWindow, RecordingBoard, Started};
use kchess_ui_nav::page::PageView as _;

use super::{Action, StudiesPage};

const ALICE: &str = "alice";

/// Carlsen against Nepomniachtchi at the World Championship.
const WORLD: &str =
    "[Event \"World Championship\"]\n[White \"Carlsen\"]\n[Black \"Nepomniachtchi\"]\n\n1. e4 e5 *";
/// A club game of Smith's.
const CLUB: &str = "[Event \"Club night\"]\n[White \"Smith\"]\n[Black \"Jones\"]\n\n1. d4 d5 *";
const NAJDORF: &str = "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 *";

fn study(id: &str, name: &str, pgn: &str, updated_at: u64) -> Study {
    Study {
        id: id.into(),
        name: name.into(),
        pgn: pgn.into(),
        chapters: vec![StudyChapter {
            id: format!("{id}-c1"),
            name: name.into(),
            pgn: pgn.into(),
        }],
        updated_at: updated_at.into(),
        cloud: None,
    }
}

/// `study`, as the offline copy of Lichess study `remote` of `account`.
fn cloud_copy(id: &str, name: &str, account: &str, remote: &str) -> Study {
    Study {
        cloud: Some(StudyCloud {
            account: account.into(),
            id: remote.into(),
            downloaded_pgn: NAJDORF.into(),
            structure_changed: false,
            downloaded_at: None,
            lichess_modified: None,
        }),
        ..study(id, name, NAJDORF, 5)
    }
}

/// The three studies most tests list: World edited last, then Club, then Najdorf.
fn three() -> Vec<Study> {
    vec![
        study("club", "Club games", CLUB, 2),
        study("world", "Game 6", WORLD, 3),
        study("najdorf", "Najdorf", NAJDORF, 1),
    ]
}

fn lichess_study(id: &str, name: &str) -> LichessStudy {
    LichessStudy {
        id: id.into(),
        name: name.into(),
        updated_at: 0,
    }
}

/// What the analysis board shows: study `study_id` (empty for none), as `pgn`.
fn showing(study_id: &str, pgn: &str) -> Option<Shown> {
    Some(Shown {
        study_id: study_id.into(),
        pgn: pgn.into(),
        event: String::new(),
    })
}

/// The core's side of the test: the studies it keeps, the commands sent to it, the accounts it
/// lists and whether a cloud copy kept offline is kept apart from offline edits.
#[derive(Clone, Default)]
struct Core {
    studies: Arc<Mutex<Vec<Study>>>,
    commands: Arc<Mutex<Vec<StudyCommand>>>,
    accounts: Arc<Mutex<Vec<String>>>,
    made: Arc<Mutex<u64>>,
    conflict: Arc<Mutex<bool>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("the core's state")
}

impl Core {
    /// A new study, edited after every other.
    fn make(&self, name: &str, chapters: Vec<ChapterInput>, cloud: Option<StudyCloud>) -> Study {
        let mut made = lock(&self.made);
        *made += 1;
        let id = format!("made-{made}");
        let chapters: Vec<StudyChapter> = chapters
            .into_iter()
            .enumerate()
            .map(|(index, chapter)| StudyChapter {
                id: format!("{id}-c{}", index + 1),
                name: chapter.name,
                pgn: chapter.pgn,
            })
            .collect();
        Study {
            id,
            name: name.into(),
            pgn: chapters
                .first()
                .map(|chapter| chapter.pgn.clone())
                .unwrap_or_default(),
            chapters,
            updated_at: (100 + *made).into(),
            cloud,
        }
    }

    /// What the library does with `command`: every study, as a whole answer.
    fn command(&self, command: StudyCommand) -> Result<StudyCommandResult, CoreError> {
        lock(&self.commands).push(command.clone());
        let mut result = StudyCommandResult::default();
        let mut studies = lock(&self.studies).clone();
        let at = |studies: &[Study], id: &str| {
            studies
                .iter()
                .position(|study| study.id == id)
                .ok_or_else(|| CoreError::new("No such study"))
        };
        match command {
            StudyCommand::Rename { id, name } => {
                let index = at(&studies, &id)?;
                studies[index].name = name;
                result.id = Some(id);
            }
            StudyCommand::Remove { id } => {
                let index = at(&studies, &id)?;
                result.removed = Some(studies.remove(index));
            }
            StudyCommand::Restore { study } => {
                result.id = Some(study.id.clone());
                studies.push(study);
            }
            StudyCommand::Duplicate { id } => {
                let original = studies[at(&studies, &id)?].clone();
                let chapters = original
                    .chapters
                    .iter()
                    .map(|chapter| ChapterInput {
                        name: chapter.name.clone(),
                        pgn: chapter.pgn.clone(),
                    })
                    .collect();
                let copy = self.make(&format!("{} (copy)", original.name), chapters, None);
                result.id = Some(copy.id.clone());
                studies.push(copy);
            }
            StudyCommand::SaveChapters {
                name,
                chapters,
                id: None,
            } => {
                let made = self.make(&name, chapters, None);
                result.id = Some(made.id.clone());
                studies.push(made);
            }
            StudyCommand::Offline {
                account,
                remote,
                chapters,
                modified,
            } => {
                let cloud = StudyCloud {
                    account: account.clone(),
                    id: remote.id.clone(),
                    downloaded_pgn: chapters
                        .iter()
                        .map(|chapter| chapter.pgn.as_str())
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                    structure_changed: false,
                    downloaded_at: None,
                    lichess_modified: modified,
                };
                let kept = studies.iter().position(|study| {
                    study
                        .cloud
                        .as_ref()
                        .is_some_and(|cloud| cloud.id == remote.id && cloud.account == account)
                });
                match kept {
                    Some(index) if !*lock(&self.conflict) => {
                        let made = self.make(&remote.name, chapters, Some(cloud));
                        result.id = Some(studies[index].id.clone());
                        studies[index] = Study {
                            id: studies[index].id.clone(),
                            ..made
                        };
                    }
                    Some(_) => {
                        let made = self.make(&remote.name, chapters, Some(cloud));
                        result.id = Some(made.id.clone());
                        result.conflict = Some(true);
                        studies.push(made);
                    }
                    None => {
                        let made = self.make(&remote.name, chapters, Some(cloud));
                        result.id = Some(made.id.clone());
                        studies.push(made);
                    }
                }
            }
            StudyCommand::MarkCloud {
                id,
                account,
                remote_id,
                baseline,
                ..
            } => {
                let index = at(&studies, &id)?;
                studies[index].cloud = Some(StudyCloud {
                    account,
                    id: remote_id,
                    downloaded_pgn: baseline,
                    structure_changed: false,
                    downloaded_at: None,
                    lichess_modified: None,
                });
                result.id = Some(id);
            }
            other => return Err(CoreError::new(format!("{} is not scripted", other.op()))),
        }
        result.studies = studies.clone();
        *lock(&self.studies) = studies;
        Ok(result)
    }

    fn app_data(&self) -> AppData {
        AppData {
            settings: kchess_contracts::defaults::default_settings()
                .expect("the default settings")
                .core,
            accounts: lock(&self.accounts)
                .iter()
                .map(|username| Account {
                    username: username.clone(),
                    connected: true,
                    last_synced_at: None,
                    synced_play_time: None,
                    game_alerts: true,
                })
                .collect(),
            game_count: 0,
        }
    }

    fn commands(&self) -> Vec<StudyCommand> {
        lock(&self.commands).clone()
    }

    fn study(&self, id: &str) -> Option<Study> {
        lock(&self.studies)
            .iter()
            .find(|study| study.id == id)
            .cloned()
    }
}

/// The page as its tests drive it (`PageWindow`), the analysis board it opens studies on, and
/// the core it reads.
struct Studies {
    driver: PageWindow<StudiesPage>,
    board: RecordingBoard,
    core: Core,
}

impl std::ops::Deref for Studies {
    type Target = PageWindow<StudiesPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Studies {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

/// The page shown over a scripted core keeping `studies`, with the Lichess `accounts` connected
/// (the first plays online).
fn open(cx: &mut gpui_kit::TestAppContext, studies: Vec<Study>, accounts: &[&str]) -> Studies {
    open_with(cx, studies, accounts, None)
}

/// `open`, with the studies unreadable for `error`.
fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    studies: Vec<Study>,
    accounts: &[&str],
    error: Option<&str>,
) -> Studies {
    let (mut app, script) = Started::scripted(cx);
    let core = Core::default();
    *lock(&core.studies) = studies.clone();
    *lock(&core.accounts) = accounts.iter().map(|name| name.to_string()).collect();
    let (commanded, read, listed) = (core.clone(), core.clone(), core.clone());
    script
        .on::<calls::StudyCommand>(move |call| commanded.command(call.command))
        .on::<calls::Studies>(move |_| Ok(lock(&read.studies).clone()))
        .on::<calls::LoadData>(move |_| Ok(listed.app_data()))
        .answer::<calls::SetViewPreference>(())
        .answer::<calls::LichessStudies>(Reply::Done(Vec::new()));
    let library = Library {
        studies,
        study_error: error.map(str::to_string),
        ..Default::default()
    };
    let board = app.with_window(|_, cx| {
        let board = RecordingBoard::install(cx);
        crate::studies::init(&library, cx);
        script.changed_elsewhere(cx, vec![ProfileArea::Accounts]);
        board
    });
    app.cx().run_until_parked();
    let driver = PageWindow::open(app, script, size(), StudiesPage::new);
    let mut page = Studies {
        driver,
        board,
        core,
    };
    page.show();
    page
}

impl Studies {
    /// The studies listed, by name, in the order shown.
    fn listed(&mut self) -> Vec<String> {
        self.drawn(|window, _| {
            use gpui_kit::test::TestQueryExt as _;
            window
                .elements()
                .iter()
                .filter_map(|element| element.label()?.strip_prefix("Actions for "))
                .map(str::to_string)
                .collect()
        })
    }

    fn dialog_open(&mut self) -> bool {
        self.in_window(|window, cx| window.has_active_dialog(cx))
    }

    fn notifications(&mut self) -> usize {
        self.in_window(|window, cx| window.notifications(cx).len())
    }

    /// Let a dialog's opening or closing animation end.
    fn after_animations(&mut self) {
        self.wait(Duration::from_secs(1));
    }

    /// Choose `item` from the menu of the study named `study`.
    fn choose_in_menu(&mut self, study: &str, item: &str) {
        self.click_label(&format!("Actions for {study}"));
        self.click_label(item);
    }

    /// Open the import dialog from the page and paste `pgn` into it, naming the study `name`
    /// when given.
    fn import(&mut self, pgn: &str, name: Option<&str>) {
        let from = if self.shows("empty-import") {
            "empty-import"
        } else {
            "import-pgn"
        };
        self.click(from);
        self.after_animations();
        if let Some(name) = name {
            self.click_label("Study name");
            self.type_text(name);
        }
        self.click_label("PGN");
        self.type_text(pgn);
    }

    /// What the Lichess tab says, read as a screen reader would.
    fn status(&mut self) -> Option<String> {
        self.label("lichess-studies-status")
    }

    /// Show the Lichess tab by its pill.
    fn show_lichess_tab(&mut self) {
        self.click(("studies-tabs", 1usize));
    }

    /// The scripted core, to hand to the window (`Script::changed_elsewhere`).
    fn script(&self) -> kchess_ui_app::scripted::Script {
        self.script.clone()
    }
}

/// The study the commands sent last made, as the core keeps it.
fn last_made(page: &Studies) -> Study {
    let made = *lock(&page.core.made);
    page.core
        .study(&format!("made-{made}"))
        .expect("the study made")
}

/* ── Listing, sorting and searching ──────────────────────────────────── */

/* ── Opening and starting ────────────────────────────────────────────── */

/* ── Renaming, duplicating, deleting ─────────────────────────────────── */

/* ── Copying and saving PGN ──────────────────────────────────────────── */

/// Save PGN… asks where, then writes the whole study there; cancelled, it writes nothing.
#[gpui_kit::test]
fn save_pgn_writes_the_study_where_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    let folder = tempfile::tempdir().expect("a folder");
    let chosen = folder.path().join("world.pgn");
    let path = chosen.clone();
    page.choose_in_menu("Game 6", "Save PGN…");
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(path));
    page.settle();
    let written = std::fs::read_to_string(&chosen).expect("the file written");
    assert_eq!(written, crate::studies::document_pgn(&three()[1]));
    let saved = page.notifications();
    assert!(saved > 0);

    page.choose_in_menu("Najdorf", "Save PGN…");
    page.app.cx().simulate_new_path_selection(|_| None);
    page.settle();
    assert_eq!(page.notifications(), saved, "nothing said when cancelled");
    assert_eq!(
        std::fs::read_dir(folder.path())
            .expect("the folder")
            .count(),
        1
    );

    // A place that cannot be written says so.
    let nowhere = folder.path().join("missing").join("najdorf.pgn");
    page.choose_in_menu("Najdorf", "Save PGN…");
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(nowhere));
    page.settle();
    assert_eq!(page.notifications(), saved + 1, "why it was not saved");
    assert!(!folder.path().join("missing").exists());
}

/* ── Importing ───────────────────────────────────────────────────────── */

/// Import makes a study of the PGN pasted, a chapter for each game, named by its players when
/// left unnamed; Open on the notification opens it.
#[gpui_kit::test]
fn a_pasted_pgn_becomes_a_study_named_by_its_players(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[]);
    page.click("empty-import");
    page.after_animations();
    assert_eq!(page.disabled("import-run"), Some(true), "nothing to import");
    page.click_label("PGN");
    page.type_text(&format!("{WORLD}\n\n{CLUB}"));
    assert!(page.enabled("import-run"));
    page.click("import-run");
    page.after_animations();
    assert!(!page.dialog_open(), "the dialog closed");
    let Some(StudyCommand::SaveChapters { name, chapters, id }) = page.core.commands().pop() else {
        panic!("a study saved");
    };
    assert_eq!(name, "Carlsen – Nepomniachtchi");
    assert_eq!(id, None);
    let names: Vec<&str> = chapters
        .iter()
        .map(|chapter| chapter.name.as_str())
        .collect();
    assert_eq!(names, ["Chapter 1", "Chapter 2"]);
    assert!(chapters[1].pgn.contains("Smith"));
    assert_eq!(page.listed(), ["Carlsen – Nepomniachtchi"]);
    page.click("open-imported");
    assert_eq!(*page.board.opened(), [Opened::Study(last_made(&page).id)]);
}

/// Import clicked again while the study is being saved saves it once: twice made two studies of
/// the same PGN.
#[gpui_kit::test]
fn an_import_clicked_twice_is_saved_once(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[]);
    page.import(NAJDORF, Some("Najdorf"));
    let held = page.script.hold::<calls::StudyCommand>();
    page.click("import-run");
    assert_eq!(page.disabled("import-run"), Some(true), "saving");
    page.click("import-run");
    held.release();
    page.after_animations();
    let saves = page
        .core
        .commands()
        .into_iter()
        .filter(|command| matches!(command, StudyCommand::SaveChapters { .. }))
        .count();
    assert_eq!(saves, 1);
    assert_eq!(page.listed(), ["Najdorf"]);
    assert!(!page.dialog_open());
}

/* ── Uploading to Lichess ────────────────────────────────────────────── */

/// The account the uploads in a test went to, the study, its name and its PGN.
type Sent = Arc<Mutex<Vec<(String, String, String, String)>>>;

/// Lichess takes each new study as `remote`, and holds its chapters as sent.
fn lichess_takes_uploads(page: &Studies, remote: &str) -> Sent {
    let sent = Sent::default();
    let exported = sent.clone();
    let remote = remote.to_string();
    page.script
        .on::<calls::ExportToLichessStudy>(move |call| {
            lock(&exported).push((call.account.0, call.study_id.0, call.name.0, call.pgn.0));
            Ok(Reply::Done(StudyExport { id: remote.clone() }))
        })
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![ChapterInput {
                name: "Najdorf".into(),
                pgn: NAJDORF.into(),
            }],
            modified: None,
        }));
    sent
}

/// A study made here goes up as a new Lichess study, which it is then linked to.
#[gpui_kit::test]
fn a_study_is_uploaded_as_a_new_lichess_study(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[ALICE]);
    let sent = lichess_takes_uploads(&page, "newid123");
    page.board.save_with(Some(Ok(())));
    let before = page.notifications();
    page.click("upload-najdorf");
    assert_eq!(page.board.saves(), 1, "the board's edits saved first");
    let sent = lock(&sent).clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, ALICE);
    assert_eq!(sent[0].1, "", "a new study");
    assert_eq!(sent[0].2, "Najdorf");
    assert!(sent[0].3.contains("Nxd4"));
    let cloud = page
        .core
        .study("najdorf")
        .and_then(|study| study.cloud)
        .expect("linked to the study uploaded");
    assert_eq!(
        (cloud.account.as_str(), cloud.id.as_str()),
        (ALICE, "newid123")
    );
    assert_eq!(page.notifications(), before + 1, "Study uploaded");
    assert!(page.read(|page| page.uploading.is_none()));
    assert_eq!(
        page.label("upload-najdorf").as_deref(),
        Some("Upload changes")
    );
}

/* ── The Lichess tab ─────────────────────────────────────────────────── */

/// Download latest asks Lichess when the study last changed: unchanged since the copy, nothing
/// is downloaded; changed, the copy is replaced and the board shows it again; with offline edits,
/// the cloud version is kept apart.
#[gpui_kit::test]
fn download_latest_downloads_only_a_changed_study(cx: &mut gpui_kit::TestAppContext) {
    let mut copy = cloud_copy("copy", "Endgames", ALICE, "l1");
    if let Some(cloud) = copy.cloud.as_mut() {
        cloud.lichess_modified = Some(500.);
    }
    let mut page = open(cx, vec![copy], &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("l1", "Endgames")]))
        .answer::<calls::LichessStudyModified>(Reply::Done(Some(400.)))
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![ChapterInput {
                name: "Endgames".into(),
                pgn: CLUB.into(),
            }],
            modified: Some(900.),
        }));
    page.show_lichess_tab();
    assert_eq!(page.label("keep-l1").as_deref(), Some("Download latest"));
    page.click("keep-l1");
    assert_eq!(page.status().as_deref(), Some("Already up to date"));
    assert_eq!(page.script.count::<calls::LichessStudyChapters>(), 0);

    page.script
        .answer::<calls::LichessStudyModified>(Reply::Done(Some(900.)));
    page.board.save_with(Some(Ok(())));
    page.click("keep-l1");
    assert_eq!(page.board.saves(), 1, "the board's edits saved first");
    assert_eq!(page.status().as_deref(), Some("Study available offline"));
    assert_eq!(*page.board.opened(), [Opened::StudyChanged("copy".into())]);
    let kept = page.core.study("copy").expect("the copy");
    assert_eq!(kept.pgn, CLUB);

    *lock(&page.core.conflict) = true;
    page.script
        .answer::<calls::LichessStudyModified>(Reply::Done(None));
    page.click("keep-l1");
    let status = page.status().expect("what happened");
    assert!(
        status.starts_with("Your offline edits were kept"),
        "{status}"
    );
    assert_eq!(lock(&page.core.studies).len(), 2);
}

/* ── The rules the page reads ────────────────────────────────────────── */

mod rules {
    use super::super::{
        Study, StudySummary, found_in, import_chapters, import_name, natural_cmp, on_lichess_tab,
        remove_label, resolved_heights, rows_in_view, search_text, sort_studies,
        uploadable_as_copy, view_span,
    };
    use kchess_contracts::types::StudyCloud;

    fn study(name: &str, updated_at: u64) -> Study {
        Study {
            id: name.into(),
            name: name.into(),
            pgn: String::new(),
            chapters: Vec::new(),
            updated_at: updated_at.into(),
            cloud: None,
        }
    }

    #[test]
    fn an_imported_study_is_named_by_its_players_else_its_event() {
        let named = |headers: &str| import_name(&format!("{headers}\n\n1. e4 *"));
        assert_eq!(
            named("[Event \"Club\"]\n[White \"?\"]\n[Black \"B\"]").as_deref(),
            Some("Club")
        );
        assert_eq!(
            named("[White \"A\"]\n[Black \"B\"]").as_deref(),
            Some("A – B")
        );
        assert_eq!(named("[Event \"?\"]"), None);
        assert_eq!(import_name("not a game"), None);
    }

    use gpui_kit::{Bounds, point, px, size};
    use std::cmp::Ordering;

    /// Only the rows reaching into view are made; the spaces left above and below keep the grid
    /// as tall as it is, row gaps included, so scrolling lands where it did.
    #[test]
    fn only_the_rows_in_view_are_made() {
        let heights = [px(100.); 10];
        let gap = px(10.);
        // Rows start at 0, 110, 220, … and end 100 later; the grid is 1090 tall.
        let (rows, above, below) = rows_in_view(&heights, gap, px(0.), px(250.));
        assert_eq!((rows, above, below), (0..3, px(0.), px(770.)));
        // A row starting where the view ends is in it.
        assert_eq!(rows_in_view(&heights, gap, px(0.), px(330.)).0, 0..4);
        let (rows, above, below) = rows_in_view(&heights, gap, px(300.), px(500.));
        assert_eq!((rows, above, below), (2..5, px(210.), px(550.)));
        // Above + made rows (with their gaps) + below is the whole grid.
        let made = px(100.) * 3. + gap * 3.;
        assert_eq!(above + made + below, px(1090.));
        // A row ending where the view starts is still in it.
        let (rows, above, below) = rows_in_view(&heights, gap, px(980.), px(2000.));
        assert_eq!((rows, above, below), (8..10, px(870.), px(0.)));
        // Scrolled past the grid, and an empty grid.
        let (rows, above, _) = rows_in_view(&heights, gap, px(5000.), px(6000.));
        assert_eq!((rows, above), (0..0, px(1090.)));
        assert_eq!(rows_in_view(&[], gap, px(0.), px(100.)).0, 0..0);
        // A row taller than the others counts as tall as it is.
        let mixed = [px(100.), px(300.), px(100.)];
        assert_eq!(
            rows_in_view(&mixed, gap, px(450.), px(600.)),
            (2..3, px(410.), px(0.))
        );
    }

    #[test]
    fn an_import_names_its_chapters() {
        let text = "[Event \"Club\"]\n[White \"A\"]\n[Black \"B\"]\n[ChapterName \"Main\"]\n\n1. e4 e5 *\n\n[Event \"Club\"]\n\n1. d4 *";
        let chapters = import_chapters(text).unwrap();
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].0, "Main");
        assert_eq!(chapters[1].0, "Chapter 2");
        assert_eq!(import_name(&chapters[0].1).as_deref(), Some("A – B"));
        assert!(import_chapters("").is_err());
        // A study holds at most 64 chapters.
        assert!(import_chapters(&"[Event \"?\"]\n\n1. e4 *\n\n".repeat(65)).is_err());
        // An Atomic chapter is kept in Atomic; a variant KChess does not play is refused.
        assert!(import_chapters("[Variant \"Atomic\"]\n\n1. e4 d5 2. exd5 *").is_ok());
        assert_eq!(
            import_chapters("[Variant \"Bughouse\"]\n\n1. e4 d5 2. exd5 *"),
            Err(super::super::VARIANT_IMPORT)
        );
        assert!(import_chapters("[Variant \"Chess960\"]\n[FEN \"bbqnnrkr/pppppppp/8/8/8/8/PPPPPPPP/BBQNNRKR w HFhf - 0 1\"]\n\n1. e4 *").is_ok());
    }
}
