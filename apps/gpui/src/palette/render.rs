//! Drawing the search box, the results and the keys beneath them.

use crate::theme::font;
use crate::theme::icon_size;
use gpui_kit::component::input::Input;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;

use super::command::Command;
use super::view::CommandPalette;
use crate::assets::icon;
use crate::quick_pick;
use crate::theme::{Palette, radii};
use crate::widgets;
use kchess_ui::theme::elevation::{Elevate as _, Elevation};

impl Render for CommandPalette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let open = self.open;
        let results = open.then(|| self.render_results(&palette, cx));
        let shortcut = !open && self.hints;
        let field = self.render_field(open, window, &palette, cx);
        // One bordered box, the input on top; open, it grows down over the
        // page with the results and keys beneath, up to 560px.
        let tall = (window.viewport_size().height - px(16.)).min(px(560.));
        let panel = v_flex()
            .id("palette-panel")
            .absolute()
            .top_0()
            .inset_start_0()
            .inset_end_0()
            .rounded(radii::BOX)
            .border_1()
            .border_color(if open {
                palette.border_accented
            } else {
                palette.border
            })
            .bg(if open && palette.dark {
                palette.elevated
            } else {
                palette.bg
            })
            .overflow_hidden()
            .when(!open, |panel| {
                panel.hover(|style| style.bg(palette.elevated))
            })
            .when(open || shortcut, |panel| {
                panel
                    .max_h(tall)
                    .occlude()
                    .elevate(Elevation::Overlay, &palette)
            })
            .when(open, |panel| {
                panel
                    // A press beside it closes it too, where nothing takes the focus (the
                    // title bar's empty sides); a press that does is left to `Blur`.
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        let input = this.input.clone();
                        cx.defer_in(window, move |this, window, cx| {
                            if this.open && input.read(cx).focus_handle(cx).is_focused(window) {
                                this.close(window, cx);
                            }
                        });
                    }))
            })
            .child(field)
            .children(shortcut.then(|| crate::shortcuts::hints(&palette, cx)))
            .when_some(results, |panel, (list, footer)| {
                panel.child(list).child(footer)
            });
        div()
            .relative()
            .w_full()
            .h(px(32.))
            .capture_key_down(cx.listener(Self::key))
            // Drawn after the page, so the open results lie over it.
            .child(deferred(panel).with_priority(1))
    }
}

impl CommandPalette {
    fn render_results(&self, palette: &Palette, cx: &Context<Self>) -> (AnyElement, AnyElement) {
        let query = self.input.read(cx).value().to_string();
        let groups = self.shown(cx);
        let count: usize = groups.iter().map(|g| g.items.len()).sum();
        let selected = self.selected.min(count.saturating_sub(1));
        let (_, text) = quick_pick::parse(&query);
        let mut index = 0usize;

        let sections: Vec<AnyElement> = groups
            .iter()
            .enumerate()
            .map(|(at_group, group)| {
                let heading = group.label.map(|label| {
                    div()
                        .px(space::M)
                        .pt(space::S_NUDGE)
                        .pb(space::XS)
                        .text_size(font::CAPTION)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(label)
                });
                let items: Vec<AnyElement> = group
                    .items
                    .iter()
                    .map(|(command, ranges)| {
                        let at = index;
                        index += 1;
                        self.palette_item(at, at == selected, command, ranges, palette, cx)
                    })
                    .collect();
                // A rule between groups.
                v_flex()
                    .py(space::XS)
                    .when(at_group > 0, |group| {
                        group.border_t_1().border_color(palette.border)
                    })
                    .children(heading)
                    .children(items)
                    .into_any_element()
            })
            .collect();
        (
            results_list(sections, text, palette).into_any_element(),
            palette_footer(palette).into_any_element(),
        )
    }

    /// One result: its icon, its label with what matched, its detail, hint and keys.
    fn palette_item(
        &self,
        at: usize,
        chosen: bool,
        command: &Command,
        ranges: &[(usize, usize)],
        palette: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let command = command.clone();
        let run = command.clone();
        h_flex()
            .id(("palette-item", at))
            .test_support()
            .role(Role::Button)
            .aria_label(command.label.clone())
            .aria_selected(chosen)
            .gap(space::S)
            .px(space::M)
            .py(space::S_NUDGE)
            .rounded(radii::BOX)
            .text_size(font::BODY)
            .when(chosen, |row| {
                row.bg(crate::theme::tint(
                    palette.primary,
                    kchess_ui::theme::Tint::Faint,
                ))
            })
            .cursor_pointer()
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.selected != at {
                    this.selected = at;
                    cx.notify();
                }
            }))
            // Down, not click: the box loses the focus (and closes) before a click lands.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.run(run.clone(), window, cx)
                }),
            )
            .child(command.icon.clone().size(px(16.)).text_color(if chosen {
                palette.primary
            } else {
                palette.text_muted
            }))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(space::S)
                    .child(div().flex_none().child(widgets::highlighted(
                        command.label.clone(),
                        ranges,
                        palette,
                    )))
                    .children(command.detail.map(|detail| {
                        div()
                            .text_size(font::SMALL)
                            .text_color(palette.dimmed)
                            .truncate()
                            .child(detail)
                    })),
            )
            .children(command.hint.map(|hint| {
                div()
                    .text_size(font::SMALL)
                    .text_color(palette.dimmed)
                    .child(hint)
            }))
            .when_some(command.kbds, |row, keys| row.child(kbd(&keys, palette)))
            .into_any_element()
    }

    /// The search box: closed, a press opens it; a picture pasted into it opens in the editor.
    fn render_field(
        &self,
        open: bool,
        window: &Window,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let input = self.input.clone();
        h_flex()
            .flex_none()
            .h(px(32.))
            .px(space::M)
            .gap(space::S)
            .when(!open, |field| field.cursor_pointer())
            // A picture pasted here, which the box cannot hold: its board opens in the editor.
            .capture_action(cx.listener(
                |this, _: &gpui_kit::component::input::Paste, window, cx| {
                    crate::slow_calls::call("the clipboard");
                    let item = cx.read_from_clipboard();
                    let text = item
                        .as_ref()
                        .and_then(|item| item.text())
                        .unwrap_or_default();
                    if !text.trim().is_empty() {
                        return;
                    }
                    if let Some(bytes) = item.as_ref().and_then(crate::links::clipboard_picture) {
                        cx.stop_propagation();
                        this.close(window, cx);
                        crate::links::open_picture(bytes, window, cx);
                    }
                },
            ))
            // A press anywhere on the closed box opens it, the icon and shortcut included.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if !open {
                    input.update(cx, |input, cx| input.focus(window, cx));
                }
            })
            .child(
                icon("search")
                    .size(icon_size::MEDIUM)
                    .flex_none()
                    .text_color(palette.dimmed),
            )
            .child(
                Input::new(&self.input)
                    .appearance(false)
                    .flex_1()
                    .h(px(32.))
                    .px_0()
                    .text_size(font::BODY)
                    .aria_label(text::app::SEARCH_PAGES_AND_COMMANDS),
            )
            .when_some(
                (!open && (self.hints || crate::shell::top_bar_roomy(window)))
                    .then(|| crate::menu::keys(&crate::menu::Search, cx))
                    .flatten(),
                |field, keys| {
                    field.child(
                        div()
                            .id("search-shortcut")
                            .test_support()
                            .aria_label(keys.clone())
                            .child(kbd(&keys, palette)),
                    )
                },
            )
    }
}

/// The results, or that nothing matched.
fn results_list(sections: Vec<AnyElement>, text: &str, palette: &Palette) -> Stateful<Div> {
    let empty = sections.is_empty();
    v_flex()
        .id("palette-results")
        .min_h_0()
        .flex_shrink_1()
        .overflow_y_scroll()
        .px(space::XS)
        .border_t_1()
        .border_color(palette.border)
        .when(empty, |list| {
            list.child(
                div()
                    .py(space::XXL)
                    .text_center()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(text::app::no_results_for(text)),
            )
        })
        .children(sections)
}

fn palette_footer(palette: &Palette) -> impl IntoElement + use<> {
    let hint = |key: &'static str, label: text::Message| {
        h_flex()
            .flex_none()
            .gap(space::XS)
            .child(kbd(key, palette))
            .child(label)
    };
    h_flex()
        .id("palette-prefixes")
        .test_support()
        .flex_none()
        .flex_wrap()
        .gap_x(space::M)
        .gap_y(space::XS)
        .px(space::M)
        .py(space::S_NUDGE)
        .border_t_1()
        .border_color(palette.border)
        .text_size(font::CAPTION)
        .text_color(palette.text_muted)
        .child(hint(">", text::app::COMMANDS_2))
        .child(hint("@", text::app::PLAYERS))
        .child(hint("#", text::app::SETTINGS_3))
}

/// A shortcut's keys as chips.
pub(crate) fn kbd(keys: &str, palette: &Palette) -> impl IntoElement {
    h_flex()
        .flex_none()
        .gap(space::XXS)
        .children(keys.split(' ').map(|key| {
            h_flex()
                .h(px(20.))
                .min_w(px(20.))
                .px(space::XS)
                .justify_center()
                .rounded(radii::SMALL)
                .border_1()
                .border_color(palette.border_accented)
                .bg(palette.bg)
                .text_size(font::CAPTION)
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.highlighted)
                .child(key.to_string())
        }))
}
