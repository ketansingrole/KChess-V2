//! Settings as a dialog over the page it was opened from: its categories in headed groups on the
//! left, the one chosen on the right.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::sidebar::{SidebarItem as _, SidebarMenu};
use gpui_kit::component::{ActiveTheme as _, Collapsible as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui_nav::size_class::SizeClass;

use super::{NavBlock, TOPBAR_HEIGHT, Workspace, nav_item, page_style};
use crate::assets::icon;
use crate::pages::settings::SectionExt as _;
use crate::pages::settings::{Section, SectionGroup, SettingsPage};
use crate::theme::Palette;
use crate::theme::font::TextRole as _;

/// The categories' list: to the top as the dialog opens, and to the category it shows.
#[derive(Default)]
pub(super) struct Sections {
    scroll: ScrollHandle,
    listing: bool,
}

/// The dialog's rounded corner inside its 1px border.
fn inner_corner() -> Pixels {
    crate::theme::radii::BOX - px(1.)
}

impl Sections {
    pub(super) fn open_at_list(&mut self) {
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.listing = true;
    }

    /// Scroll to the group of the category shown, which the palette may have chosen, or Settings
    /// remembered, out of a short window's sight. One asked for as the dialog opens, before the
    /// list exists, waits in the handle for the list's first layout.
    pub(super) fn scroll_to(&self, section: Section) {
        let group = SectionGroup::ALL
            .iter()
            .position(|group| *group == section.group())
            .unwrap_or(0);
        self.scroll.scroll_to_item(group);
    }
}

impl Workspace {
    pub(super) fn choose_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if let Some(settings) = self.pages.get::<SettingsPage>() {
            settings.update(cx, |page, cx| page.show(section, cx));
        }
        self.sections.listing = false;
        self.sections.scroll_to(section);
        cx.notify();
    }

    /// One category's row shown and lit, as ⌘K opens it.
    pub(super) fn reveal_row(
        &mut self,
        section: Section,
        row: &'static str,
        cx: &mut Context<Self>,
    ) {
        if let Some(settings) = self.pages.get::<SettingsPage>() {
            settings.update(cx, |page, cx| page.reveal(section, row, cx));
        }
        self.sections.listing = false;
        self.sections.scroll_to(section);
        cx.notify();
    }

    fn shown_section(&self, cx: &App) -> Section {
        self.pages
            .get::<SettingsPage>()
            .map_or(Section::Appearance, |page| page.read(cx).section())
    }

    /// Settings' categories in its dialog, in their groups.
    fn section_blocks(&self, cx: &mut Context<Self>) -> Vec<NavBlock> {
        let shown = self.shown_section(cx);
        SectionGroup::ALL
            .into_iter()
            .map(|group| {
                NavBlock::Group(
                    group.heading(),
                    Box::new(SidebarMenu::new().gap_0().children(group.sections().map(
                        |section| {
                            nav_item(section.label(), section.icon())
                                .active(shown == section)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.choose_section(section, cx)
                                }))
                        },
                    ))),
                )
            })
            .collect()
    }

    /// The dialog's title bar: its name, a way back to the section's defaults and close.
    fn settings_dialog_head(&self, pane: Pane, cx: &Context<Self>, palette: &Palette) -> Div {
        let close = cx.listener(|this, _, window, cx| this.choose(this.back, window, cx));
        let shown = self.shown_section(cx);
        let title = match pane {
            Pane::SectionAlone => shown.label(),
            Pane::Both | Pane::ListAlone => text::PAGE_SETTINGS.as_str(),
        };
        let back = (pane == Pane::SectionAlone).then(|| {
            Button::new("settings-categories")
                .ghost()
                .small()
                .icon(icon("chevron-left"))
                .label(text::PAGE_SETTINGS)
                .accessibility_label(text::app::ALL_SETTINGS)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sections.listing = true;
                    this.sections.scroll_to(this.shown_section(cx));
                    cx.notify();
                }))
        });
        let restore = self.pages.get::<SettingsPage>().and_then(|page| {
            let settings = &cx
                .global::<crate::settings::SettingsHandle>()
                .0
                .read(cx)
                .settings;
            crate::pages::settings::defaults::restore(page.read(cx).section(), settings)
        });
        h_flex()
            .flex_none()
            .h(px(52.))
            .px(space::XL)
            .gap(space::S)
            .border_b_1()
            .border_color(palette.border)
            .children(back)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_title()
                    .text_color(palette.highlighted)
                    .child(title),
            )
            .children(restore)
            .child(
                Button::new("settings-close")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("x"))
                    .accessibility_label(text::app::CLOSE_SETTINGS)
                    .tooltip(text::app::CLOSE_ESC)
                    .on_click(close),
            )
    }

    /// Settings as a dialog over the page it was opened from, below the top bar (whose search
    /// finds settings, and whose window controls stay in reach): its categories on the left,
    /// the one chosen on the right. The close button, Escape or a press outside it closes it.
    pub(super) fn settings_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let overlay = cx.theme().overlay;
        let viewport = window.viewport_size();
        let margin = px(24.);
        let width = (viewport.width - margin * 2.).min(px(1040.));
        let height = viewport.height - TOPBAR_HEIGHT - margin * 2.;
        let pane = Pane::for_width(width, self.sections.listing);
        div()
            .id("settings-backdrop")
            .absolute()
            .top(TOPBAR_HEIGHT)
            .inset_start_0()
            .inset_end_0()
            .bottom_0()
            .occlude()
            .bg(overlay)
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.choose(this.back, window, cx)),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if crate::widgets::is_escape(event) {
                    cx.stop_propagation();
                    this.choose(this.back, window, cx);
                }
            }))
            .child(
                v_flex()
                    .id("settings-dialog")
                    .test_support()
                    .role(Role::Dialog)
                    .aria_label(text::PAGE_SETTINGS)
                    .w(width)
                    .h(height)
                    .rounded(crate::theme::radii::BOX)
                    .border_1()
                    .border_color(palette.border)
                    .bg(cx.theme().background)
                    .overflow_hidden()
                    // A press inside is the dialog's own, not one outside it.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(self.settings_dialog_head(pane, cx, &palette))
                    .child(self.settings_dialog_body(pane, window, cx, &palette)),
            )
            .into_any_element()
    }

    fn settings_dialog_body(
        &self,
        pane: Pane,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let blocks: Vec<AnyElement> = self
            .section_blocks(cx)
            .into_iter()
            .enumerate()
            .map(|(ix, block)| {
                block
                    .collapsed(false)
                    .render(SharedString::from(format!("s{}", ix + 1)), window, cx)
                    .into_any_element()
            })
            .collect();
        let list = v_flex()
            .id("settings-sections")
            .test_support()
            .when(pane == Pane::Both, |list| {
                list.w(SECTIONS_WIDTH)
                    .flex_none()
                    .border_end_1()
                    .border_color(palette.border)
            })
            .when(pane == Pane::ListAlone, |list| {
                list.flex_1().rounded_bottom_end(inner_corner())
            })
            .overflow_y_scroll()
            .track_scroll(&self.sections.scroll)
            .px_3()
            .py_2()
            .gap_1()
            .bg(cx.theme().tokens.sidebar)
            // GPUI clips the dialog to a rectangle, not its rounded
            // one: the sidebar's fill takes the corner, inside the border.
            .rounded_bottom_start(inner_corner())
            .children(blocks);
        let page = div()
            .flex_1()
            .min_w_0()
            .h_full()
            // The page scrolls clear of the dialog's rounded corner, which
            // its pictures and labels were drawn straight over.
            .pb(inner_corner())
            .child(self.pages.view().cached(page_style()));
        h_flex()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .when(pane != Pane::SectionAlone, |row| row.child(list))
            .when(pane != Pane::ListAlone, |row| row.child(page))
    }
}

const SECTIONS_WIDTH: Pixels = px(232.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pane {
    Both,
    ListAlone,
    SectionAlone,
}

impl Pane {
    fn for_width(width: Pixels, listing: bool) -> Pane {
        if !SizeClass::of(width).is_compact() {
            Pane::Both
        } else if listing {
            Pane::ListAlone
        } else {
            Pane::SectionAlone
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pane;
    use gpui_kit::px;

    #[test]
    fn a_compact_dialog_shows_the_list_or_the_section() {
        assert_eq!(Pane::for_width(px(592.), true), Pane::ListAlone);
        assert_eq!(Pane::for_width(px(592.), false), Pane::SectionAlone);
        assert_eq!(Pane::for_width(px(976.), true), Pane::Both);
        assert_eq!(Pane::for_width(px(976.), false), Pane::Both);
    }
}
