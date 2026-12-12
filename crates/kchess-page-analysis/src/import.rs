//! Importing onto the analysis board: pasted or dropped PGN and FEN, files, and Lichess games
//! and studies fetched by link.

use super::Opening;
use super::*;
use crate::game::played::GameOrigin;
use kchess_contracts::calls;
use kchess_contracts::check::{GameId, LichessId, StudyId};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

impl AnalysisPage {
    #[doc(hidden)]
    pub fn open_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.import_error = None;
        self.import
            .update(cx, |text, cx| text.set_value("", window, cx));
        let page = cx.entity().downgrade();
        let import = self.import.clone();
        crate::widgets::open_dialog(window, cx, move |dialog, _, cx| {
            let (error, importing) = page.upgrade().map_or((None, false), |page| {
                let page = page.read(cx);
                (
                    page.import_error
                        .as_ref()
                        .map(|error| SharedString::from(text::said(error))),
                    page.importing.is_some(),
                )
            });
            let (run, text) = (page.clone(), import.clone());
            dialog
                .title(text::analysis::IMPORT_A_POSITION_OR_GAME)
                .w(DialogSize::Medium)
                .child(
                    v_flex()
                        .gap(space::M)
                        .child(
                            div()
                                .text_size(font::LARGE)
                                .text_color(cx.global::<Palette>().text_muted)
                                .child(text::analysis::PASTE_A_FEN_A_PGN_A),
                        )
                        .child(
                            Textarea::new(&import)
                                .aria_label(text::analysis::FEN_PGN_OR_LICHESS_LINK),
                        )
                        .child(crate::widgets::dialog_footer(
                            // Spoken when it appears: a link's fetch fails after Import was pressed.
                            error.map(|error| ("import-error", error)),
                            Some({
                                let page = run.clone();
                                Button::new("import-file")
                                    .ghost()
                                    .icon(icon("folder-open"))
                                    .label(text::analysis::OPEN_FILE)
                                    .on_click(move |_, window, cx| {
                                        page.update(cx, |page, cx| page.choose_file(window, cx))
                                            .ok();
                                    })
                                    .into_any_element()
                            }),
                            [
                                {
                                    let page = run.clone();
                                    Button::new("import-cancel")
                                        .ghost()
                                        .label(text::CANCEL)
                                        .on_click(move |_, window, cx| {
                                            // A link still being fetched is dropped with it.
                                            page.update(cx, |page, _| page.importing = None).ok();
                                            window.close_dialog(cx);
                                        })
                                        .into_any_element()
                                },
                                Button::new("import-run")
                                    .primary()
                                    .icon(icon("import"))
                                    .label(text::analysis::IMPORT)
                                    .loading(importing)
                                    .disabled(text.read(cx).value().trim().is_empty())
                                    .on_click(move |_, window, cx| {
                                        run.update(cx, |page, cx| page.run_import(window, cx)).ok();
                                    })
                                    .into_any_element(),
                            ],
                            cx.global::<Palette>(),
                        )),
                )
        });
    }

    /// Pick a PGN or FEN file and import it, as if its text were pasted; one that cannot be
    /// read says so under the field.
    pub(super) fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        kchess_ui_board::export::choose_game_file(
            window,
            cx,
            |this, text, window, cx| match text {
                Some(text) => {
                    this.import
                        .update(cx, |field, cx| field.set_value(text, window, cx));
                    this.run_import(window, cx);
                }
                None => {
                    this.import_error = Some(text::analysis::CHOOSE_A_PGN_OR_FEN_FILE.into());
                    window.refresh();
                }
            },
        );
    }

    /// Import `text` as the import dialog would, from a file dropped on the window: the dialog
    /// closes once the board has it, or stays open with the text and why it was refused.
    pub fn import_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_import(window, cx);
        self.import
            .update(cx, |field, cx| field.set_value(text, window, cx));
        self.run_import(window, cx);
    }

    /// A FEN starts a new analysis there; a Lichess game link fetches that game, a Chess.com
    /// one opens it from the synced games; otherwise the text is read as one PGN game.
    pub(super) fn run_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.import.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        // A Lichess game or study link is read as Paste and Quick Pick read it.
        match kchess_domain::pasted::classify(&text) {
            Some(kchess_domain::pasted::Pasted::Game(link)) => {
                return self.import_game(link, window, cx);
            }
            Some(kchess_domain::pasted::Pasted::StudyChapter { study, chapter }) => {
                return self.import_study(study, chapter, window, cx);
            }
            // Opened from the synced games, where a missing one is said with Sync.
            Some(kchess_domain::pasted::Pasted::ChesscomGame(id)) => {
                self.importing = None;
                window.close_dialog(cx);
                window.defer(cx, move |window, cx| crate::open_synced(&id, window, cx));
                return;
            }
            _ => {}
        }
        self.importing = None;
        if let Some(fen) =
            kchess_domain::editor::EditorSetup::from_fen(&text).map(|setup| setup.fen())
        {
            if let Some(problem) = crate::game::position_problem(&fen) {
                self.import_error = Some(problem);
                window.refresh();
                return;
            }
            self.load(Some(&fen), cx);
        } else if !crate::game::pgn_analysable(&text) {
            self.import_error = Some(UNPLAYABLE_VARIANT.into());
            window.refresh();
            return;
        } else if !self.load_pgn(&text, cx) {
            self.import_error = Some(text::analysis::USE_A_VALID_FEN_OR_ONE.into());
            window.refresh();
            return;
        } else if self.root.children.is_empty() {
            self.import_error = Some(text::analysis::NO_MOVES_COULD_BE_READ_FROM.into());
            window.refresh();
            return;
        }
        self.import_error = None;
        window.close_dialog(cx);
    }

    /// Fetch a Lichess game by its link and open it facing as linked, at the move linked.
    pub(super) fn import_game(
        &mut self,
        link: crate::game::GameLink,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let export = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::ExportGame {
                id: GameId::new(link.id.clone())?,
            })
        }));
        let pgn = async move {
            match export.await {
                Ok(pgn) => Ok(Some(pgn)),
                Err(cause) => Err(text::analysis::said::could_not_fetch_that_game_2("")
                    .with("cause", kchess_ui_app::loading::failed("analysis", &cause))),
            }
        };
        let opening = Opening {
            // A link without a move opens at the start, as Lichess does.
            ply: link.ply.unwrap_or(0),
            orientation: Some(link.orientation),
            origin: Some(GameOrigin::lichess(link.id)),
            review: false,
        };
        self.import_fetched(pgn, opening, window, cx);
    }

    /// Fetch a public Lichess study's chapter by its link and open it as the study shows it.
    pub(super) fn import_study(
        &mut self,
        study: String,
        chapter: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fetch = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::LichessStudyChapter {
                id: LichessId::new(study)?,
                chapter: StudyId::new(chapter)?,
            })
        }));
        let pgn = async move {
            match fetch.await {
                Ok(found) => Ok(Some(found.pgn)),
                Err(cause) => Err(text::analysis::said::could_not_fetch_that_study_2("")
                    .with("cause", kchess_ui_app::loading::failed("analysis", &cause))),
            }
        };
        self.import_fetched(pgn, Opening::default(), window, cx);
    }

    /// Open a game being fetched for the import (`None` when Lichess sent nothing readable).
    pub(super) fn import_fetched(
        &mut self,
        pgn: impl std::future::Future<Output = Result<Option<String>, Said>> + 'static,
        mut opening: Opening,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.import_turn += 1;
        let turn = self.import_turn;
        self.importing = Some(turn);
        self.import_error = None;
        window.refresh();
        cx.spawn_in(window, async move |this, cx| {
            let pgn = pgn.await;
            this.update_in(cx, |this, window, cx| {
                // Dismissed meanwhile (Cancel, Escape or a click outside): nobody waits for it.
                if this.importing != Some(turn) || !window.has_active_dialog(cx) {
                    this.importing = this.importing.filter(|pending| *pending != turn);
                    return;
                }
                this.importing = None;
                let unplayable = matches!(&pgn, Ok(Some(pgn)) if !crate::game::pgn_analysable(pgn));
                let opened = match pgn {
                    Ok(Some(pgn)) => {
                        opening.orientation = opening
                            .orientation
                            .or_else(|| crate::game::pgn_orientation(&pgn));
                        this.open_pgn(&pgn, opening, cx)
                    }
                    Ok(None) => false,
                    Err(message) => {
                        this.import_error = Some(message);
                        window.refresh();
                        return;
                    }
                };
                if opened {
                    this.import_error = None;
                    window.close_dialog(cx);
                } else {
                    this.import_error = Some(if unplayable {
                        UNPLAYABLE_VARIANT.into()
                    } else {
                        text::analysis::THAT_GAME_CANNOT_BE_OPENED_ON.into()
                    });
                    window.refresh();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// Why a game in another variant is not imported.
pub(super) const UNPLAYABLE_VARIANT: kchess_ui::text::Message =
    text::analysis::KCHESS_DOESNT_PLAY_THIS_VARIANT;
