//! One line above the analysis board: which study the board
//! is, saved as you go, with its chapters; or a way to keep the board as one. The library itself is
//! the Studies page.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::AnalysisPage;
use crate::game::played::DatabaseGame;
use crate::game_db::GameDbHandle;
use crate::name_dialog::NameDialog;
use crate::studies::{MAX_CHAPTERS, StudyHandle, chapter_items};
use crate::theme::Palette;
use crate::widgets::Choice;
use crate::widgets::time_ago;
use kchess_contracts::types::{DatabaseSource, Study, StudyChapter, StudyCommand};
use kchess_games::now_ms;
use kchess_ui::icon;
use kchess_ui_nav::page::Page;

/// The bar's height and its gap to the board, which the board's size leaves room for.
pub(crate) const STUDY_BAR: Pixels = px(48.);
/// "Saved 2 min ago" is redrawn this often.
const CLOCK: Duration = Duration::from_secs(30);
const RESULTS: [&str; 4] = ["*", "1-0", "0-1", "1/2-1/2"];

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

pub struct StudyBar {
    analysis: WeakEntity<AnalysisPage>,
    name: Entity<InputState>,
    chapters: Entity<SelectState<Vec<Choice>>>,
    chapter_error: Option<String>,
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
            cx.observe(&library, |_, _, cx| cx.notify()),
        ];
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

    /// Refill the name and the chapters when another study, chapter or name is shown.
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

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, _)) = self.open(cx) else {
            return;
        };
        let current = study.name.clone();
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() || name == current {
            self.name
                .update(cx, |input, cx| input.set_value(current, window, cx));
            return;
        }
        let library = Self::library(cx);
        let answer = library.read(cx).command(StudyCommand::Rename {
            id: study.id.clone(),
            name,
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = answer.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(result) => library.update(cx, |library, cx| {
                    library.apply(&result);
                    cx.notify();
                }),
                Err(cause) => {
                    this.name
                        .update(cx, |input, cx| input.set_value(current, window, cx));
                    window.push_notification(
                        Notification::error(cause).title("Could not rename the study"),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    /// Show another chapter once the board's edits are saved: a save another window's change
    /// refused keeps them on the board as an unsaved copy instead of losing them.
    pub fn select_chapter(&mut self, chapter: String, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let study = analysis.read(cx).study_id().to_string();
        let from = analysis.read(cx).chapter_id().to_string();
        if from == chapter {
            return;
        }
        let flushed = analysis.update(cx, |analysis, cx| analysis.flush_study(cx));
        cx.spawn(async move |this, cx| {
            let saved = flushed.await;
            this.update(cx, |this, cx| {
                // The board moved on meanwhile, or its save was refused: it stays as it is.
                let still = {
                    let board = analysis.read(cx);
                    board.study_id() == study && board.chapter_id() == from
                };
                if saved.is_err() || !still {
                    return;
                }
                this.chapter_error = analysis
                    .update(cx, |analysis, cx| {
                        analysis.open_study(&study, Some(&chapter), cx)
                    })
                    .err();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Run a chapter command once the board's edits are saved, then show the chapter it names.
    fn chapter_command(
        &mut self,
        command: StudyCommand,
        dialog: Option<Entity<NameDialog>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let study = analysis.read(cx).study_id().to_string();
        let flushed = analysis.update(cx, |analysis, cx| analysis.flush_study(cx));
        let navigation = analysis.read(cx).navigation();
        let library = Self::library(cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = async {
                flushed.await?;
                let answer = this
                    .update(cx, |_, cx| library.read(cx).command(command))
                    .map_err(|_| "The analysis board closed".to_string())?;
                answer.await
            }
            .await;
            this.update_in(cx, |this, window, cx| match outcome {
                Ok(result) => {
                    library.update(cx, |library, cx| {
                        library.apply(&result);
                        cx.notify();
                    });
                    // A board that moved on meanwhile (another study, a position) stays as it
                    // is: the copy or the new chapter is in the study, not opened over the board.
                    let still = analysis.read(cx).navigation() == navigation;
                    if let Some(id) = result.id.as_deref().filter(|_| still) {
                        this.chapter_error = analysis
                            .update(cx, |analysis, cx| analysis.open_study(&study, Some(id), cx))
                            .err();
                    }
                    if dialog.is_some() {
                        window.close_dialog(cx);
                    }
                    cx.notify();
                }
                Err(cause) => match &dialog {
                    Some(dialog) => dialog.update(cx, |dialog, cx| dialog.fail(cause, cx)),
                    None => {
                        this.chapter_error = Some(cause);
                        cx.notify();
                    }
                },
            })
            .ok();
        })
        .detach();
    }

    fn add_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let bar = cx.entity().downgrade();
        let Some((study, _)) = self.open(cx) else {
            return;
        };
        NameDialog::open(
            "Add chapter",
            "",
            "Add",
            window,
            cx,
            move |name, dialog, window, cx| {
                let command = StudyCommand::AddChapter {
                    id: study.id.clone(),
                    name,
                };
                bar.update(cx, |bar, cx| {
                    bar.chapter_command(command, Some(dialog), window, cx)
                })
                .ok();
            },
        );
    }

    fn rename_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let current = study
            .chapter(&chapter)
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        crate::studies::ask_name(
            "Rename chapter",
            &current,
            "Save",
            window,
            cx,
            move |name| StudyCommand::RenameChapter {
                id: study.id.clone(),
                chapter_id: chapter.clone(),
                name,
            },
        );
    }

    pub fn duplicate_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let command = StudyCommand::DuplicateChapter {
            id: study.id.clone(),
            chapter_id: chapter,
        };
        self.chapter_command(command, None, window, cx);
    }

    /// Move the chapter shown one place earlier (`-1`) or later (`1`); it stays open.
    fn move_chapter(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let ids: Vec<String> = crate::studies::chapter_items(&study)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let Some(index) = ids.iter().position(|id| *id == chapter) else {
            return;
        };
        let Some(to) = index.checked_add_signed(by).filter(|to| *to < ids.len()) else {
            return;
        };
        let command = StudyCommand::MoveChapter {
            id: study.id.clone(),
            chapter_id: chapter,
            index: to as u32,
        };
        self.chapter_command(command, None, window, cx);
    }

    /// Delete the chapter shown: the board lets go of it first, so a pending save cannot bring it
    /// back; the next chapter opens, or this one again when it could not be deleted. The notice's
    /// Undo puts the chapter back where it was and opens it.
    /// Asks before deleting the chapter shown on Lichess and here: there is no Undo.
    fn ask_remove_cloud_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let name = study
            .chapter(&chapter)
            .map(|chapter| chapter.name.clone())
            .unwrap_or_default();
        let bar = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            "Delete this chapter on Lichess?",
            format!("“{name}” will be deleted from the study on Lichess and on this computer."),
            "Delete",
            move |window, cx| {
                bar.update(cx, |bar, cx| bar.remove_cloud_chapter(window, cx))
                    .ok();
            },
        );
    }

    /// Deletes the chapter shown on Lichess, then here; the study stays linked.
    fn remove_cloud_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let (id, account) = (
            study.id.clone(),
            study.cloud.map(|cloud| cloud.account).unwrap_or_default(),
        );
        // The board's edits are saved first: the chapter's are the person's to lose, not the
        // others'.
        let closed = analysis.update(cx, |analysis, cx| analysis.close_study(cx));
        let library = Self::library(cx);
        cx.spawn_in(window, async move |this, cx| {
            if !closed.await {
                this.update(cx, |this, cx| {
                    this.chapter_error = analysis.read(cx).study_error().map(str::to_string);
                    cx.notify();
                })
                .ok();
                return;
            }
            // The board the chapter left: reopened on the study only while it stays so.
            let emptied = analysis.read_with(cx, |analysis, _| analysis.empty_board());
            let Ok(deleted) = this.update(cx, |_, cx| {
                cx.global::<crate::core::AppCore>().request(
                    kchess_contracts::calls::DeleteCloudChapter {
                        id: kchess_contracts::check::LibraryId(id.clone()),
                        chapter: kchess_contracts::check::LibraryId(chapter.clone()),
                    },
                )
            }) else {
                return;
            };
            let deleted = deleted.await;
            this.update_in(cx, |this, _, cx| {
                let next = match deleted {
                    Ok(kchess_contracts::types::Reply::Done(result)) => {
                        library.update(cx, |library, cx| {
                            library.apply(&result);
                            cx.notify();
                        });
                        result.id
                    }
                    Ok(kchess_contracts::types::Reply::NeedsReconnect) => {
                        this.chapter_error =
                            Some(format!("Connect @{account} again to allow study access"));
                        Some(chapter.clone())
                    }
                    Err(cause) => {
                        this.chapter_error =
                            Some(kchess_ui_app::loading::failure("studies", &cause));
                        Some(chapter.clone())
                    }
                };
                // Another game opened, moves entered or details typed while Lichess answered:
                // the board keeps them. The study once opened over them.
                let untouched = emptied.is_some() && analysis.read(cx).empty_board() == emptied;
                if untouched {
                    let opened = analysis.update(cx, |analysis, cx| {
                        analysis.open_study(&id, next.as_deref(), cx)
                    });
                    if let Err(cause) = opened {
                        this.chapter_error = Some(cause);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove_chapter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let Some((study, chapter)) = self.open(cx) else {
            return;
        };
        let id = study.id;
        let closed = analysis.update(cx, |analysis, cx| analysis.close_study(cx));
        let library = Self::library(cx);
        cx.spawn_in(window, async move |this, cx| {
            if !closed.await {
                this.update(cx, |this, cx| {
                    this.chapter_error = analysis.read(cx).study_error().map(str::to_string);
                    cx.notify();
                })
                .ok();
                return;
            }
            // The chapter as the board left it, and its place, for Undo.
            let Ok((answer, removed)) = this.update(cx, |_, cx| {
                let library = library.read(cx);
                let removed = library.study(&id).and_then(|study| {
                    let index = study
                        .chapters
                        .iter()
                        .position(|entry| entry.id == chapter)?;
                    Some((index, study.chapters[index].clone()))
                });
                let answer = library.command(StudyCommand::RemoveChapter {
                    id: id.clone(),
                    chapter_id: chapter.clone(),
                });
                (answer, removed)
            }) else {
                return;
            };
            let result = answer.await;
            this.update_in(cx, |this, window, cx| {
                let next = match &result {
                    Ok(result) => {
                        library.update(cx, |library, cx| {
                            library.apply(result);
                            cx.notify();
                        });
                        if let Some((index, removed)) = removed.clone() {
                            Self::offer_undo_remove(
                                (&library, &analysis),
                                id.clone(),
                                (index, removed),
                                window,
                                cx,
                            );
                        }
                        result.id.clone()
                    }
                    Err(cause) => {
                        this.chapter_error = Some(cause.clone());
                        Some(chapter.clone())
                    }
                };
                let opened = analysis.update(cx, |analysis, cx| {
                    analysis.open_study(&id, next.as_deref(), cx)
                });
                if let Err(cause) = opened {
                    this.chapter_error = Some(cause);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The notice of a deleted chapter, whose Undo puts it back at `index` and opens it.
    fn offer_undo_remove(
        (library, analysis): (&Entity<crate::studies::StudyLibrary>, &Entity<AnalysisPage>),
        id: String,
        (index, chapter): (usize, StudyChapter),
        window: &mut Window,
        cx: &mut App,
    ) {
        let name = chapter.name.clone();
        let cloud = library
            .read(cx)
            .study(&id)
            .is_some_and(|study| study.cloud.is_some());
        let note = Notification::new().title(format!("Deleted “{name}”"));
        let note = if cloud {
            note.message("The Lichess copy is unchanged")
        } else {
            note
        };
        let (library, analysis) = (library.clone(), analysis.clone());
        window.push_notification(
            crate::widgets::action_notification(
                note,
                "undo-delete-chapter",
                "Undo",
                move |window, cx| {
                    let answer = library.read(cx).command(StudyCommand::RestoreChapter {
                        id: id.clone(),
                        chapter: chapter.clone(),
                        index: index as u32,
                    });
                    let (library, analysis, id) = (library.clone(), analysis.clone(), id.clone());
                    window
                        .spawn(cx, async move |cx| {
                            let result = answer.await;
                            cx.update(|window, cx| match result {
                                Ok(result) => {
                                    library.update(cx, |library, cx| {
                                        library.apply(&result);
                                        cx.notify();
                                    });
                                    let chapter = result.id.clone();
                                    // The board saves the chapter it shows before it changes.
                                    let opened = analysis.update(cx, |analysis, cx| {
                                        analysis.open_study(&id, chapter.as_deref(), cx)
                                    });
                                    if let Err(cause) = opened {
                                        window.push_notification(Notification::error(cause), cx);
                                    }
                                }
                                Err(cause) => {
                                    window.push_notification(Notification::error(cause), cx)
                                }
                            })
                            .ok();
                        })
                        .detach();
                },
            ),
            cx,
        );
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

    /// Asks which database, then saves the board's game in it.
    fn save_to_database(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let first = analysis
            .read(cx)
            .database_game()
            .map(|game| game.database.clone());
        let ask = kchess_ui_board::database_target::Ask {
            title: "Save to a database",
            choices: kchess_ui_board::database_target::targets(
                cx.global::<GameDbHandle>().0.read(cx).databases(cx),
                None,
            ),
            kind: "Database",
            first,
            name: "Saved games".to_string(),
            confirm: "Save".to_string(),
            glyph: "save",
        };
        kchess_ui_board::database_target::open(ask, window, cx, move |into, name, window, cx| {
            save_game(&analysis, into, name, None, window, cx)
        });
    }

    /// Saves the board's game in the place of the database game it was opened from.
    fn save_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(analysis), Some((game, _))) = (self.analysis.upgrade(), self.source(cx)) else {
            return;
        };
        save_game(
            &analysis,
            Some(game.database),
            None,
            Some(game.game),
            window,
            cx,
        );
    }

    fn save_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let name = analysis
            .read(cx)
            .players()
            .unwrap_or_else(|| Self::library(cx).read(cx).fresh_name("Untitled study"));
        NameDialog::open(
            "Save as study",
            &name,
            "Save study",
            window,
            cx,
            move |name, dialog, window, cx| {
                let saved = analysis.update(cx, |analysis, cx| analysis.save_as_study(name, cx));
                window
                    .spawn(cx, async move |cx| {
                        let saved = saved.await;
                        cx.update(|window, cx| match saved {
                            Ok(_) => {
                                window.close_dialog(cx);
                                window.push_notification(
                                    Notification::success(
                                        "Changes on the board are now saved to it automatically",
                                    )
                                    .title("Study saved"),
                                    cx,
                                );
                            }
                            Err(cause) => dialog.update(cx, |dialog, cx| dialog.fail(cause, cx)),
                        })
                        .ok();
                    })
                    .detach();
            },
        );
    }

    fn save_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(analysis), Some((study, _))) = (self.analysis.upgrade(), self.open(cx)) else {
            return;
        };
        let name: String = study.name.chars().take(113).collect();
        let copy = format!("{name} (copy)");
        let saved = analysis.update(cx, |analysis, cx| analysis.save_as_study(copy.clone(), cx));
        window
            .spawn(cx, async move |cx| {
                let saved = saved.await;
                cx.update(|window, cx| {
                    // The board now edits the copy; say so, since the original stops changing.
                    let note = match saved {
                        Ok(_) => Notification::success(format!(
                            "Now editing “{copy}”. The original is unchanged."
                        ))
                        .title("Saved a copy"),
                        Err(cause) => Notification::error(cause),
                    };
                    window.push_notification(note, cx);
                })
                .ok();
            })
            .detach();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(analysis) = self.analysis.upgrade() {
            analysis
                .update(cx, |analysis, cx| analysis.close_study(cx))
                .detach();
        }
    }

    /// Delete the open study; the board keeps its moves, and Undo brings the study back.
    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(analysis), Some((study, chapter))) = (self.analysis.upgrade(), self.open(cx))
        else {
            return;
        };
        let navigation = analysis.read(cx).navigation();
        let id = study.id;
        let library = Self::library(cx);
        let answer = library
            .read(cx)
            .command(StudyCommand::Remove { id: id.clone() });
        window
            .spawn(cx, async move |cx| {
                let result = answer.await;
                cx.update(|window, cx| {
                    let removed = match result {
                        Ok(result) => {
                            library.update(cx, |library, cx| {
                                library.apply(&result);
                                cx.notify();
                            });
                            result.removed
                        }
                        Err(cause) => {
                            window.push_notification(Notification::error(cause), cx);
                            return;
                        }
                    };
                    let Some(removed) = removed else {
                        return;
                    };
                    let name = removed.name.clone();
                    let (library, analysis) = (library.clone(), analysis.clone());
                    let (id, chapter) = (id.clone(), chapter.clone());
                    window.push_notification(
                        crate::widgets::action_notification(
                            Notification::new()
                                .title(format!("Deleted “{name}”"))
                                .message("The board keeps its moves"),
                            "undo-delete-study",
                            "Undo",
                            move |window, cx| {
                                restore(
                                    &library,
                                    &analysis,
                                    removed.clone(),
                                    (id.clone(), chapter.clone(), navigation),
                                    window,
                                    cx,
                                );
                            },
                        ),
                        cx,
                    );
                })
                .ok();
            })
            .detach();
    }

    fn open_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let details = cx.new(|cx| GameDetails::new(analysis, window, cx));
        crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title("Game details")
                .w(px(512.))
                .child(details.clone())
        });
    }
}

/// Undo a deleted study, and link the board to it again while it still holds its moves.
fn restore(
    library: &Entity<crate::studies::StudyLibrary>,
    analysis: &Entity<AnalysisPage>,
    removed: Study,
    (id, chapter, navigation): (String, String, u64),
    window: &mut Window,
    cx: &mut App,
) {
    let answer = library
        .read(cx)
        .command(StudyCommand::Restore { study: removed });
    let (library, analysis) = (library.clone(), analysis.clone());
    window
        .spawn(cx, async move |cx| {
            let result = answer.await;
            cx.update(|window, cx| match result {
                Ok(result) => {
                    library.update(cx, |library, cx| {
                        library.apply(&result);
                        cx.notify();
                    });
                    analysis.update(cx, |analysis, cx| {
                        analysis.relink(id, chapter, navigation, cx)
                    });
                }
                Err(cause) => window.push_notification(Notification::error(cause), cx),
            })
            .ok();
        })
        .detach();
}

/// Saves the board's game in the database `into`, or a new one named `name`, in the place of
/// game `replacing` when given; the board's game is then that database's game, while the board
/// still holds it.
#[cfg_attr(
    not(feature = "test-support"),
    allow(unreachable_pub, reason = "public for the end-to-end tests")
)]
pub fn save_game(
    analysis: &Entity<AnalysisPage>,
    into: Option<String>,
    name: Option<String>,
    replacing: Option<u64>,
    window: &mut Window,
    cx: &mut App,
) {
    let (pgn, navigation) = {
        let analysis = analysis.read(cx);
        (analysis.pgn(), analysis.navigation())
    };
    let save = crate::game_db::save_game(into, name, replacing, pgn, cx);
    let analysis = analysis.downgrade();
    window
        .spawn(cx, async move |cx| {
            let saved = save.await;
            cx.update(|window, cx| {
                let notification = match saved {
                    Ok(saved) => {
                        let game = DatabaseGame {
                            database: saved.database.id.clone(),
                            game: saved.game,
                        };
                        analysis
                            .update(cx, |analysis, cx| {
                                analysis.saved_to_database(game, navigation, cx)
                            })
                            .ok();
                        Notification::success(format!("Saved to {}", saved.database.name))
                    }
                    Err(cause) => Notification::error(crate::loading::failure("game-db", &cause))
                        .title("Could not save the game"),
                };
                window.push_notification(notification, cx);
            })
            .ok();
        })
        .detach();
}

impl Render for StudyBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(window, cx);
        let palette = *cx.global::<Palette>();
        let open = self.open(cx);
        let error = self
            .analysis
            .upgrade()
            .and_then(|analysis| analysis.read(cx).study_error().map(str::to_string));
        let bar = cx.entity().downgrade();
        let menu_bar = bar.clone();
        let has_study = open.is_some();
        let cloud = self.cloud(cx);
        let changes = self.source(cx).map(|(_, name)| name);
        let menu = Button::new("study-actions")
            .ghost()
            .small()
            .icon(icon("ellipsis"))
            .accessibility_label("Study actions")
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let action = |run: fn(&mut StudyBar, &mut Window, &mut Context<StudyBar>)| {
                    let bar = menu_bar.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        bar.update(cx, |bar, cx| run(bar, window, cx)).ok();
                    }
                };
                let menu = menu
                    .item(
                        PopupMenuItem::new("Game details…")
                            .icon(icon("file-pen-line"))
                            .on_click(action(StudyBar::open_details)),
                    )
                    .separator()
                    .when_some(changes.clone(), |menu, name| {
                        menu.item(
                            PopupMenuItem::new(format!("Save changes to {name}"))
                                .icon(icon("save"))
                                .on_click(action(StudyBar::save_changes)),
                        )
                    })
                    .item(
                        PopupMenuItem::new("Save to database…")
                            .icon(icon("database"))
                            .on_click(action(StudyBar::save_to_database)),
                    );
                if !has_study {
                    return menu;
                }
                menu.separator()
                    .item(
                        PopupMenuItem::new("Save a copy")
                            .icon(icon("copy"))
                            .on_click(action(StudyBar::save_copy)),
                    )
                    .item(
                        PopupMenuItem::new("Close study")
                            .icon(icon("book-x"))
                            .on_click(action(|bar, _, cx| bar.close(cx))),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new(if cloud {
                            "Remove offline copy"
                        } else {
                            "Delete study"
                        })
                        .icon(icon("trash-2"))
                        .on_click(action(StudyBar::remove)),
                    )
            });
        let left =
            match &open {
                Some((study, _)) => {
                    let count = study.chapters.len();
                    let chapter_bar = bar.clone();
                    let (before, after) = self.neighbours(cx);
                    let movable = (before.is_some(), after.is_some());
                    let chapter_menu = Button::new("chapter-actions")
                        .ghost()
                        .small()
                        .icon(icon("ellipsis"))
                        .accessibility_label("Chapter actions")
                        .dropdown_menu(move |menu, _, _| {
                            let action =
                                |run: fn(&mut StudyBar, &mut Window, &mut Context<StudyBar>)| {
                                    let bar = chapter_bar.clone();
                                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                        bar.update(cx, |bar, cx| run(bar, window, cx)).ok();
                                    }
                                };
                            menu.item(
                                PopupMenuItem::new("Add chapter")
                                    .icon(icon("plus"))
                                    .disabled(count >= MAX_CHAPTERS)
                                    .on_click(action(StudyBar::add_chapter)),
                            )
                            .item(
                                PopupMenuItem::new("Rename chapter")
                                    .icon(icon("pencil"))
                                    .on_click(action(StudyBar::rename_chapter)),
                            )
                            .item(
                                PopupMenuItem::new("Duplicate chapter")
                                    .icon(icon("copy"))
                                    .disabled(count >= MAX_CHAPTERS)
                                    .on_click(action(StudyBar::duplicate_chapter)),
                            )
                            .item(
                                PopupMenuItem::new("Move up")
                                    .icon(icon("chevron-up"))
                                    .disabled(!movable.0)
                                    .on_click(action(|bar, window, cx| {
                                        bar.move_chapter(-1, window, cx)
                                    })),
                            )
                            .item(
                                PopupMenuItem::new("Move down")
                                    .icon(icon("chevron-down"))
                                    .disabled(!movable.1)
                                    .on_click(action(|bar, window, cx| {
                                        bar.move_chapter(1, window, cx)
                                    })),
                            )
                            .separator()
                            .item(
                                PopupMenuItem::new("Delete chapter")
                                    .icon(icon("trash-2"))
                                    .disabled(count <= 1)
                                    .on_click(action(StudyBar::remove_chapter)),
                            )
                        });
                    let saved = study.updated_at_ms();
                    h_flex()
                        .gap(px(8.))
                        .flex_wrap()
                        .child(
                            div()
                                .w(px(280.))
                                .text_size(px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.highlighted)
                                .child(
                                    Input::new(&self.name)
                                        .appearance(false)
                                        .small()
                                        .aria_label("Study name"),
                                ),
                        )
                        .child(
                            h_flex()
                                .w(px(260.))
                                .gap(px(4.))
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Select::new(&self.chapters)
                                            .small()
                                            .accessibility_label("Study chapter"),
                                    ),
                                )
                                .child(chapter_menu),
                        )
                        .child(
                            h_flex()
                                .gap(px(4.))
                                .text_size(px(12.))
                                .text_color(if error.is_some() {
                                    palette.error
                                } else {
                                    palette.dimmed
                                })
                                .child(
                                    if error.is_some() {
                                        icon("triangle-alert")
                                    } else {
                                        icon("check")
                                    }
                                    .size(px(14.)),
                                )
                                .child(error.clone().unwrap_or_else(|| {
                                    format!("Saved {}", time_ago(saved, now_ms()))
                                })),
                        )
                        .into_any_element()
                }
                None => h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .text_color(palette.text_muted)
                            .child("Unsaved analysis"),
                    )
                    .child(
                        Button::new("save-as-study")
                            .flex_none()
                            .ghost()
                            .small()
                            .icon(icon("book-plus"))
                            .label("Save as study")
                            .on_click(cx.listener(|this, _, window, cx| this.save_new(window, cx))),
                    )
                    .into_any_element(),
            };
        v_flex()
            .h(STUDY_BAR)
            .child(
                h_flex()
                    .min_h(px(36.))
                    .gap(px(8.))
                    .child(
                        if open.is_some() {
                            icon("book-open")
                        } else {
                            icon("book-dashed")
                        }
                        .size(px(18.))
                        .flex_none()
                        .text_color(palette.text_muted),
                    )
                    .child(div().flex_1().min_w_0().child(left))
                    .child(
                        Button::new("all-studies")
                            .ghost()
                            .small()
                            .icon(icon("library-big"))
                            .label("All studies")
                            .on_click(|_, window, cx| {
                                kchess_ui_nav::shell::open(Page::Studies, window, cx)
                            }),
                    )
                    .child(menu),
            )
            .children(self.chapter_error.clone().map(|error| {
                div()
                    .text_size(px(12.))
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(open.is_none() && error.is_some(), |bar| {
                bar.child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.error)
                        .child(error.clone().unwrap_or_default()),
                )
            })
    }
}

/// The game's details (`Game details…`): its players, event, date and result, edited in place.
struct GameDetails {
    fields: Vec<(&'static str, &'static str, Entity<InputState>)>,
    result: Entity<SelectState<Vec<SharedString>>>,
    _subscriptions: Vec<Subscription>,
}

impl GameDetails {
    fn new(analysis: Entity<AnalysisPage>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut subscriptions = Vec::new();
        let fields: Vec<_> = [
            ("White", "White", ""),
            ("Black", "Black", ""),
            ("Event", "Event", ""),
            ("Date", "Date", "YYYY.MM.DD"),
        ]
        .into_iter()
        .map(|(key, label, placeholder)| {
            let value = analysis.read(cx).header(key);
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            });
            let target = analysis.clone();
            subscriptions.push(
                cx.subscribe(&input, move |_, input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        let value = input.read(cx).value().to_string();
                        target.update(cx, |analysis, cx| analysis.set_header(key, &value, cx));
                    }
                }),
            );
            (key, label, input)
        })
        .collect();
        let current = analysis.read(cx).header("Result");
        let chosen = RESULTS
            .iter()
            .position(|result| *result == current)
            .unwrap_or(0);
        let result = cx.new(|cx| {
            SelectState::new(
                RESULTS
                    .iter()
                    .map(|result| SharedString::from(*result))
                    .collect(),
                Some(gpui_kit::component::IndexPath::new(chosen)),
                window,
                cx,
            )
        });
        let target = analysis.clone();
        subscriptions.push(cx.subscribe(
            &result,
            move |_, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    let value = value.to_string();
                    target.update(cx, |analysis, cx| analysis.set_header("Result", &value, cx));
                }
            },
        ));
        GameDetails {
            fields,
            result,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for GameDetails {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let field = |label: &'static str, control: AnyElement| {
            v_flex()
                .flex_1()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.highlighted)
                        .child(label),
                )
                .child(control)
        };
        let mut cells: Vec<AnyElement> = self
            .fields
            .iter()
            .map(|(_, label, input)| {
                field(
                    label,
                    Input::new(input).aria_label(*label).into_any_element(),
                )
                .into_any_element()
            })
            .collect();
        cells.push(
            field(
                "Result",
                Select::new(&self.result)
                    .accessibility_label("Result")
                    .into_any_element(),
            )
            .into_any_element(),
        );
        let mut rows = Vec::new();
        let mut cells = cells.into_iter().peekable();
        while cells.peek().is_some() {
            let row: Vec<AnyElement> = cells.by_ref().take(2).collect();
            let alone = row.len() == 1;
            rows.push(
                h_flex()
                    .gap(px(12.))
                    .items_start()
                    .children(row)
                    .when(alone, |row| row.child(div().flex_1())),
            );
        }
        v_flex().gap(px(12.)).children(rows)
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

    #[test]
    fn a_board_without_a_study_can_be_kept_as_one_or_in_a_database() {
        assert_eq!(
            study_actions(None, false),
            [SaveAsStudy, Details, SaveToDatabase]
        );
        assert_eq!(
            study_actions(None, true),
            [SaveAsStudy, Details, SaveChanges, SaveToDatabase]
        );
    }

    #[test]
    fn a_study_of_one_chapter_cannot_lose_it_or_move_it() {
        let one = study(1);
        assert_eq!(
            study_actions(Some((&one, "c1")), false),
            [
                Details,
                SaveToDatabase,
                SaveCopy,
                Close,
                Remove,
                AddChapter,
                RenameChapter,
                DuplicateChapter,
            ]
        );
    }

    #[test]
    fn a_middle_chapter_moves_and_steps_both_ways() {
        let three = study(3);
        let actions = study_actions(Some((&three, "c2")), false);
        for action in [
            MoveChapterUp,
            MoveChapterDown,
            RemoveChapter,
            PreviousChapter,
            NextChapter,
        ] {
            assert!(actions.contains(&action), "{action:?}");
        }
        assert!(!actions.contains(&RemoveCloudChapter));
    }

    #[test]
    fn the_first_and_last_chapters_move_only_inwards() {
        let three = study(3);
        let first = study_actions(Some((&three, "c1")), false);
        assert!(first.contains(&MoveChapterDown) && first.contains(&NextChapter));
        assert!(!first.contains(&MoveChapterUp) && !first.contains(&PreviousChapter));
        let last = study_actions(Some((&three, "c3")), false);
        assert!(last.contains(&MoveChapterUp) && last.contains(&PreviousChapter));
        assert!(!last.contains(&MoveChapterDown) && !last.contains(&NextChapter));
    }

    #[test]
    fn a_full_study_takes_no_more_chapters() {
        let full = study(MAX_CHAPTERS);
        let actions = study_actions(Some((&full, "c1")), false);
        assert!(!actions.contains(&AddChapter));
        assert!(!actions.contains(&DuplicateChapter));
        let room = study(MAX_CHAPTERS - 1);
        assert!(study_actions(Some((&room, "c1")), false).contains(&AddChapter));
    }

    #[test]
    fn a_game_from_a_database_is_saved_back_first_and_can_be_saved_anew() {
        let two = study(2);
        let actions = study_actions(Some((&two, "c1")), true);
        assert_eq!(actions[1], SaveChanges);
        assert!(actions.contains(&SaveToDatabase));
    }

    #[test]
    fn a_lichess_chapter_is_deleted_there_only_while_the_chapters_stand_as_downloaded() {
        let mut copy = study(2);
        copy.cloud = Some(cloud(false));
        assert!(study_actions(Some((&copy, "c1")), false).contains(&RemoveCloudChapter));
        copy.cloud = Some(cloud(true));
        assert!(!study_actions(Some((&copy, "c1")), false).contains(&RemoveCloudChapter));
        // Its last chapter stays.
        let mut single = study(1);
        single.cloud = Some(cloud(false));
        assert!(!study_actions(Some((&single, "c1")), false).contains(&RemoveCloudChapter));
    }

    #[test]
    fn a_chapter_the_study_does_not_have_has_no_neighbours() {
        let three = study(3);
        assert_eq!(neighbours(&three, "gone"), (None, None));
        assert_eq!(
            neighbours(&three, "c2"),
            (Some("c1".to_string()), Some("c3".to_string()))
        );
        let actions = study_actions(Some((&three, "gone")), false);
        assert!(!actions.contains(&MoveChapterUp) && !actions.contains(&NextChapter));
    }
}
