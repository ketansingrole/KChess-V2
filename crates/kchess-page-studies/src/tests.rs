//! The Studies page over a scripted core, in a shell holding only it: the studies on this
//! computer listed, sorted and searched; one made, imported, opened, renamed, duplicated, deleted
//! and brought back, copied, saved and uploaded to Lichess; and the Lichess tab, whose studies are
//! listed, kept offline, downloaded again and sent the analysis board. The app's end-to-end tests
//! (`apps/gpui/src/e2e/studies.rs`) drive the same over a real core. The rules the page reads
//! (sorting, finding, the grid's rows, an import's chapters) are tested on their own at the end.

use std::cell::RefCell;
use std::rc::Rc;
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
use kchess_ui_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};
use kchess_ui_board::testing::{PageWindow, Started};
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

/// What the analysis board was asked to open, and what it shows to send on.
#[derive(Clone, Default)]
struct Board {
    opened: Rc<RefCell<Vec<String>>>,
    /// The study it shows (empty for none), and its PGN.
    shown: Rc<RefCell<Option<(String, String)>>>,
    /// Whether it has been made, so has edits to save first; and how often it saved them.
    made: Rc<std::cell::Cell<bool>>,
    saved: Rc<std::cell::Cell<usize>>,
}

impl AnalysisBoard for Board {
    fn open(&self, open: Open, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        let opened = match open {
            Open::Study(id) => format!("study {id}"),
            Open::NewStudy(name) => format!("new {name}"),
            Open::StudyChanged(id) => format!("changed {id}"),
            _ => "something else".to_string(),
        };
        self.opened.borrow_mut().push(opened);
    }

    fn shown(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Shown> {
        self.shown.borrow().clone().map(|(study_id, pgn)| Shown {
            study_id,
            pgn,
            event: String::new(),
        })
    }

    fn save_study(&self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<Saving> {
        if !self.made.get() {
            return None;
        }
        let saved = self.saved.clone();
        Some(Box::pin(async move {
            saved.set(saved.get() + 1);
            Ok(())
        }))
    }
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
    board: Board,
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
    let board = Board::default();
    let analysis = board.clone();
    let library = Library {
        studies,
        study_error: error.map(str::to_string),
        ..Default::default()
    };
    app.with_window(|_, cx| {
        cx.set_global(Analysis(Rc::new(analysis)));
        crate::studies::init(&library, cx);
        script.changed_elsewhere(cx, vec![ProfileArea::Accounts]);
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

    fn opened_on_board(&self) -> Vec<String> {
        self.board.opened.borrow().clone()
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

/// With no study, the page offers to make one or import a PGN, and nothing else: no search,
/// no tabs with no account connected. New study opens an empty board kept as a study.
#[gpui_kit::test]
fn with_no_study_the_page_offers_to_make_or_import_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[]);
    assert!(page.shows("empty-new-study"));
    assert!(page.shows("empty-import"));
    assert!(
        !page.shows("import-pgn"),
        "the header's actions wait for a study"
    );
    assert!(!page.shows_label("Search studies"));
    assert!(!page.shows(("studies-tabs", 1usize)), "no account, no tabs");
    page.click("empty-new-study");
    assert_eq!(page.opened_on_board(), ["new Untitled study"]);
    page.click("empty-import");
    assert!(page.dialog_open());
}

/// Studies that cannot be read say why, in place of the offer to make one.
#[gpui_kit::test]
fn studies_that_cannot_be_read_say_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, Vec::new(), &[], Some("The studies file is damaged"));
    assert_eq!(
        page.label("studies-error").as_deref(),
        Some("The studies file is damaged")
    );
    assert!(!page.shows("empty-new-study"));
}

/// The studies are listed the last edited first, with how many of the fifty are kept; Name
/// sorts them by name, numbers read as numbers, and is kept for next time.
#[gpui_kit::test]
fn studies_are_listed_newest_first_or_by_name(cx: &mut gpui_kit::TestAppContext) {
    let mut studies = three();
    studies.push(study("ten", "Study 10", NAJDORF, 0));
    studies.push(study("two", "Study 2", NAJDORF, 0));
    let mut page = open(cx, studies, &[]);
    assert_eq!(
        page.listed(),
        ["Game 6", "Club games", "Najdorf", "Study 10", "Study 2"]
    );
    assert!(page.shows("import-pgn"));
    assert!(page.shows("new-study"));

    page.click_label("Sort studies");
    page.press("down");
    page.press("enter");
    assert_eq!(
        page.listed(),
        ["Club games", "Game 6", "Najdorf", "Study 2", "Study 10"]
    );
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).studies_sort.clone());
    assert_eq!(kept.as_deref(), Some("name"));

    // Opened again, the page sorts by name at once.
    page.reopen(Some(size()), StudiesPage::new);
    assert_eq!(page.listed()[0], "Club games");
}

/// A search finds studies by their name, players or event, every word in any case; one that
/// finds none says so, and clearing it lists them all again. Each study is summarized once,
/// however often the page is drawn or searched.
#[gpui_kit::test]
fn a_search_finds_studies_by_name_players_or_event(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    assert_eq!(page.listed().len(), 3);
    let made = page.read(StudiesPage::summaries_made);
    assert_eq!(made, 3);

    page.click_label("Search studies");
    page.type_text("carlsen WORLD");
    assert_eq!(page.listed(), ["Game 6"]);
    page.press("secondary-a");
    page.type_text("club");
    assert_eq!(page.listed(), ["Club games"]);
    page.press("secondary-a");
    page.type_text("najd");
    assert_eq!(page.listed(), ["Najdorf"]);
    assert_eq!(
        page.read(StudiesPage::summaries_made),
        made,
        "searching reads the kept summaries"
    );

    page.press("secondary-a");
    page.type_text("caruana");
    assert!(page.listed().is_empty());
    assert!(page.shows_label("Search studies"), "the search stays");
    page.press("secondary-a");
    page.press("backspace");
    assert_eq!(page.listed().len(), 3);
    assert_eq!(page.read(StudiesPage::summaries_made), made);
}

/// A study changed elsewhere is summarized again, and one gone lets its summary go.
#[gpui_kit::test]
fn a_study_changed_elsewhere_is_listed_anew(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    assert_eq!(page.listed().len(), 3);
    {
        let mut studies = lock(&page.core.studies);
        studies.retain(|study| study.id != "najdorf");
        studies[0].pgn = "[Event \"Rapid\"]\n\n1. c4 *".into();
    }
    let script = page.script();
    page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Studies]));
    assert_eq!(page.listed(), ["Game 6", "Club games"]);
    let kept = page.read(StudiesPage::kept_summaries);
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert!(kept.iter().any(|pgn| pgn.contains("1. c4")));
    page.click_label("Search studies");
    page.type_text("rapid");
    assert_eq!(page.listed(), ["Club games"]);
}

/// Only the rows of cards in view are made: of fifty studies, the first rows; the grid is as
/// tall as every row all the same.
#[gpui_kit::test]
fn only_the_rows_in_view_are_made(cx: &mut gpui_kit::TestAppContext) {
    let studies = (0..50)
        .map(|n| {
            study(
                &format!("s{n:02}"),
                &format!("Study {n:02}"),
                NAJDORF,
                100 - n,
            )
        })
        .collect();
    let mut page = open(cx, studies, &[]);
    let listed = page.listed();
    assert!(!listed.is_empty() && listed.len() < 50, "{}", listed.len());
    assert_eq!(listed[0], "Study 00");
    let (heights, grid) = page.read(StudiesPage::grid_layout);
    assert!(heights.len() >= 50 / 6, "{heights:?}");
    let measured = heights.iter().find(|height| **height > Pixels::ZERO);
    let row = *measured.expect("a row measured");
    assert!(
        grid >= row * heights.len() as f32,
        "the grid holds every row: {grid:?}"
    );
    page.read(StudiesPage::scroll_to_top);
}

/* ── Opening and starting ────────────────────────────────────────────── */

/// A study's name, its picture and its menu's Open each open it on the analysis board; Drill as
/// repertoire opens Practice on it.
#[gpui_kit::test]
fn a_study_opens_on_the_board_or_in_practice(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.click("card-name-world");
    page.click("card-picture-club");
    page.choose_in_menu("Najdorf", "Open");
    assert_eq!(
        page.opened_on_board(),
        ["study world", "study club", "study najdorf"]
    );
    page.choose_in_menu("Game 6", "Drill as repertoire");
    assert_eq!(page.opened(), [r#"Practice:TrainStudy("world")"#]);
}

/// The page's actions are New study and Import PGN: New names the study as none is yet named.
#[gpui_kit::test]
fn the_page_s_actions_start_or_import_a_study(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![study("u", "Untitled study", NAJDORF, 1)], &[]);
    let actions = page.read_with(|page, cx| page.actions(cx));
    assert_eq!(actions, [Action::New, Action::Import]);
    use kchess_ui_nav::page::PageAction as _;
    assert_eq!(Action::New.info().id, "studies:new");
    assert_eq!(Action::Import.info().id, "studies:import");
    assert_eq!(page.read(|page| page.search_fields().len()), 1);

    let entity = page.page.clone();
    page.in_window(move |window, cx| StudiesPage::act(&entity, Action::New, window, cx));
    assert_eq!(page.opened_on_board(), ["new Untitled study 2"]);
    page.click("new-study");
    assert_eq!(page.opened_on_board().len(), 2);
    let entity = page.page.clone();
    page.in_window(move |window, cx| StudiesPage::act(&entity, Action::Import, window, cx));
    assert!(page.dialog_open());
}

/* ── Renaming, duplicating, deleting ─────────────────────────────────── */

/// Rename asks for the new name; a name the core refuses keeps the dialog open with why, and one
/// it takes closes it and lists the study under its new name.
#[gpui_kit::test]
fn a_study_is_renamed_unless_the_name_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.script
        .fail::<calls::StudyCommand>("Another study is named Sicilian.");
    page.choose_in_menu("Najdorf", "Rename…");
    page.press("secondary-a");
    page.type_text("Sicilian");
    page.click("name-confirm");
    assert_eq!(
        page.label("name-error").as_deref(),
        Some("Another study is named Sicilian.")
    );
    assert!(page.shows("name-confirm"), "the dialog stays");

    let core = page.core.clone();
    page.script
        .on::<calls::StudyCommand>(move |call| core.command(call.command));
    page.click("name-confirm");
    page.after_animations();
    assert!(!page.shows("name-confirm"), "the dialog closed");
    assert_eq!(
        page.core.commands(),
        [StudyCommand::Rename {
            id: "najdorf".into(),
            name: "Sicilian".into()
        }]
    );
    assert_eq!(page.listed(), ["Game 6", "Club games", "Sicilian"]);
}

/// Duplicate lists a copy; Delete takes a study away at once and Undo brings it back.
#[gpui_kit::test]
fn a_study_is_duplicated_deleted_and_brought_back(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.choose_in_menu("Najdorf", "Duplicate");
    assert_eq!(page.listed()[0], "Najdorf (copy)");

    page.choose_in_menu("Club games", "Delete");
    assert!(!page.listed().contains(&"Club games".to_string()));
    assert!(page.notifications() > 0);
    page.after_animations();
    page.click("undo-delete");
    assert!(page.listed().contains(&"Club games".to_string()));
    let restored = page.core.commands().pop();
    assert!(
        matches!(restored, Some(StudyCommand::Restore { study }) if study.id == "club"),
        "Undo restores the study removed"
    );
}

/// A command the core refuses is shown as an error, and the studies are read again.
#[gpui_kit::test]
fn a_refused_command_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.script.fail::<calls::StudyCommand>("The disk is full");
    let before = page.notifications();
    let reads = page.script.count::<calls::Studies>();
    page.choose_in_menu("Najdorf", "Duplicate");
    assert_eq!(page.notifications(), before + 1, "a notification says why");
    assert_eq!(
        page.label("studies-error").as_deref(),
        Some("The disk is full")
    );
    assert!(page.script.count::<calls::Studies>() > reads, "read again");
    assert_eq!(page.listed().len(), 3);
}

/// A Lichess study's offline copy is removed rather than deleted, and can go up as a new cloud
/// copy; a study made here offers neither.
#[gpui_kit::test]
fn a_lichess_copy_is_removed_and_uploaded_anew_from_its_menu(cx: &mut gpui_kit::TestAppContext) {
    let mut studies = three();
    studies.push(cloud_copy("copy", "Cloud lines", ALICE, "abcd1234"));
    let mut page = open(cx, studies, &[ALICE]);
    page.click_label("Actions for Najdorf");
    assert!(page.shows_label("Delete"));
    assert!(!page.shows_label("Upload a new cloud copy"));
    page.press("escape");
    page.click_label("Actions for Cloud lines");
    assert!(page.shows_label("Remove offline copy"));
    assert!(page.shows_label("Upload a new cloud copy"));
    page.press("escape");
    assert_eq!(page.label("upload-copy").as_deref(), Some("Upload changes"));
    assert_eq!(
        page.label("upload-najdorf").as_deref(),
        Some("Upload to Lichess")
    );
}

/* ── Copying and saving PGN ──────────────────────────────────────────── */

/// Copy PGN puts the whole study on the clipboard.
#[gpui_kit::test]
fn copy_pgn_puts_the_study_on_the_clipboard(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.choose_in_menu("Game 6", "Copy PGN");
    let copied = page
        .app
        .cx()
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("the PGN copied");
    let expected = crate::studies::document_pgn(&three()[1]);
    assert_eq!(copied, expected);
    assert!(copied.contains("Carlsen"));
    assert!(page.notifications() > 0);
}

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
    assert_eq!(
        page.opened_on_board(),
        [format!("study {}", last_made(&page).id)]
    );
}

/// A name typed is the study's; with neither one typed nor players nor event, the study takes a
/// name no other has.
#[gpui_kit::test]
fn an_imported_study_takes_the_name_typed_or_a_fresh_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, vec![study("i", "Imported study", NAJDORF, 1)], &[]);
    page.import(NAJDORF, Some("Sicilian"));
    page.click("import-run");
    page.after_animations();
    assert_eq!(last_made(&page).name, "Sicilian");
    page.import(NAJDORF, None);
    page.click("import-run");
    page.after_animations();
    assert_eq!(last_made(&page).name, "Imported study 2");
}

/// PGN that cannot be read, or a chapter in a variant KChess does not play, is refused in the
/// dialog with why, and nothing is saved; a save the core refuses says why too.
#[gpui_kit::test]
fn an_import_that_cannot_be_made_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.import("1. e4 e5 2. Ke5 *", None);
    page.click("import-run");
    assert_eq!(
        page.label("import-study-error").as_deref(),
        Some(super::INVALID_IMPORT)
    );
    page.press("secondary-a");
    page.type_text("[Variant \"Bughouse\"]\n\n1. e4 d5 2. exd5 *");
    page.click("import-run");
    assert_eq!(
        page.label("import-study-error").as_deref(),
        Some(super::VARIANT_IMPORT)
    );
    assert!(page.core.commands().is_empty(), "nothing saved");

    page.script
        .fail::<calls::StudyCommand>("The library is full");
    page.press("secondary-a");
    page.type_text(NAJDORF);
    page.click("import-run");
    assert_eq!(
        page.label("import-study-error").as_deref(),
        Some("The library is full")
    );
    assert!(page.dialog_open(), "the dialog stays for another try");
    page.click("import-cancel");
    page.after_animations();
    assert!(!page.dialog_open());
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

/// A file of several games dropped on the window opens the import holding it.
#[gpui_kit::test]
fn a_dropped_file_opens_the_import_holding_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[]);
    let pgn = format!("{WORLD}\n\n{CLUB}");
    let dropped = pgn.clone();
    page.in_window(move |window, cx| StudiesPage::open_import_with(Some(dropped), window, cx));
    page.after_animations();
    assert!(page.enabled("import-run"));
    page.click("import-run");
    page.after_animations();
    assert_eq!(last_made(&page).chapters.len(), 2);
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
    page.board.made.set(true);
    let before = page.notifications();
    page.click("upload-najdorf");
    assert_eq!(page.board.saved.get(), 1, "the board's edits saved first");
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

/// A linked study's edits go up to the study it came from; its menu's Upload a new cloud copy
/// makes another.
#[gpui_kit::test]
fn a_linked_study_uploads_its_changes_or_a_new_copy(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(
        cx,
        vec![cloud_copy("copy", "Cloud lines", ALICE, "abcd1234")],
        &[ALICE],
    );
    let synced = Arc::new(Mutex::new(Vec::new()));
    let requests = synced.clone();
    page.script.on::<calls::SyncLichessStudy>(move |call| {
        lock(&requests).push(call.request);
        Ok(Reply::Done(vec![ChapterInput {
            name: "Cloud lines".into(),
            pgn: NAJDORF.into(),
        }]))
    });
    let sent = lichess_takes_uploads(&page, "other999");
    page.click("upload-copy");
    let synced = lock(&synced).clone();
    assert_eq!(synced.len(), 1);
    assert_eq!(synced[0].study_id, "abcd1234");
    assert_eq!(synced[0].baseline, NAJDORF);
    assert!(lock(&sent).is_empty(), "not a new study");
    assert_eq!(page.script.count::<calls::LichessStudyChapters>(), 0);

    page.choose_in_menu("Cloud lines", "Upload a new cloud copy");
    assert_eq!(lock(&sent).len(), 1);
    let cloud = page.core.study("copy").and_then(|study| study.cloud);
    assert_eq!(cloud.map(|cloud| cloud.id).as_deref(), Some("other999"));

    // Edits Lichess will not take, or an account that must connect again, say why.
    let before = page.notifications();
    page.script
        .fail::<calls::SyncLichessStudy>("A chapter was deleted on Lichess");
    page.click("upload-copy");
    page.script
        .answer::<calls::SyncLichessStudy>(Reply::NeedsReconnect);
    page.click("upload-copy");
    assert_eq!(page.notifications(), before + 2);
    assert!(page.read(|page| page.uploading.is_none()));
}

/// Uploading needs an account connected, and the one a linked study came from; an account
/// that must connect again is told so; a study whose upload went but could not be read back
/// says so.
#[gpui_kit::test]
fn an_upload_says_why_it_cannot_go(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(
        cx,
        vec![
            cloud_copy("copy", "Cloud lines", "bob", "abcd1234"),
            study("najdorf", "Najdorf", NAJDORF, 1),
        ],
        &[ALICE],
    );
    let before = page.notifications();
    page.click("upload-copy");
    assert_eq!(page.notifications(), before + 1, "switch to @bob");
    assert_eq!(page.script.count::<calls::SyncLichessStudy>(), 0);

    page.script
        .answer::<calls::ExportToLichessStudy>(Reply::NeedsReconnect);
    page.click("upload-najdorf");
    assert_eq!(page.notifications(), before + 2, "connect again");
    assert!(page.read(|page| page.uploading.is_none()));
    assert_eq!(
        page.core.study("najdorf").and_then(|study| study.cloud),
        None
    );

    page.script
        .answer::<calls::ExportToLichessStudy>(Reply::Done(StudyExport {
            id: "newid123".into(),
        }))
        .answer::<calls::LichessStudyChapters>(Reply::NeedsReconnect);
    page.click("upload-najdorf");
    assert_eq!(page.notifications(), before + 3);
    assert_eq!(
        page.core.study("najdorf").and_then(|study| study.cloud),
        None
    );
}

/// With no account connected, Upload asks for one and sends nothing.
#[gpui_kit::test]
fn an_upload_with_no_account_asks_for_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[]);
    page.click("upload-najdorf");
    assert_eq!(page.notifications(), 1);
    assert_eq!(page.script.count::<calls::ExportToLichessStudy>(), 0);
}

/// While one study uploads, no other upload starts.
#[gpui_kit::test]
fn one_upload_at_a_time(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[ALICE]);
    let sent = lichess_takes_uploads(&page, "newid123");
    let held = page.script.hold::<calls::ExportToLichessStudy>();
    page.click("upload-najdorf");
    assert_eq!(
        page.read(|page| page.uploading.clone()).as_deref(),
        Some("najdorf")
    );
    assert_eq!(page.disabled("upload-club"), Some(true));
    page.update(|page, window, cx| page.upload("club".into(), false, window, cx));
    held.release();
    page.settle();
    assert_eq!(lock(&sent).len(), 1);
    assert!(page.read(|page| page.uploading.is_none()));
}

/* ── The Lichess tab ─────────────────────────────────────────────────── */

/// With an account connected, the Lichess tab lists its studies, and is kept for next time;
/// it is not asked again for a while unless refreshed.
#[gpui_kit::test]
fn the_lichess_tab_lists_the_account_s_studies(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![
            lichess_study("l1", "Endgames"),
            lichess_study("l2", "Openings"),
        ]));
    assert_eq!(
        page.label(("studies-tabs", 0usize)).as_deref(),
        Some("On this device · 3")
    );
    assert_eq!(page.script.count::<calls::LichessStudies>(), 0);
    page.show_lichess_tab();
    let asked = page.script.calls::<calls::LichessStudies>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0].as_str(), Some(ALICE));
    assert!(page.shows("card-name-lichess-l1"));
    assert!(page.shows("card-name-lichess-l2"));
    assert!(
        page.listed().is_empty(),
        "this device's studies are on their tab"
    );
    assert_eq!(
        page.label("keep-l1").as_deref(),
        Some("Make available offline")
    );
    assert!(page.enabled("lichess-studies-download-all"));
    let kept = page.read_with(|_, cx| crate::prefs::get(cx).studies_tab.clone());
    assert_eq!(kept.as_deref(), Some("lichess"));

    // Shown again, the list is fresh; Refresh asks again.
    page.show();
    assert_eq!(page.script.count::<calls::LichessStudies>(), 1);
    page.click("lichess-studies-refresh");
    assert_eq!(page.script.count::<calls::LichessStudies>(), 2);

    page.click(("studies-tabs", 0usize));
    assert_eq!(page.listed().len(), 3);
}

/// An account with no studies says so, with nothing to keep offline; one that must connect
/// again, or a list that failed, says why.
#[gpui_kit::test]
fn the_lichess_tab_says_when_there_is_nothing_or_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    page.show_lichess_tab();
    assert_eq!(
        page.status().as_deref(),
        Some("No studies on this account yet")
    );
    assert_eq!(page.disabled("lichess-studies-download-all"), Some(true));
    assert!(
        page.shows("import-pgn"),
        "the header's actions show on this tab"
    );

    page.script
        .answer::<calls::LichessStudies>(Reply::NeedsReconnect);
    page.click("lichess-studies-refresh");
    assert_eq!(
        page.status().as_deref(),
        Some("Connect @alice again in Settings → My accounts to allow study access")
    );

    page.script
        .fail::<calls::LichessStudies>("Lichess is down for maintenance");
    page.click("lichess-studies-refresh");
    let status = page.status().expect("why");
    assert!(status.contains("Lichess is down"), "{status}");
}

/// Other pages open Studies at its Lichess tab, which loads at once.
#[gpui_kit::test]
fn studies_open_at_the_lichess_tab(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    page.in_window(super::open_lichess);
    assert_eq!(page.opened(), ["Studies"]);
    assert_eq!(page.script.count::<calls::LichessStudies>(), 1);
    assert!(page.shows("lichess-studies-refresh"));

    // Opened again with the Lichess tab kept, the page shows it and loads it.
    page.reopen(Some(size()), StudiesPage::new);
    page.show();
    assert!(page.shows("lichess-studies-refresh"));
}

/// A Lichess study opened is kept offline first, then opened on the board; opened again, its
/// copy opens at once.
#[gpui_kit::test]
fn a_lichess_study_opens_kept_offline_first(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("l1", "Endgames")]))
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![
                ChapterInput {
                    name: "Lucena".into(),
                    pgn: "[FEN \"1K1k4/1P6/8/8/8/8/r7/2R5 w - - 0 1\"]\n\n1. Rd1+ *".into(),
                },
                ChapterInput {
                    name: "Philidor".into(),
                    pgn: NAJDORF.into(),
                },
            ],
            modified: Some(1000.),
        }));
    page.show_lichess_tab();
    page.click("card-name-lichess-l1");
    let copy = last_made(&page);
    assert_eq!(copy.name, "Endgames");
    assert_eq!(copy.chapters.len(), 2);
    let cloud = copy.cloud.clone().expect("a Lichess copy");
    assert_eq!(cloud.lichess_modified, Some(1000.));
    assert_eq!(page.opened_on_board(), [format!("study {}", copy.id)]);
    assert!(!page.read(|page| page.lichess.busy));
    assert_eq!(page.label("keep-l1").as_deref(), Some("Download latest"));

    page.click("card-picture-lichess-l1");
    assert_eq!(page.script.count::<calls::LichessStudyChapters>(), 1);
    assert_eq!(page.opened_on_board().len(), 2);
}

/// A Lichess study that cannot be kept offline says why, and nothing opens: one in a variant
/// KChess does not play, or one the account must connect again for.
#[gpui_kit::test]
fn a_lichess_study_that_cannot_be_kept_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("l1", "Bughouse")]))
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![ChapterInput {
                name: "Bughouse".into(),
                pgn: "[Variant \"Bughouse\"]\n\n1. e4 d5 *".into(),
            }],
            modified: None,
        }));
    page.show_lichess_tab();
    page.click("card-name-lichess-l1");
    assert_eq!(page.status().as_deref(), Some(super::VARIANT_IMPORT));
    assert!(page.opened_on_board().is_empty());
    assert!(page.core.commands().is_empty());

    page.script
        .answer::<calls::LichessStudyChapters>(Reply::NeedsReconnect);
    page.click("keep-l1");
    let status = page.status().expect("why");
    assert!(status.contains("connect @alice again"), "{status}");

    page.script
        .fail::<calls::LichessStudyChapters>("Lichess took too long");
    page.click("keep-l1");
    let status = page.status().expect("why");
    assert!(status.contains("Lichess took too long"), "{status}");
    assert!(!page.read(|page| page.lichess.busy));

    page.script
        .answer::<calls::LichessStudyChapters>(Reply::Done(LichessStudyDownload {
            chapters: vec![ChapterInput {
                name: "Najdorf".into(),
                pgn: NAJDORF.into(),
            }],
            modified: None,
        }))
        .fail::<calls::StudyCommand>("The library is full");
    page.click("card-picture-lichess-l1");
    assert_eq!(page.status().as_deref(), Some("The library is full"));
    assert!(page.opened_on_board().is_empty());
}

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
    page.board.made.set(true);
    page.click("keep-l1");
    assert_eq!(page.board.saved.get(), 1, "the board's edits saved first");
    assert_eq!(page.status().as_deref(), Some("Study available offline"));
    assert_eq!(page.opened_on_board(), ["changed copy"]);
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

/// Make all available offline keeps every study of the account's, leaving out those in variants
/// KChess does not play, and stops at the first the library refuses.
#[gpui_kit::test]
fn every_lichess_study_is_kept_offline_at_once(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE]);
    let copy = |id: &str, name: &str, pgn: &str| LichessStudyCopy {
        id: id.into(),
        name: name.into(),
        chapters: vec![ChapterInput {
            name: name.into(),
            pgn: pgn.into(),
        }],
        modified: None,
    };
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![
            lichess_study("l1", "Endgames"),
            lichess_study("l2", "Openings"),
            lichess_study("l3", "Bughouse"),
        ]))
        .answer::<calls::LichessStudiesExport>(Reply::Done(vec![
            copy("l1", "Endgames", CLUB),
            copy("l2", "Openings", NAJDORF),
            copy("l3", "Bughouse", "[Variant \"Bughouse\"]\n\n1. e4 d5 *"),
        ]));
    page.show_lichess_tab();
    page.click("lichess-studies-download-all");
    assert_eq!(
        page.status().as_deref(),
        Some("2 studies available offline · 1 in variants KChess does not play left out")
    );
    assert_eq!(lock(&page.core.studies).len(), 2);
    assert_eq!(page.label("keep-l2").as_deref(), Some("Download latest"));
    assert_eq!(
        page.label(("studies-tabs", 0usize)).as_deref(),
        Some("On this device · 2")
    );

    page.script
        .fail::<calls::StudyCommand>("The library is full");
    page.click("lichess-studies-download-all");
    assert_eq!(
        page.status().as_deref(),
        Some("0 studies available offline · The library is full"),
        "the library refused the first, and the rest would fail alike"
    );

    page.script
        .answer::<calls::LichessStudiesExport>(Reply::NeedsReconnect);
    page.click("lichess-studies-download-all");
    let status = page.status().expect("why");
    assert!(status.contains("connect @alice again"), "{status}");
}

/// Send puts the analysis board in a new private study, named as the study it shows, or adds it
/// as a chapter of the study chosen; the list is read again after.
#[gpui_kit::test]
fn the_analysis_board_is_sent_to_a_lichess_study(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, three(), &[ALICE]);
    page.script
        .answer::<calls::LichessStudies>(Reply::Done(vec![lichess_study("l1", "Endgames")]));
    let sent = lichess_takes_uploads(&page, "newid123");
    *page.board.shown.borrow_mut() = Some(("world".into(), WORLD.into()));
    page.show_lichess_tab();
    let reads = page.script.count::<calls::LichessStudies>();
    page.click("lichess-studies-send");
    assert_eq!(
        lock(&sent).pop(),
        Some((ALICE.into(), String::new(), "Game 6".into(), WORLD.into()))
    );
    assert_eq!(
        page.status().as_deref(),
        Some("Created a private study with “Game 6”")
    );
    assert_eq!(page.script.count::<calls::LichessStudies>(), reads + 1);

    page.click_label("Send the analysis board to");
    page.press("down");
    page.press("enter");
    *page.board.shown.borrow_mut() = Some((String::new(), NAJDORF.into()));
    page.click("lichess-studies-send");
    assert_eq!(
        lock(&sent).pop(),
        Some((
            ALICE.into(),
            "l1".into(),
            "KChess analysis".into(),
            NAJDORF.into()
        ))
    );
    assert_eq!(
        page.status().as_deref(),
        Some("Added “KChess analysis” as a chapter")
    );

    let before = page.notifications();
    page.script
        .fail::<calls::ExportToLichessStudy>("Lichess refused the PGN");
    page.click("lichess-studies-send");
    assert_eq!(page.notifications(), before + 1);
    assert!(!page.read(|page| page.lichess.busy));

    page.script
        .answer::<calls::ExportToLichessStudy>(Reply::NeedsReconnect);
    page.click("lichess-studies-send");
    let status = page.status().expect("why");
    assert!(status.contains("connect @alice again"), "{status}");

    // With nothing on the board, nothing is sent.
    *page.board.shown.borrow_mut() = None;
    let calls = page.script.count::<calls::ExportToLichessStudy>();
    page.click("lichess-studies-send");
    assert_eq!(page.script.count::<calls::ExportToLichessStudy>(), calls);
}

/// With several accounts connected, the tab offers each: the one chosen lists its own studies,
/// and Send no longer names a study of the other's. An account signed out is let go.
#[gpui_kit::test]
fn the_lichess_tab_follows_the_account_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Vec::new(), &[ALICE, "bob"]);
    page.script.on::<calls::LichessStudies>(|call| {
        Ok(Reply::Done(vec![lichess_study(
            &format!("{}-1", call.account.0),
            "Theirs",
        )]))
    });
    let sent = lichess_takes_uploads(&page, "newid123");
    *page.board.shown.borrow_mut() = Some((String::new(), NAJDORF.into()));
    page.show_lichess_tab();
    assert!(page.shows("card-name-lichess-alice-1"));
    page.click_label("Send the analysis board to");
    page.press("down");
    page.press("enter");

    page.click_label("Account");
    page.press("down");
    page.press("enter");
    assert_eq!(page.read(|page| page.lichess.account.clone()), "bob");
    assert!(page.shows("card-name-lichess-bob-1"));
    assert!(!page.shows("card-name-lichess-alice-1"));
    page.click("lichess-studies-send");
    let (account, target, _, _) = lock(&sent).pop().expect("sent");
    assert_eq!(account, "bob");
    assert_ne!(target, "alice-1", "never another account's study");

    *lock(&page.core.accounts) = vec![ALICE.into()];
    let script = page.script();
    page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Accounts]));
    assert_eq!(page.read(|page| page.lichess.account.clone()), ALICE);
    assert!(!page.shows_label("Account"), "one account, no choice");
    assert!(page.read(|page| page.lichess.entries.len() == 1));

    // Signed out of every account, the tabs go and this device's studies show.
    lock(&page.core.accounts).clear();
    let script = page.script();
    page.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::Accounts]));
    assert!(!page.shows(("studies-tabs", 1usize)));
    assert!(page.shows("empty-new-study"));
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
    fn a_study_is_found_by_its_name_players_or_event_in_any_case() {
        let summary = StudySummary {
            fen: String::new(),
            plies: 0,
            comments: 0,
            variations: 0,
            players: "Carlsen – Nepomniachtchi".into(),
            event: "World Championship".into(),
        };
        let text = search_text("Game 6", Some(&summary));
        assert!(found_in(&text, &["game", "carlsen", "world"]));
        assert!(!found_in(&text, &["game", "caruana"]));
        // Nothing searched finds every study.
        assert!(found_in(&search_text("Najdorf", None), &[]));
    }

    #[test]
    fn studies_sort_by_name_or_the_last_changed_first() {
        let (a, b, c) = (study("Study 10", 3), study("Study 2", 1), study("alpha", 2));
        let mut listed = vec![&a, &b, &c];
        sort_studies(&mut listed, true);
        let names: Vec<&str> = listed.iter().map(|study| study.name.as_str()).collect();
        assert_eq!(names, ["alpha", "Study 2", "Study 10"]);
        sort_studies(&mut listed, false);
        let names: Vec<&str> = listed.iter().map(|study| study.name.as_str()).collect();
        assert_eq!(names, ["Study 10", "alpha", "Study 2"]);
    }

    #[test]
    fn the_lichess_tab_is_shown_only_with_an_account_connected() {
        assert!(on_lichess_tab(true, Some("lichess")));
        assert!(!on_lichess_tab(false, Some("lichess")));
        assert!(!on_lichess_tab(true, Some("device")));
        assert!(!on_lichess_tab(true, None));
    }

    #[test]
    fn a_lichess_copy_goes_up_anew_only_while_its_chapters_stand_as_downloaded() {
        let mut copy = study("Copy", 1);
        assert!(!uploadable_as_copy(&copy), "not a Lichess study");
        copy.cloud = Some(StudyCloud {
            account: "alice".into(),
            id: "abcd1234".into(),
            downloaded_pgn: String::new(),
            structure_changed: false,
            downloaded_at: None,
            lichess_modified: None,
        });
        assert!(uploadable_as_copy(&copy));
        if let Some(cloud) = copy.cloud.as_mut() {
            cloud.structure_changed = true;
        }
        assert!(!uploadable_as_copy(&copy));
    }

    #[test]
    fn a_lichess_studys_offline_copy_is_removed_not_deleted() {
        assert_eq!(remove_label(true), "Remove offline copy");
        assert_eq!(remove_label(false), "Delete");
    }

    #[test]
    fn numbers_in_names_compare_by_value_whatever_their_leading_zeros() {
        use std::cmp::Ordering;
        assert_eq!(natural_cmp("Game 007", "Game 7"), Ordering::Equal);
        assert_eq!(natural_cmp("Game 9", "Game 010"), Ordering::Less);
        assert_eq!(natural_cmp("Game", "Game 1"), Ordering::Less);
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

    /// Rows measured at one card width are let go at another: a row made at the first frame's
    /// width and then scrolled out of view kept that height, and the grid came out 18.5 px short.
    #[test]
    fn row_heights_are_kept_for_one_card_width() {
        let mut rows = super::super::RowHeights::default();
        rows.fit(px(210.), 3);
        assert!(rows.record(1, px(387.)));
        assert!(!rows.record(1, px(387.)), "the same height is nothing new");
        assert!(!rows.record(5, px(10.)), "no such row");
        rows.fit(px(210.), 4);
        assert_eq!(rows.heights, [px(0.), px(387.), px(0.), px(0.)]);
        rows.fit(px(240.), 4);
        assert_eq!(rows.heights, [px(0.); 4]);
    }

    /// A row not yet laid out is taken to be as tall as the first one measured, and every row as
    /// tall as the estimate before any is.
    #[test]
    fn rows_not_laid_out_take_the_measured_height() {
        let zero = px(0.);
        assert_eq!(
            resolved_heights(&[zero, px(320.), px(330.), zero], px(100.)),
            [px(320.), px(320.), px(330.), px(320.)]
        );
        assert_eq!(
            resolved_heights(&[zero, zero], px(100.)),
            [px(100.), px(100.)]
        );
        // A card's estimated row is near what one measures (a 210 px card: 361 px).
        let estimate = super::super::estimated_row(px(210.));
        assert!(estimate > px(330.) && estimate < px(400.), "{estimate:?}");
    }

    /// The span to make is what the viewport shows of the grid, measured from the grid's top, and
    /// as much again above and below (at least 200 px); before the first layout, the window.
    #[test]
    fn the_span_made_is_the_view_and_a_margin() {
        let at = |top: f32, height: f32| Bounds {
            origin: point(px(0.), px(top)),
            size: size(px(800.), px(height)),
        };
        // The viewport shows 100..700 of the window; the grid starts 1000 above it (scrolled).
        assert_eq!(
            view_span(at(100., 600.), at(-900., 5000.), px(800.)),
            (px(400.), px(2200.))
        );
        // A short viewport keeps a 200 px margin.
        assert_eq!(
            view_span(at(0., 50.), at(0., 5000.), px(800.)),
            (px(-200.), px(250.))
        );
        // Not laid out yet: the window from the top, and as much again.
        let none = Bounds::default();
        assert_eq!(
            view_span(none, at(0., 100.), px(800.)),
            (px(-800.), px(1600.))
        );
        assert_eq!(
            view_span(at(0., 600.), none, px(800.)),
            (px(-800.), px(1600.))
        );
    }

    #[test]
    fn names_sort_with_their_numbers() {
        assert_eq!(natural_cmp("Study 2", "Study 10"), Ordering::Less);
        assert_eq!(natural_cmp("alpha", "Beta"), Ordering::Less);
        assert_eq!(natural_cmp("Study 7", "study 7"), Ordering::Equal);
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
