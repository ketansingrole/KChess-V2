//! Keeping the board's game: as a study or a copy of one, in a game database or back in the
//! place it came from; renaming, closing and deleting the study, and its game details.

use gpui_kit::component::WindowExt as _;
use gpui_kit::*;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;

use super::StudyBar;
use super::details::GameDetails;
use crate::AnalysisPage;
use crate::game::played::DatabaseGame;
use crate::game_db::GameDbHandle;
use crate::name_dialog::NameDialog;
use kchess_contracts::types::{Study, StudyCommandFields};

impl StudyBar {
    pub(super) fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        let answer = library.read(cx).command(StudyCommandFields::Rename {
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
                    kchess_ui_app::notifications::error(
                        Some("Could not rename the study"),
                        cause,
                        window,
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks which database, then saves the board's game in it.
    pub(super) fn save_to_database(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let first = analysis
            .read(cx)
            .database_game()
            .map(|game| game.database.clone());
        let ask = kchess_ui_data::database_target::Ask {
            title: "Save to a database",
            choices: kchess_ui_data::database_target::targets(
                cx.global::<GameDbHandle>().0.read(cx).databases(cx),
                None,
            ),
            kind: "Database",
            first,
            name: "Saved games".to_string(),
            confirm: "Save".to_string(),
            glyph: "save",
        };
        kchess_ui_data::database_target::open(ask, window, cx, move |into, name, window, cx| {
            save_game(&analysis, into, name, None, window, cx)
        });
    }

    /// Saves the board's game in the place of the database game it was opened from.
    pub(super) fn save_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn save_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                                window.push_notice(
                                    Notice::success(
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

    pub(super) fn save_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
                    match saved {
                        Ok(_) => window.push_notice(
                            Notice::success(format!(
                                "Now editing “{copy}”. The original is unchanged."
                            ))
                            .title("Saved a copy"),
                            cx,
                        ),
                        Err(cause) => kchess_ui_app::notifications::error(None, cause, window, cx),
                    }
                })
                .ok();
            })
            .detach();
    }

    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(analysis) = self.analysis.upgrade() {
            analysis
                .update(cx, |analysis, cx| analysis.close_study(cx))
                .detach();
        }
    }

    /// Delete the open study; the board keeps its moves, and Undo brings the study back.
    pub(super) fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(analysis), Some((study, chapter))) = (self.analysis.upgrade(), self.open(cx))
        else {
            return;
        };
        let navigation = analysis.read(cx).navigation();
        let id = study.id;
        let library = Self::library(cx);
        let answer = library
            .read(cx)
            .command(StudyCommandFields::Remove { id: id.clone() });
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
                            kchess_ui_app::notifications::error(None, cause, window, cx);
                            return;
                        }
                    };
                    let Some(removed) = removed else {
                        return;
                    };
                    let name = removed.name.clone();
                    let (library, analysis) = (library.clone(), analysis.clone());
                    let (id, chapter) = (id.clone(), chapter.clone());
                    window.push_notice(
                        crate::widgets::action_notification(
                            Notice::new()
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

    pub(super) fn open_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(analysis) = self.analysis.upgrade() else {
            return;
        };
        let details = cx.new(|cx| GameDetails::new(analysis, window, cx));
        crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title("Game details")
                .w(DialogSize::Medium)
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
        .command(StudyCommandFields::Restore { study: removed });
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
                Err(cause) => kchess_ui_app::notifications::error(None, cause, window, cx),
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
            cx.update(|window, cx| match saved {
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
                    window.push_notice(
                        Notice::success(format!("Saved to {}", saved.database.name)),
                        cx,
                    );
                }
                Err(cause) => kchess_ui_app::notifications::error(
                    Some("Could not save the game"),
                    crate::loading::failure("game-db", &cause),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
}
