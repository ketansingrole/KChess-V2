//! The analysis board drawn: the board with its bars, the move list, the engine and tools
//! beside it, and the controls under it.

use super::position::{game_over, result_of};
use super::*;
use crate::prefs::ViewPreference;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui_nav::link::{Link, follow};

impl AnalysisPage {
    /// The tool under the engine, one at a time.
    fn render_tabs(&self, tool: Tool, palette: &Palette) -> impl IntoElement {
        let tabs = [
            (Tool::Moves, text::analysis::MOVES, icon("list-tree")),
            (Tool::Review, text::NAV_REVIEW, icon("chart-line")),
            (
                Tool::Explorer,
                text::analysis::EXPLORER,
                icon("book-database"),
            ),
        ];
        h_flex()
            .flex_none()
            .gap(space::XS)
            .p(space::XXS)
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border)
            .bg(palette.bg)
            .children(tabs.into_iter().map(|(choice, label, glyph)| {
                let chosen = choice == tool;
                h_flex()
                    .id(label.text())
                    .test_support()
                    .role(Role::Tab)
                    .keyboard_focus(palette.primary)
                    .aria_label(label)
                    .aria_selected(chosen)
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap(space::S)
                    .px(space::S)
                    .py(space::XS)
                    .rounded(radii::BOX)
                    .text_size(font::BODY)
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .when(chosen, |tab| {
                        tab.bg(palette.accented).text_color(palette.highlighted)
                    })
                    .when(!chosen, |tab| {
                        tab.text_color(palette.text_muted)
                            .pressable_text(palette.highlighted)
                    })
                    .on_click(move |_, window, cx| {
                        crate::prefs::set(
                            cx,
                            ViewPreference::AnalysisTool(Some(choice.key().into())),
                        );
                        window.refresh();
                    })
                    .child(glyph.size(icon_size::MEDIUM).flex_none())
                    .child(div().min_w_0().truncate().child(label))
            }))
    }

    fn render_moves(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        if self.root.children.is_empty() {
            return div()
                .px(space::L)
                .py(space::XXXL)
                .child(widgets::empty_state(
                    icon("list-tree"),
                    text::analysis::NO_MOVES_YET,
                    text::analysis::MAKE_A_MOVE_ON_THE_BOARD,
                    palette,
                ))
                .into_any_element();
        }
        let view = TreeView {
            current: &self.path,
            page: cx.entity().downgrade(),
            palette: *palette,
            marks: self.review_marks(cx),
            novelty: self.novelty_mark(),
            mainline: self.mainline_paths(),
            reveal: self.reveal_move.clone(),
            scroll: self.moves_scroll.clone(),
            figurine: crate::notation::figurine(cx),
        };
        v_flex()
            // The opening's line is kept, blank at the start or out of book, and one line high:
            // shown only once named, it pushed the moves under the pointer down a line as you
            // stepped off the start and up again as you went back.
            .when(self.names_openings(cx), |list| {
                let opening = self.opening(cx);
                list.child(
                    div()
                        .id("analysis-opening")
                        .test_support()
                        .px(space::S)
                        .py(space::XS)
                        .border_b_1()
                        .border_color(palette.border)
                        .text_size(font::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .truncate()
                        .map(|line| match opening {
                            Some(opening) => line.aria_label(opening.clone()).child(opening),
                            // A blank keeps the line as high as a named one.
                            None => line.child("\u{a0}"),
                        }),
                )
            })
            .child(view.sheet(&self.root))
            .into_any_element()
    }

    /// Whether the move list names openings: in standard chess, while Settings show their names.
    fn names_openings(&self, cx: &App) -> bool {
        crate::settings::frontend(cx).show_opening_name && self.root.variant() == Variant::Standard
    }

    /// The opening the moves up to the one shown reached, as the game pages name it.
    fn opening(&self, cx: &App) -> Option<String> {
        if !self.names_openings(cx) {
            return None;
        }
        let moves = moves_of(&self.path);
        let opening = kchess_domain::training::openings::opening_at(
            "standard",
            &self.root.fen,
            &moves,
            moves.len() as f64,
        )?;
        Some(format!("{} {}", opening.eco, opening.name))
    }

    fn steps(at_start: bool, at_end: bool, cx: &mut Context<Self>) -> [Button; 4] {
        [
            step(
                "analysis-start",
                "skip-back",
                text::analysis::GO_TO_START,
                at_start,
            )
            .on_click(cx.listener(|this, _, _, cx| this.go_to_start(cx))),
            step(
                "analysis-back",
                "chevron-left",
                text::analysis::PREVIOUS_MOVE,
                at_start,
            )
            .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            step(
                "analysis-forward",
                "chevron-right",
                text::analysis::NEXT_MOVE,
                at_end,
            )
            .on_click(cx.listener(|this, _, _, cx| this.forward(cx))),
            step(
                "analysis-end",
                "skip-forward",
                text::analysis::GO_TO_END_OF_LINE,
                at_end,
            )
            .on_click(cx.listener(|this, _, _, cx| this.go_to_end(cx))),
        ]
    }

    /// First, previous, next and last move, flip, import, and the rest in a menu.
    fn render_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let at_start = self.path.is_empty();
        let (can_undo, can_redo) = (self.can_undo(), self.can_redo());
        let at_end = self.node().children.is_empty();
        let on_variation = !self.path.is_empty() && !self.root.on_mainline(&self.path);
        let over = game_over(self.position().as_ref()).is_some();
        let searchable = self.standard_rules()
            && !cx
                .global::<crate::game_db::GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .is_empty();
        let assisted = Self::assistance_allowed(cx);
        let standard = self.standard_rules();
        let practisable = self.can_practise_computer(cx);
        let page = cx.entity().downgrade();
        let state = MenuState {
            at_start,
            can_undo,
            can_redo,
            on_variation,
            over,
            searchable,
            assisted,
            standard,
            practisable,
        };
        h_flex()
            .flex_none()
            .justify_center()
            .gap(space::XS)
            .children(Self::steps(at_start, at_end, cx))
            .child(
                Button::new("analysis-flip")
                    .ghost()
                    .small()
                    .icon(icon("arrow-up-down"))
                    .tooltip(kchess_ui_board::flip_label(cx))
                    .accessibility_label(text::FLIP_BOARD)
                    .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
            )
            .child(crate::export::export_menu(
                "analysis-export",
                &self.exporter,
                self.game_export(),
                Anchor::BottomRight,
                false,
                cx,
            ))
            .child(
                Button::new("analysis-import")
                    .ghost()
                    .small()
                    .icon(icon("import"))
                    .tooltip(text::analysis::IMPORT_A_PGN_OR_FEN)
                    .accessibility_label(text::analysis::IMPORT)
                    .on_click(cx.listener(|this, _, window, cx| this.open_import(window, cx))),
            )
            .child(
                Button::new("analysis-more")
                    .ghost()
                    .small()
                    .icon(icon("ellipsis"))
                    .accessibility_label(text::analysis::MORE_ANALYSIS_ACTIONS)
                    .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                        let menu = edit_items(menu, &page, state);
                        leave_items(menu, &page, state)
                    }),
            )
    }
}

fn step(id: &'static str, glyph: &'static str, label: text::Message, disabled: bool) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(match glyph {
            "skip-back" => icon("skip-back"),
            "chevron-left" => icon("chevron-left"),
            "chevron-right" => icon("chevron-right"),
            _ => icon("skip-forward"),
        })
        .tooltip(label)
        .accessibility_label(label)
        .disabled(disabled)
}

/// What the analysis menu offers at the current move.
#[derive(Clone, Copy)]
struct MenuState {
    at_start: bool,
    can_undo: bool,
    can_redo: bool,
    on_variation: bool,
    /// A finished game cannot be played on from its last position.
    over: bool,
    /// Game databases hold ordinary chess; their items show once there is one.
    searchable: bool,
    /// Withheld during a live game, as the explorer is.
    assisted: bool,
    standard: bool,
    practisable: bool,
}

/// The analysis menu's editing items: undo, copying, importing and the line's moves.
fn edit_items(menu: PopupMenu, page: &WeakEntity<AnalysisPage>, state: MenuState) -> PopupMenu {
    menu.item(
        PopupMenuItem::new(text::analysis::UNDO)
            .icon(icon("undo-2"))
            .disabled(!state.can_undo)
            .on_click(page_action(page, |page, window, cx| page.undo(window, cx))),
    )
    .item(
        PopupMenuItem::new(text::analysis::REDO)
            .icon(icon("redo-2"))
            .disabled(!state.can_redo)
            .on_click(page_action(page, |page, window, cx| page.redo(window, cx))),
    )
    .separator()
    .item(
        PopupMenuItem::new(text::analysis::COPY_FEN)
            .icon(icon("copy"))
            .on_click(page_action(page, |page, window, cx| {
                page.copy_fen(window, cx)
            })),
    )
    .item(
        PopupMenuItem::new(text::analysis::COPY_PGN)
            .icon(icon("file-text"))
            .on_click(page_action(page, |page, window, cx| {
                page.copy_pgn(window, cx)
            })),
    )
    .item(
        PopupMenuItem::new(text::analysis::COPY_LINE)
            .icon(icon("list-tree"))
            .disabled(state.at_start)
            .on_click(page_action(page, |page, window, cx| {
                let path = page.path.clone();
                page.copy_line(&path, window, cx)
            })),
    )
    .item(
        PopupMenuItem::new(text::analysis::IMPORT_A_POSITION_OR_GAME_2)
            .icon(icon("import"))
            .on_click(page_action(page, |page, window, cx| {
                page.open_import(window, cx)
            })),
    )
    .separator()
    .item(
        PopupMenuItem::new(text::analysis::MAKE_MAIN_LINE)
            .icon(icon("upload"))
            .disabled(!state.on_variation)
            .on_click(page_action(page, |page, _, cx| page.promote(cx))),
    )
    .item(
        PopupMenuItem::new(text::analysis::PROMOTE_VARIATION)
            .icon(icon("chevron-up"))
            .disabled(!state.on_variation)
            .on_click(page_action(page, |page, _, cx| page.promote_one_level(cx))),
    )
    .item(
        PopupMenuItem::new(text::analysis::DELETE_FROM_HERE)
            .icon(icon("scissors"))
            .disabled(state.at_start)
            .on_click(page_action(page, |page, window, cx| {
                page.delete_from_here(window, cx)
            })),
    )
}

/// The analysis menu's items that take the position elsewhere, or start afresh.
fn leave_items(menu: PopupMenu, page: &WeakEntity<AnalysisPage>, state: MenuState) -> PopupMenu {
    menu.separator()
        .item(
            PopupMenuItem::new(text::analysis::EDIT_THIS_POSITION)
                .icon(icon("pencil-ruler"))
                .on_click(leave_page(page, |setup, orientation, window, cx| {
                    follow(Link::EditPosition { setup, orientation }, window, cx)
                })),
        )
        .when(state.searchable, |menu| {
            menu.item(
                PopupMenuItem::new(text::analysis::GAMES_WITH_THIS_POSITION)
                    .icon(icon("database"))
                    .on_click(play_from(page, |setup, window, cx| {
                        follow(Link::GamesAt(setup.fen), window, cx)
                    })),
            )
        })
        .when(state.searchable && state.assisted, |menu| {
            menu.item(
                PopupMenuItem::new(text::analysis::OPENING_REPORT)
                    .icon(icon("book-marked"))
                    .on_click(page_action(page, |page, window, cx| {
                        page.open_opening_report(window, cx)
                    })),
            )
        })
        .when(state.standard, |menu| {
            menu.item(
                PopupMenuItem::new(text::analysis::PRACTICE_WITH_THE_COMPUTER)
                    .icon(icon("bot"))
                    .disabled(!state.practisable)
                    .on_click(page_action(page, |page, _, cx| {
                        page.start_computer_practice(cx)
                    })),
            )
        })
        .item(
            PopupMenuItem::new(text::analysis::PLAY_STOCKFISH_FROM_HERE)
                .icon(icon("cpu"))
                .disabled(state.over)
                .on_click(play_from(page, |setup, window, cx| {
                    follow(Link::PlayComputerFrom(setup), window, cx)
                })),
        )
        .item(
            PopupMenuItem::new(text::analysis::PLAY_A_FRIEND_FROM_HERE)
                .icon(icon("users"))
                .disabled(state.over)
                .on_click(play_from(page, |setup, window, cx| {
                    follow(Link::PlayFriendFrom(setup), window, cx)
                })),
        )
        .separator()
        .item(
            PopupMenuItem::new(text::analysis::NEW_ANALYSIS)
                .icon(icon("rotate-ccw"))
                .on_click(page_action(page, |page, _, cx| page.load(None, cx))),
        )
}

/// A menu item's handler that runs `run` on the page.
fn page_action(
    page: &WeakEntity<AnalysisPage>,
    run: fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let page = page.clone();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        page.update(cx, |page, cx| run(page, window, cx)).ok();
    }
}

// Leaving for another page takes the position and orientation first: the
// switch stops this page's engine, which must not happen inside an update
// of this page.
fn leave_page(
    page: &WeakEntity<AnalysisPage>,
    run: fn(Setup, Color, &mut Window, &mut App),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let page = page.clone();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        let Some(page) = page.upgrade() else { return };
        let (setup, orientation) = {
            let page = page.read(cx);
            (page.play_setup(), page.orientation)
        };
        run(setup, orientation, window, cx);
    }
}

/// The same, with the position's setup: its variant and FEN.
fn play_from(
    page: &WeakEntity<AnalysisPage>,
    run: fn(Setup, &mut Window, &mut App),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let page = page.clone();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        let Some(page) = page.upgrade() else { return };
        let setup = page.read(cx).play_setup();
        run(setup, window, cx);
    }
}

impl AnalysisPage {
    /// The move list, with the selected move's comment under it.
    fn render_moves_tool(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        // Never shorter than its list's minimum (`.moves-tool { min-height: auto }`).
        v_flex()
            .flex_1()
            .gap(space::S)
            .child(
                div()
                    .id("analysis-moves")
                    .flex_1()
                    // Under the board the list has a height of its own.
                    .min_h(if self.layout.is_stacked() {
                        px(240.)
                    } else {
                        px(96.)
                    })
                    .overflow_y_scroll()
                    .track_scroll(&self.moves_scroll)
                    .border_1()
                    .border_color(palette.border)
                    .rounded(radii::BOX)
                    .bg(palette.bg)
                    // Away from any move, the list's menu copies the game.
                    .context_menu({
                        let page = cx.entity().downgrade();
                        move |menu, _, _| {
                            let page = page.clone();
                            menu.item(
                                PopupMenuItem::new(text::analysis::COPY_PGN)
                                    .icon(icon("file-text"))
                                    .on_click(move |_, window, cx| {
                                        page.update(cx, |page, cx| {
                                            let pgn = page.root.pgn_text();
                                            page.copy(pgn, "PGN", window, cx)
                                        })
                                        .ok();
                                    }),
                            )
                        }
                    })
                    .child(self.render_moves(cx, palette)),
            )
            .child(self.render_notes(cx, palette))
            .into_any_element()
    }

    /// The game's review, or why there is none to show.
    fn render_review_tool(
        &self,
        pause: Option<Pause>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = if let Some(pause) = pause {
            paused_note(pause, palette)
        } else if self.root.children.is_empty() {
            div()
                .px(space::L)
                .py(space::XXXL)
                .child(widgets::empty_state(
                    icon("chart-line"),
                    text::analysis::NOTHING_TO_REVIEW_YET,
                    text::analysis::MAKE_SOME_MOVES_OR_IMPORT_A,
                    palette,
                ))
                .into_any_element()
        } else {
            self.render_review(cx, palette)
        };
        div()
            .id("analysis-review")
            .flex_1()
            .min_h(px(96.))
            .overflow_y_scroll()
            .child(body)
            .into_any_element()
    }

    /// The opening explorer at the current position, unless practice or a live game's pause
    /// hides it.
    fn render_explorer_tool(
        &mut self,
        pause: Option<Pause>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let note = if self.hides_engine() {
            Some(
                div()
                    .flex_1()
                    .px(space::S)
                    .py(space::XXL)
                    .text_size(font::BODY)
                    .text_center()
                    .text_color(palette.text_muted)
                    .child(if self.computer.is_some() {
                        text::analysis::HIDDEN_WHILE_YOU_PRACTISE
                    } else {
                        text::analysis::SHOWN_ONCE_YOU_FIND_THE_MOVE
                    })
                    .into_any_element(),
            )
        } else {
            pause.map(|pause| paused_note(pause, palette))
        };
        match note {
            Some(note) => note,
            None => {
                let (fen, opened) = (self.node().fen.clone(), !self.explorer_open);
                let variant = self.root.variant();
                // gpui-lints: allow(update_in_render) shown only while the tool, a live game's pause and practice allow, which other views change; `show` returns at once on the position it has
                self.explorer.update(cx, |explorer, cx| {
                    explorer.show(variant, &fen, None, opened, cx)
                });
                div()
                    .id("analysis-explorer")
                    .flex_1()
                    .min_h(px(96.))
                    .overflow_y_scroll()
                    .child(self.explorer.clone())
                    .into_any_element()
            }
        }
    }

    /// The tools beside (or under) the board: the engine or practice, the tabs and the tool
    /// shown, and the controls. Beside the board it is the page's `Part`, so a board animation
    /// or the move box redrawing reuses it.
    pub(super) fn render_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let tool = Tool::of(
            &crate::prefs::get(cx)
                .analysis_tool
                .clone()
                .unwrap_or_else(|| "moves".into()),
        );
        let pause = Self::pause(cx);
        let board_size = self.board_size(window);
        let tool_body: AnyElement = match tool {
            Tool::Moves => self.render_moves_tool(&palette, cx),
            Tool::Review => self.render_review_tool(pause, &palette, cx),
            Tool::Explorer => self.render_explorer_tool(pause, &palette, cx),
        };
        // gpui-lints: allow(assign_in_render) whether the explorer was drawn last frame: `show` above looks it up afresh once opened
        self.explorer_open = tool == Tool::Explorer;
        // A click in the panel gives the keys back to the board, before a text field in it
        // (a comment, the explorer's player) takes them for itself.
        widgets::side_panel(&palette)
            // A short window scrolls the panel rather than let the move list cover the controls.
            .id("analysis-panel")
            .overflow_y_scroll()
            .takes_keys(&self.focus)
            .h(self.layout.fixed(self.panel_height(board_size)))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .when(self.computer.is_some(), |panel| {
                panel.child(self.render_computer_practice(cx, &palette))
            })
            .when(self.practice.is_some() && self.assisted, |panel| {
                panel.child(self.render_practice(cx, &palette))
            })
            .when(
                (self.practice.is_none() || !self.assisted) && self.computer.is_none(),
                |panel| panel.child(self.render_engine(cx, &palette)),
            )
            .child(self.render_tabs(tool, &palette))
            .child(tool_body)
            .child(self.render_controls(cx))
            .into_any_element()
    }

    /// The panel's height beside a board of `board_size`: the board and the move box under it.
    /// The panel beside the board runs from the board's top to the move box's bottom: the row
    /// of material above the board is the board's alone.
    fn panel_height(&self, board_size: Pixels) -> Pixels {
        board_size + px(36.) + widgets::STACK_GAP
    }

    /// The board's size in the page, the eval bar beside it and the study bar above.
    fn board_size(&self, window: &Window) -> Pixels {
        self.layout.board_size_around(
            EVAL_BAR + EVAL_GAP,
            STUDY_BAR,
            MATERIAL_ROW + widgets::STACK_GAP * 2. + px(36.),
            window,
        )
    }
}

impl AnalysisPage {
    /// The voice button beside the move box, and the line of what it heard.
    fn voice_bar(&self, cx: &Context<Self>) -> (AnyElement, Option<AnyElement>) {
        board_bar(
            &self.voice,
            cx.entity().downgrade(),
            Access {
                write: |this: &mut Self| &mut this.voice,
                play: |this: &mut Self, uci, _, cx| {
                    this.play(uci, cx);
                },
            },
            BoardBar {
                id: "analysis-voice",
                hint: text::analysis::SAY_A_MOVE_LIKE_KNIGHT_F.as_str(),
                active: true,
                listening: true,
                grammar: kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Analysis)
                    .to_vec(),
            },
            cx,
        )
    }

    /// Under the board: the side's won material, the move box and voice, and any problem
    /// saving the analysis.
    fn render_move_box(
        &self,
        entry: Div,
        (voice, voice_line): (AnyElement, Option<AnyElement>),
        material: Option<AnyElement>,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        v_flex()
            .pl(EVAL_BAR + EVAL_GAP)
            .gap(space::XS)
            .child(
                h_flex()
                    .h(px(36.))
                    .gap(space::M)
                    .children(material)
                    .child(widgets::move_row(entry, voice)),
            )
            .children(voice_line)
            .children(self.move_box.message(palette))
            .children(
                self.saver
                    .problems(cx)
                    .into_iter()
                    .enumerate()
                    .map(|(ix, error)| {
                        div()
                            .id(("analysis-problem", ix))
                            .test_support()
                            .aria_label(error.clone())
                            .text_size(font::SMALL)
                            .text_color(palette.error)
                            .child(error)
                    }),
            )
    }
}

impl Render for AnalysisPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let allowed = Self::assistance_allowed(cx);
        let using_cloud = self.using_cloud(cx);
        let show_bar = allowed && (Self::engine_on(cx) || using_cloud) && !self.hides_engine();
        let bar_line = self.bar_line(cx);
        let position = self.position();
        let result = position
            .as_ref()
            .filter(|position| game_over(Some(position)).is_some())
            .map(result_of);
        // The column always keeps the eval bar's width beside the board.
        // The column holds the board and the move box under it.
        let board_size = self.board_size(window);
        let entry = widgets::move_entry(&self.move_box.input, true, &palette);
        let (voice, voice_line) = self.voice_bar(cx);
        // A Crazyhouse game's pockets: the far side's above the board, the near side's below.
        let pocket = |color: Color| {
            crate::board::pocket(&self.board, color, cx)
                .map(|pocket| div().pl(EVAL_BAR + EVAL_GAP).child(pocket))
        };
        let (top_pocket, bottom_pocket) = (pocket(!self.orientation), pocket(self.orientation));
        // What each side has won, as in a game: the far side's above the board, the near
        // side's beside the move box. The row above keeps its place, so the board holds still.
        let fen = self.node().fen.clone();
        let piece_set = crate::settings::frontend(cx).piece_set.clone();
        let material = |color: Color, id: &'static str| {
            widgets::material(&fen, color == Color::White, &piece_set, &palette)
                .map(|won| div().id(id).test_support().child(won))
        };
        let board_column = v_flex()
            .w(board_size + EVAL_BAR + EVAL_GAP)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(
                h_flex()
                    .h(MATERIAL_ROW)
                    .pl(EVAL_BAR + EVAL_GAP)
                    .children(material(!self.orientation, "analysis-material-far")),
            )
            .children(top_pocket)
            .child(
                h_flex()
                    .items_stretch()
                    .gap(EVAL_GAP)
                    .when(show_bar, |row| {
                        // The bar ends where the squares end, above any outside coordinates.
                        row.child(div().pb(crate::board::outside_gutter(cx)).child(
                            crate::engine_view::eval_bar(
                                bar_line.as_ref(),
                                self.orientation,
                                result,
                            ),
                        ))
                    })
                    // The bar's place and the gap after it, so the board holds still as the
                    // engine turns on and off.
                    .when(!show_bar, |row| row.pl(EVAL_BAR + EVAL_GAP))
                    .child(
                        crate::game::surface::wheel(div().id("analysis-board").test_support(), cx)
                            .w(board_size)
                            // The board takes the keys back from the move box, as a click
                            // outside a text field does in the browser.
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)),
                            )
                            .child(crate::board::resizable(&self.board)),
                    ),
            )
            .children(bottom_pocket)
            .child(
                self.render_move_box(
                    entry,
                    (voice, voice_line),
                    material(self.orientation, "analysis-material-near")
                        .map(IntoElement::into_any_element),
                    &palette,
                    cx,
                ),
            );
        let panel = if self.layout.is_stacked() {
            self.render_panel(window, cx)
        } else {
            let mut style = panel_style(self.panel_height(board_size), PANEL_MAX);
            style.margin.top = Some((MATERIAL_ROW + widgets::STACK_GAP).into());
            self.panel.clone().cached(style).into_any_element()
        };
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            // A text field takes these for its own text first.
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.redo(window, cx)))
            .child(self.layout.render_under(
                "analysis",
                self.study_bar.clone(),
                board_column,
                panel,
                window,
                cx,
            ))
    }
}
