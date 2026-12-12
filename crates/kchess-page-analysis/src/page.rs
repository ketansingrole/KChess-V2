//! The analysis board as the shell drives it: its name, its life as it is shown and left, and
//! its actions with the study bar's.

use gpui_kit::*;
use kchess_ui::text;

use super::AnalysisPage;
use crate::study_bar::StudyAction;
use kchess_ui_nav::page::{ActionInfo, ActionRole, Page, PageAction, PageView};

/// The board's own actions, as its menu and keys offer them, and the study bar's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Flip,
    CopyFen,
    CopyPgn,
    CopyLine,
    Import,
    /// The study bar's, and whether the study is a Lichess study's offline copy.
    Study(StudyAction, bool),
}

impl PageAction for Action {
    fn info(&self) -> ActionInfo {
        match *self {
            Action::Flip => ActionInfo::flip("analysis:flip"),
            Action::CopyFen => ActionInfo::new(
                "analysis:copy-fen",
                text::analysis::COPY_FEN,
                "copy",
                "position clipboard",
            ),
            Action::CopyPgn => ActionInfo::new(
                "analysis:copy-pgn",
                text::analysis::COPY_PGN,
                "file-text",
                "game moves clipboard",
            )
            .role(ActionRole::Copy),
            Action::CopyLine => ActionInfo::new(
                "analysis:copy-line",
                text::analysis::COPY_LINE,
                "list-tree",
                "variation moves pgn clipboard",
            ),
            Action::Import => ActionInfo::new(
                "analysis:import",
                text::analysis::IMPORT_A_POSITION_OR_GAME_2,
                "import",
                "paste pgn fen link",
            ),
            Action::Study(action, cloud) => study_info(action, cloud),
        }
    }
}

fn study_info(action: StudyAction, cloud: bool) -> ActionInfo {
    let (id, label, glyph, keywords) = match action {
        StudyAction::SaveAsStudy => (
            "save",
            text::analysis::SAVE_AS_STUDY,
            "book-plus",
            "keep store",
        ),
        StudyAction::SaveToDatabase => (
            "save-database",
            text::analysis::SAVE_TO_GAME_DATABASE,
            "database",
            "keep store pgn games add",
        ),
        StudyAction::SaveChanges => (
            "save-changes",
            text::analysis::SAVE_CHANGES_TO_GAME_DATABASE,
            "save",
            "keep store pgn edit replace",
        ),
        StudyAction::Details => (
            "details",
            text::analysis::GAME_DETAILS,
            "file-pen-line",
            "headers pgn tags",
        ),
        StudyAction::SaveCopy => (
            "copy",
            text::analysis::SAVE_A_COPY,
            "copy",
            "duplicate study",
        ),
        StudyAction::Close => (
            "close",
            text::analysis::CLOSE_STUDY,
            "book-x",
            "unsaved analysis",
        ),
        StudyAction::Remove if cloud => (
            "remove",
            text::analysis::REMOVE_OFFLINE_COPY,
            "trash-2",
            "lichess study",
        ),
        StudyAction::Remove => ("remove", text::analysis::DELETE_STUDY, "trash-2", "remove"),
        StudyAction::AddChapter => ("add-chapter", text::analysis::ADD_CHAPTER, "plus", "new"),
        StudyAction::RenameChapter => (
            "rename-chapter",
            text::analysis::RENAME_CHAPTER,
            "pencil",
            "name",
        ),
        StudyAction::DuplicateChapter => (
            "duplicate-chapter",
            text::analysis::DUPLICATE_CHAPTER,
            "copy",
            "copy",
        ),
        StudyAction::MoveChapterUp => (
            "move-chapter-up",
            text::analysis::MOVE_CHAPTER_UP,
            "chevron-up",
            "reorder",
        ),
        StudyAction::MoveChapterDown => (
            "move-chapter-down",
            text::analysis::MOVE_CHAPTER_DOWN,
            "chevron-down",
            "reorder",
        ),
        StudyAction::RemoveChapter => (
            "delete-chapter",
            text::analysis::DELETE_CHAPTER,
            "trash-2",
            "remove",
        ),
        StudyAction::RemoveCloudChapter => (
            "delete-cloud-chapter",
            text::analysis::DELETE_CHAPTER_ON_LICHESS,
            "trash-2",
            "remove cloud study",
        ),
        StudyAction::PreviousChapter => (
            "previous-chapter",
            text::analysis::PREVIOUS_CHAPTER,
            "chevron-left",
            "back",
        ),
        StudyAction::NextChapter => (
            "next-chapter",
            text::analysis::NEXT_CHAPTER,
            "chevron-right",
            "forward",
        ),
    };
    ActionInfo::new(format!("study:{id}"), label, glyph, keywords)
}

impl PageView for AnalysisPage {
    const PAGE: Page = Page::Analysis;

    type Action = Action;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        AnalysisPage::new(window, cx)
    }

    /// The board's engine follows the board only while it is shown.
    fn shown(this: &Entity<Self>, _again: bool, _window: &mut Window, cx: &mut App) {
        this.update(cx, |analysis, cx| analysis.attach(cx));
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.update(cx, |analysis, cx| analysis.detach(cx));
    }

    fn actions(&self, cx: &App) -> Vec<Action> {
        let bar = self.study_bar();
        let bar = bar.read(cx);
        let cloud = bar.cloud(cx);
        [
            Action::Flip,
            Action::CopyFen,
            Action::CopyPgn,
            Action::CopyLine,
            Action::Import,
        ]
        .into_iter()
        .chain(
            bar.actions(cx)
                .into_iter()
                .map(|action| Action::Study(action, cloud)),
        )
        .collect()
    }

    fn act(this: &Entity<Self>, action: Action, window: &mut Window, cx: &mut App) {
        if let Action::Study(action, _) = action {
            let bar = this.read(cx).study_bar();
            bar.update(cx, |bar, cx| bar.act(action, window, cx));
            return;
        }
        this.update(cx, |board, cx| match action {
            Action::Flip => board.flip(cx),
            Action::CopyFen => board.copy_fen(window, cx),
            Action::CopyPgn => board.copy_pgn(window, cx),
            Action::CopyLine => board.copy_shown_line(window, cx),
            Action::Import => board.open_import(window, cx),
            Action::Study(..) => {}
        });
    }

    /// New on the analysis board is a fresh board, asking first when that would lose
    /// unsaved analysis.
    fn new_here(_this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        super::new_board(window, cx);
    }
}
