use crate::space;
use std::rc::Rc;

use gpui_kit::component::Disableable as _;
use gpui_kit::component::select::{Select, SelectDelegate, SelectState};

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PagerSlot {
    Page(usize),
    Gap,
}

pub(crate) fn pager_slots(current: usize, pages: usize) -> Vec<PagerSlot> {
    if pages == 0 {
        return Vec::new();
    }
    let last_page = pages - 1;
    let current = current.min(last_page);
    let mut shown = vec![
        0,
        current.saturating_sub(1),
        current,
        current + 1,
        last_page,
    ];
    shown.retain(|page| *page <= last_page);
    shown.sort_unstable();
    shown.dedup();
    let mut slots = Vec::with_capacity(shown.len() * 2);
    let mut previous: Option<usize> = None;
    for page in shown {
        if previous.is_some_and(|previous| page > previous + 1) {
            slots.push(PagerSlot::Gap);
        }
        slots.push(PagerSlot::Page(page));
        previous = Some(page);
    }
    slots
}

pub(crate) fn page_range(page: usize, page_size: usize, total: usize) -> String {
    if total == 0 || page_size == 0 {
        return text::games_count(total.into());
    }
    let from = page.saturating_mul(page_size).saturating_add(1).min(total);
    let to = from.saturating_add(page_size - 1).min(total);
    text::page_range(from, to, total)
}

type PageHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Pager {
    id: SharedString,
    current: usize,
    pages: usize,
    on_page: PageHandler,
    range: Option<SharedString>,
    page_size: Option<AnyElement>,
}

pub fn pager(
    id: impl Into<SharedString>,
    current: usize,
    pages: usize,
    on_page: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> Pager {
    Pager {
        id: id.into(),
        current,
        pages: pages.max(1),
        on_page: Rc::new(on_page),
        range: None,
        page_size: None,
    }
}

impl Pager {
    pub fn range(mut self, page_size: usize, total: usize) -> Pager {
        self.range = Some(page_range(self.current, page_size, total).into());
        self
    }

    pub fn page_size<D: SelectDelegate + 'static>(
        mut self,
        sizes: &Entity<SelectState<D>>,
    ) -> Pager {
        self.page_size = Some(
            div()
                .w(px(130.))
                .child(
                    Select::new(sizes)
                        .small()
                        .accessibility_label(text::GAMES_PER_PAGE),
                )
                .into_any_element(),
        );
        self
    }
}

impl RenderOnce for Pager {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let Pager {
            id,
            current,
            pages,
            on_page,
            range,
            page_size,
        } = self;
        let current = current.min(pages - 1);
        let go = |label: SharedString, target: usize, disabled: bool, chosen: bool| {
            let on_page = on_page.clone();
            Button::new(SharedString::from(format!("{id}-page-{label}")))
                .small()
                .when(chosen, |button| button.primary())
                .when(!chosen, |button| button.outline())
                .label(label)
                .disabled(disabled)
                .on_click(move |_, window, cx| on_page(&target, window, cx))
        };
        let mut buttons = h_flex().gap(space::XS).child(
            go(
                SharedString::new_static("‹"),
                current.saturating_sub(1),
                current == 0,
                false,
            )
            .accessibility_label(text::PREVIOUS_PAGE),
        );
        for slot in pager_slots(current, pages) {
            buttons = match slot {
                PagerSlot::Page(page) => buttons.child(go(
                    (page + 1).to_string().into(),
                    page,
                    false,
                    page == current,
                )),
                PagerSlot::Gap => buttons.child(div().px(space::XS).child("…")),
            };
        }
        let buttons = buttons.child(
            go(
                SharedString::new_static("›"),
                (current + 1).min(pages - 1),
                current + 1 >= pages,
                false,
            )
            .accessibility_label(text::NEXT_PAGE),
        );
        let framed = range.is_some() || page_size.is_some();
        h_flex()
            .gap(space::S)
            .children(range.map(|range| caption(range, &palette)))
            .when(framed, |row| row.child(div().flex_1()))
            .children(page_size)
            .child(buttons)
    }
}
