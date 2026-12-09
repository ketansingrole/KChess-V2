//! One line above the analysis board: which study the board
//! is, saved as you go, with its chapters; or a way to keep the board as one. The library itself is
//! the Studies page.

mod chapters;
mod details;
mod render;
mod saving;

use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;

use crate::AnalysisPage;
use crate::game::played::DatabaseGame;
use crate::game_db::GameDbHandle;
use crate::studies::{MAX_CHAPTERS, StudyHandle, chapter_items};
use crate::widgets::Choice;
use kchess_contracts::types::{DatabaseSource, Study};
// What the app's end-to-end tests name.
#[cfg(feature = "test-support")]
pub use saving::save_game;

/// The bar's height and its gap to the board, which the board's size leaves room for.
pub(crate) const STUDY_BAR: Pixels = px(48.);
/// "Saved 2 min ago" is redrawn this often.
const CLOCK: Duration = Duration::from_secs(30);

/// The study bar's menus and button, as Quick Pick offers them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StudyAction {
    SaveAsStudy,
    /// Save the board's game in a game database.
    SaveToDatabase,
    /// Save the board's game in the place of the database game it was opened from.
    SaveChanges,
    Details,
    SaveCopy,
    Close,
    /// Delete the study, or a Lichess study's offline copy.
    Remove,
    AddChapter,
    RenameChapter,
    DuplicateChapter,
    MoveChapterUp,
    MoveChapterDown,
    RemoveChapter,
    /// Delete a Lichess study's chapter there and here.
    RemoveCloudChapter,
    PreviousChapter,
    NextChapter,
}

#[doc(hidden)]
pub struct StudyBar {
    analysis: WeakEntity<AnalysisPage>,
    pub(crate) name: Entity<InputState>,
    chapters: Entity<SelectState<Vec<Choice>>>,
    pub(crate) chapter_error: Option<String>,
    /// The study, chapter, name and chapter list the fields were last filled from.
    shown: (String, String, String, Vec<(String, String)>),
    _clock: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl StudyBar {
    /// What the bar's menus allow now: with a study open, its own and its chapters' actions.
    pub(crate) fn actions(&self, cx: &App) -> Vec<StudyAction> {
        let open = self.open(cx);
        study_actions(
            open.as_ref()
                .map(|(study, chapter)| (study, chapter.as_str())),
            self.source(cx).is_some(),
        )
    }

    /// The chapters before and after the one shown, by their ids.
    fn neighbours(&self, cx: &App) -> (Option<String>, Option<String>) {
        let Some((study, chapter)) = self.open(cx) else {
            return (None, None);
        };
        neighbours(&study, &chapter)
    }

    /// Whether the open study is a Lichess study's offline copy, which _Remove_ forgets.
    pub(crate) fn cloud(&self, cx: &App) -> bool {
        self.open(cx)
            .is_some_and(|(study, _)| study.cloud.is_some())
    }

    /// Run an action as its menu item does, if it is still allowed.
    pub(crate) fn act(&mut self, action: StudyAction, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            StudyAction::SaveAsStudy => self.save_new(window, cx),
            StudyAction::SaveToDatabase => self.save_to_database(window, cx),
            StudyAction::SaveChanges => self.save_changes(window, cx),
            StudyAction::Details => self.open_details(window, cx),
            StudyAction::SaveCopy => self.save_copy(window, cx),
            StudyAction::Close => self.close(cx),
            StudyAction::Remove => self.remove(window, cx),
            StudyAction::AddChapter => self.add_chapter(window, cx),
            StudyAction::RenameChapter => self.rename_chapter(window, cx),
            StudyAction::DuplicateChapter => self.duplicate_chapter(window, cx),
            StudyAction::MoveChapterUp => self.move_chapter(-1, window, cx),
            StudyAction::MoveChapterDown => self.move_chapter(1, window, cx),
            StudyAction::RemoveChapter => self.remove_chapter(window, cx),
            StudyAction::RemoveCloudChapter => self.ask_remove_cloud_chapter(window, cx),
            StudyAction::PreviousChapter | StudyAction::NextChapter => {
                let (before, after) = self.neighbours(cx);
                let next = if action == StudyAction::NextChapter {
                    after
                } else {
                    before
                };
                if let Some(chapter) = next {
                    self.select_chapter(chapter, cx);
                }
            }
        }
    }

    pub(crate) fn new(
        analysis: WeakEntity<AnalysisPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> StudyBar {
        let name = cx.new(|cx| InputState::new(window, cx));
        let chapters = cx.new(|cx| SelectState::new(Vec::<Choice>::new(), None, window, cx));
        let library = cx.global::<StudyHandle>().0.clone();
        let subscriptions = vec![
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.rename(window, cx);
                }
            }),
            cx.subscribe(
                &chapters,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        this.select_chapter(value.to_string(), cx);
                    }
                },
            ),
            cx.observe_in(&library, window, |this, _, window, cx| {
                this.sync(window, cx);
                cx.notify();
            }),
        ];
        // The page the bar is made in is made once the bar is: it is followed from then on.
        kchess_ui::with_window(cx, |this: &mut Self, window, cx| {
            if let Some(page) = this.analysis.upgrade() {
                this._subscriptions.push(
                    cx.observe_in(&page, window, |this, _, window, cx| this.sync(window, cx)),
                );
            }
            this.sync(window, cx);
        });
        let clock = crate::timer::redraw_every(CLOCK, cx);
        StudyBar {
            analysis,
            name,
            chapters,
            chapter_error: None,
            shown: Default::default(),
            _clock: clock,
            _subscriptions: subscriptions,
        }
    }

    /// The open study, and its chapter id.
    fn open(&self, cx: &App) -> Option<(Study, String)> {
        let analysis = self.analysis.upgrade()?;
        let analysis = analysis.read(cx);
        let study = cx
            .global::<StudyHandle>()
            .0
            .read(cx)
            .study(analysis.study_id())?
            .clone();
        Some((study, analysis.chapter_id().to_string()))
    }

    /// Refill the name and the chapters when another study, chapter or name is shown: as the
    /// library or the page changes.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let items = chapter_items(&study);
        let (id, name) = (study.id, study.name);
        let shown = (id, chapter.clone(), name.clone(), items.clone());
        if shown == self.shown {
            return;
        }
        if shown.0 != self.shown.0 || shown.1 != self.shown.1 {
            self.chapter_error = None;
        }
        self.shown = shown;
        self.name
            .update(cx, |input, cx| input.set_value(name, window, cx));
        let choices: Vec<Choice> = items
            .into_iter()
            .map(|(value, label)| Choice::new(value, label))
            .collect();
        self.chapters.update(cx, |select, cx| {
            select.set_items(choices, window, cx);
            select.set_selected_value(&SharedString::from(chapter), window, cx);
        });
    }

    fn library(cx: &App) -> Entity<crate::studies::StudyLibrary> {
        cx.global::<StudyHandle>().0.clone()
    }

    /// The database game the board's game came from, while that database is listed and takes
    /// changes, with the database's name.
    fn source(&self, cx: &App) -> Option<(DatabaseGame, String)> {
        let analysis = self.analysis.upgrade()?;
        let game = analysis.read(cx).database_game()?.clone();
        let db = cx.global::<GameDbHandle>().0.read(cx);
        let info = db
            .databases(cx)
            .iter()
            .find(|info| info.id == game.database && info.source != DatabaseSource::Own)?;
        Some((game, info.name.clone()))
    }
}

/// What the bar's menus allow with `open`, the study shown and its chapter's id, if any: with
/// none, keeping the board as a study or in a game database; with one, its own and its
/// chapters' actions. `from_database`: the board's game was opened from a game database, whose
/// place it can be saved back to.
fn study_actions(open: Option<(&Study, &str)>, from_database: bool) -> Vec<StudyAction> {
    let mut saves = vec![StudyAction::SaveToDatabase];
    if from_database {
        saves.insert(0, StudyAction::SaveChanges);
    }
    let Some((study, chapter)) = open else {
        return [StudyAction::SaveAsStudy, StudyAction::Details]
            .into_iter()
            .chain(saves)
            .collect();
    };
    let count = study.chapters.len();
    let mut actions = vec![
        StudyAction::Details,
        saves[0],
        StudyAction::SaveCopy,
        StudyAction::Close,
        StudyAction::Remove,
    ];
    if count < MAX_CHAPTERS {
        actions.push(StudyAction::AddChapter);
    }
    actions.extend(saves.into_iter().skip(1));
    actions.push(StudyAction::RenameChapter);
    if count < MAX_CHAPTERS {
        actions.push(StudyAction::DuplicateChapter);
    }
    let (before, after) = neighbours(study, chapter);
    if before.is_some() {
        actions.push(StudyAction::MoveChapterUp);
    }
    if after.is_some() {
        actions.push(StudyAction::MoveChapterDown);
    }
    if count > 1 {
        actions.push(StudyAction::RemoveChapter);
        // Only while its chapters stand as downloaded: a chapter's place says which it is on
        // Lichess.
        if study
            .cloud
            .as_ref()
            .is_some_and(|cloud| !cloud.structure_changed)
        {
            actions.push(StudyAction::RemoveCloudChapter);
        }
    }
    if before.is_some() {
        actions.push(StudyAction::PreviousChapter);
    }
    if after.is_some() {
        actions.push(StudyAction::NextChapter);
    }
    actions
}

/// The chapters of `study` before and after `chapter`, by their ids; none for a chapter it does
/// not have.
fn neighbours(study: &Study, chapter: &str) -> (Option<String>, Option<String>) {
    let ids: Vec<String> = chapter_items(study).into_iter().map(|(id, _)| id).collect();
    let Some(index) = ids.iter().position(|id| *id == chapter) else {
        return (None, None);
    };
    (
        index
            .checked_sub(1)
            .and_then(|before| ids.get(before).cloned()),
        ids.get(index + 1).cloned(),
    )
}

#[cfg(test)]
mod tests {
    use super::{MAX_CHAPTERS, StudyAction, neighbours, study_actions};
    use kchess_contracts::types::{Study, StudyChapter, StudyCloud};

    use StudyAction::*;

    /// A study of `chapters` chapters, "c1" first.
    fn study(chapters: usize) -> Study {
        Study {
            id: "s".into(),
            name: "Study".into(),
            pgn: String::new(),
            chapters: (1..=chapters)
                .map(|n| StudyChapter {
                    id: format!("c{n}"),
                    name: format!("Chapter {n}"),
                    pgn: String::new(),
                })
                .collect(),
            updated_at: 0.into(),
            cloud: None,
        }
    }

    fn cloud(structure_changed: bool) -> StudyCloud {
        StudyCloud {
            account: "alice".into(),
            id: "abcd1234".into(),
            downloaded_pgn: String::new(),
            structure_changed,
            downloaded_at: None,
            lichess_modified: None,
        }
    }

}
