//! What the editor draws: the board between its spare rows, the voice bar, and the panel of the
//! position's settings with what to do with it.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Redo, Undo};
use gpui_kit::component::select::Select;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::icon;
use kchess_ui::theme::{Palette, radii, tint};
use kchess_ui::widgets::{self, KeyboardFocus as _, Pill, Pressable as _, Tone};
use kchess_ui_audio::voice::control::BarSpec;
use kchess_ui_board::board::{self, EditTool, PieceGhost, SparePiece, looks};
use kchess_ui_board::game::surface::TakesKeys as _;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN};
use shakmaty::{Color, Piece};

use crate::{Action, CASTLING, EditorPage, ROLES, SPARE_ROWS, VOICE_BAR};

impl EditorPage {
    /// A spare piece: chosen by a press, or dragged onto the board.
    fn render_spare_piece(
        &self,
        piece: Piece,
        set: &str,
        (across, cell): (Pixels, Pixels),
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (color, role) = (piece.color, piece.role);
        let selected = self.tool == EditTool::Place(piece);
        let image = SharedString::from(looks::piece_path(set, piece));
        let ghost = image.clone();
        let label = format!(
            "{} {}",
            if color == Color::White {
                "White"
            } else {
                "Black"
            },
            kchess_domain::material::name(role)
        );
        div()
            .id(SharedString::from(format!("spare-{color:?}-{role:?}")))
            .test_support()
            .role(gpui_kit::Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(label.clone())
            .aria_selected(selected)
            .flex_1()
            .h(cell)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radii::BOX)
            .cursor_pointer()
            .map(|spare| chosen(spare, selected, palette))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            // Pressing a spare piece chooses it, and dragging it puts a new one on the board.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| this.choose_tool(EditTool::Place(piece), cx)),
            )
            // Enter or Space on the focused piece chooses it too.
            .on_click(
                cx.listener(move |this, _, _, cx| this.choose_tool(EditTool::Place(piece), cx)),
            )
            .on_drag(SparePiece(piece), move |_, _, _, cx| {
                cx.new(|_| PieceGhost {
                    image: ghost.clone(),
                })
            })
            .child(
                // A stable light square keeps both piece colors legible in every theme.
                // 86% of the cell, the piece contained in it.
                h_flex()
                    .w(across * 0.86)
                    .h(cell * 0.86)
                    .justify_center()
                    .rounded(radii::BOX)
                    .bg(rgb(0xf0d9b5))
                    .child(img(image).size(cell * 0.86)),
            )
            .into_any_element()
    }

    /// A spare row: the move tool, the six pieces of one side, and the bin.
    fn render_spares(
        &self,
        color: Color,
        set: &str,
        width: Pixels,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement {
        // Eight cells across the row (4px padding and gaps, a 1px border), square up to
        // 56px tall.
        let across = (width - px(10.) - px(4.) * 7.) / 8.;
        let cell = across.min(SPARE_ROWS);
        let tool_button = |id: &'static str,
                           tool: EditTool,
                           glyph: gpui_kit::component::Icon,
                           label: &'static str,
                           cx: &mut Context<Self>| {
            let selected = self.tool == tool;
            div()
                .id(SharedString::from(format!("{id}-{color:?}")))
                .test_support()
                .role(gpui_kit::Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(label)
                .aria_selected(selected)
                .flex_1()
                .h(cell)
                .flex()
                .items_center()
                .justify_center()
                .rounded(radii::BOX)
                .text_color(if selected {
                    palette.text
                } else {
                    palette.text_muted
                })
                .cursor_pointer()
                .map(|spare| chosen(spare, selected, palette))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
                })
                .on_click(cx.listener(move |this, _, _, cx| this.choose_tool(tool, cx)))
                .child(glyph.size(px(20.)))
        };
        let pieces = ROLES.map(|role| {
            self.render_spare_piece(Piece { color, role }, set, (across, cell), palette, cx)
        });
        h_flex()
            .gap(px(4.))
            .p(px(4.))
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border)
            .bg(palette.elevated)
            .child(tool_button(
                "move-pieces",
                EditTool::Pointer,
                icon("mouse-pointer-2"),
                "Move pieces",
                cx,
            ))
            .children(pieces)
            .child(tool_button(
                "remove-pieces",
                EditTool::Trash,
                icon("trash-2"),
                "Remove pieces",
                cx,
            ))
    }

    /// The board between the spare rows of its two sides, and the voice bar.
    fn render_board_column(
        &self,
        board_size: Pixels,
        set: &str,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (top, bottom) = if self.orientation == Color::White {
            (Color::Black, Color::White)
        } else {
            (Color::White, Color::Black)
        };
        v_flex()
            .w(board_size)
            .flex_none()
            .gap(px(8.))
            .child(self.render_spares(top, set, board_size, cx, palette))
            .child(board::resizable(&self.board))
            .child(self.render_spares(bottom, set, board_size, cx, palette))
            // Voice sits at the end of its row.
            .child(
                // At the row's start, as the trainers place it: the line that appears once
                // voice is on grows away from the button, where at the end it pushed the button
                // across the row.
                h_flex().child(
                    self.voice.bar(
                        cx.entity().downgrade(),
                        |this: &mut Self| &mut this.voice,
                        BarSpec {
                            id: "editor-voice",
                            hint: "Say “white knight F three”, “remove E four” or “clear board”",
                            active: true,
                            grammar: kchess_domain::voice::grammar(
                                kchess_domain::voice::Grammar::Editor,
                            )
                            .to_vec(),
                        },
                        cx,
                    ),
                ),
            )
    }

    /// The side to move.
    fn render_turn(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        let turn = self.setup.turn;
        v_flex()
            .gap(px(8.))
            .child(field_label("Side to move", palette))
            .child(widgets::pills(
                "editor-turn",
                ["White", "Black"]
                    .into_iter()
                    .map(|text| Pill {
                        icon: None,
                        label: text.into(),
                        badge: None,
                        disabled: false,
                    })
                    .collect(),
                usize::from(turn == Color::Black),
                {
                    let page = cx.entity().downgrade();
                    move |index, _, cx| {
                        let turn = if index == 1 {
                            Color::Black
                        } else {
                            Color::White
                        };
                        page.update(cx, |page, cx| page.set_turn(turn, cx)).ok();
                    }
                },
                false,
                palette,
            ))
    }

    /// The castling rights, each allowed only where the king and rook stand for it.
    fn render_castling(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        let available = kchess_domain::editor::castling_available(&self.setup.board);
        let castling = CASTLING.map(|(key, text)| {
            let allowed = available.has(key);
            Checkbox::new(SharedString::from(format!("castling-{key}")))
                .label(text)
                .min_h(px(24.))
                .items_center()
                .checked(self.setup.castling.has(key) && allowed)
                .disabled(!allowed)
                .when(!allowed, |checkbox| {
                    checkbox.tooltip("Needs the king on its back rank and a rook on that side")
                })
                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                    this.setup.castling.set(key, *checked);
                    this.changed(cx);
                }))
                .into_any_element()
        });
        let [k, q, bk, bq] = castling;
        v_flex()
            .gap(px(8.))
            .child(field_label("Castling", palette))
            .child(
                v_flex()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .child(
                        h_flex()
                            .gap(px(12.))
                            .child(div().flex_1().child(k))
                            .child(div().flex_1().child(q)),
                    )
                    .child(
                        h_flex()
                            .gap(px(12.))
                            .child(div().flex_1().child(bk))
                            .child(div().flex_1().child(bq)),
                    ),
            )
    }

    /// The position as FEN, to edit or copy, and what is wrong with what was typed.
    fn render_fen_box(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        v_flex()
            .gap(px(8.))
            .child(field_label("FEN", palette))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div().flex_1().min_w_0().child(
                            // 12px monospace, set on the input, whose size
                            // would otherwise make it 14px.
                            Input::new(&self.fen_input)
                                .small()
                                .text_size(px(12.))
                                .font_family("Menlo")
                                .aria_label("FEN"),
                        ),
                    )
                    .child(
                        Button::new("copy-fen")
                            .outline()
                            .small()
                            .icon(icon("copy"))
                            .tooltip("Copy FEN")
                            .accessibility_label("Copy FEN")
                            .on_click(cx.listener(|this, _, window, cx| this.copy_fen(window, cx))),
                    ),
            )
            .children(self.fen_error.clone().map(|error| {
                div()
                    .text_size(px(12.))
                    .text_color(palette.error)
                    .child(error)
            }))
    }

    /// What to do with the position: analyse it, or play it.
    fn render_panel_actions(&self, blocked: bool, palette: &Palette, cx: &Context<Self>) -> Div {
        v_flex()
            .flex_none()
            .pt(px(14.))
            .border_t_1()
            .border_color(palette.border)
            .gap(px(8.))
            .child(
                Button::new("analyse-position")
                    .primary()
                    .w_full()
                    .icon(icon("microscope"))
                    .label("Analyse this position")
                    .disabled(blocked)
                    .on_click(cx.listener(|this, _, window, cx| this.analyse(window, cx))),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        Button::new("play-stockfish")
                            .outline()
                            .flex_1()
                            .icon(icon("cpu"))
                            .label("Play Stockfish")
                            .disabled(blocked)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.act(Action::PlayStockfish, window, cx)
                            })),
                    )
                    .child(
                        Button::new("play-friend")
                            .outline()
                            .flex_1()
                            .icon(icon("users"))
                            .label("Play a friend here")
                            .disabled(blocked)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.act(Action::PlayFriend, window, cx)
                            })),
                    ),
            )
    }

    /// Setting the board to a known position, and flipping it.
    fn render_board_tools(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                div().flex_1().min_w(px(160.)).child(
                    Select::new(&self.preset_select)
                        .placeholder("Set the board")
                        .search_placeholder("Search positions")
                        .menu_max_h(px(360.))
                        .accessibility_label("Set the board"),
                ),
            )
            .child(
                Button::new("flip-board")
                    .outline()
                    .icon(icon("arrow-up-down"))
                    .label("Flip board")
                    .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
            )
    }
}

/// A spare piece's or tool's cell, lit while it is the one chosen. Every cell has the border, clear
/// but on the chosen one: the chosen one's alone made it 4 px wider and slid the row under the
/// pointer that chose it.
fn chosen<E: StatefulInteractiveElement + Styled>(cell: E, selected: bool, palette: &Palette) -> E {
    let cell = cell.border_2().border_color(transparent_black());
    if selected {
        cell.bg(tint(palette.primary, 30.))
            .border_color(palette.primary)
    } else {
        cell.pressable(palette)
    }
}

/// A settings field's label.
fn field_label(text: &'static str, palette: &Palette) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.text_muted)
        .child(text)
}

impl Render for EditorPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let set = looks::piece_set(&kchess_ui_app::settings::frontend(cx).piece_set).to_string();
        let problem = self.problem();
        let board_size = self
            .layout
            .board_size_in(px(0.), SPARE_ROWS + VOICE_BAR, window);
        let board_column = self.render_board_column(board_size, &set, &palette, cx);
        // The position's settings scroll; what to do with it stays in view below them.
        let settings = v_flex()
            .id("editor-settings")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(16.))
            // Only what stops the analysis: a legal position needs no word, and the side to
            // move is the choice below.
            .children(problem.clone().map(|problem| {
                widgets::StatusBanner::new(
                    Tone::Alert,
                    icon("triangle-alert"),
                    "Not a legal position yet".into(),
                )
                .detail(problem.into())
            }))
            // A position read from a picture: the squares it was unsure of are ringed.
            .when(!self.marked.is_empty(), |panel| {
                panel.child(
                    div()
                        .id("editor-marked")
                        .test_support()
                        .text_size(px(12.))
                        .text_color(palette.text_muted)
                        .child(SharedString::new_static("Check the marked squares")),
                )
            })
            // Read from the wrong side, a picture's pieces are all on the opposite squares.
            .when(self.from_picture, |panel| {
                panel.child(
                    widgets::text_button("editor-turn-around")
                        .label(if self.orientation == Color::White {
                            "Picture was from Black's side"
                        } else {
                            "Picture was from White's side"
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.turn_around(cx))),
                )
            })
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(field_label("Variant", &palette))
                    .child(
                        Select::new(&self.variant_select)
                            .small()
                            .accessibility_label("Choose a variant"),
                    ),
            )
            .child(self.render_turn(&palette, cx))
            .child(self.render_castling(&palette, cx))
            .when(!self.ep_squares.is_empty(), |panel| {
                panel.child(
                    v_flex()
                        .gap(px(8.))
                        .child(field_label("En passant", &palette))
                        .child(
                            div().w(px(128.)).child(
                                Select::new(&self.ep_select)
                                    .small()
                                    .accessibility_label("En passant"),
                            ),
                        ),
                )
            })
            .child(self.render_fen_box(&palette, cx))
            .child(self.render_board_tools(cx));
        let panel = widgets::side_panel(&palette)
            .id("editor-panel")
            .test_support()
            .h(self
                .layout
                .fixed(self.layout.panel_height_px(board_size) + SPARE_ROWS))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(px(14.))
            .child(settings)
            .child(self.render_panel_actions(problem.is_some(), &palette, cx));
        div()
            .size_full()
            .track_focus(&self.focus)
            // The FEN box takes these for its own text first.
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            .takes_keys(&self.focus)
            .child(
                self.layout
                    .render("editor", board_column, panel, window, cx),
            )
    }
}
