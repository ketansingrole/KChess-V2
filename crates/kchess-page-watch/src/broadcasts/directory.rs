//! The broadcasts' directory: its sections, as cards or rows, each with its cover.

use super::organise::Filter;
use super::{
    CARD_MIN, GRID_GAP, ROW_GAP, ROW_MIN, Section, THUMB_WIDTH, organise, shows_load_error,
    status_line, timing,
};
use crate::WatchPage;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{BroadcastSection, BroadcastSummary};
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;
use kchess_ui_nav::play_layout::side_padding;

impl WatchPage {
    /// The directory's sections: the search's results, your broadcasts, or live, coming
    /// and finished ones.
    fn directory_sections(&self, searching: bool) -> Vec<Section> {
        let broadcasts = &self.broadcasts;
        if searching {
            vec![(
                None,
                text::watch::SEARCH_RESULTS,
                broadcasts.results.clone(),
            )]
        } else if broadcasts.directory.filter == Filter::Mine {
            let mine = broadcasts.directory.mine();
            if mine.is_empty() {
                Vec::new()
            } else {
                vec![(
                    Some(BroadcastSection::Past),
                    text::watch::YOUR_BROADCASTS,
                    mine,
                )]
            }
        } else {
            let list = match broadcasts.directory.filter {
                Filter::Official => broadcasts.directory.official().cloned(),
                _ => broadcasts.list.clone(),
            }
            .unwrap_or_default();
            [
                (BroadcastSection::Active, text::watch::LIVE_NOW),
                (BroadcastSection::Upcoming, text::watch::COMING_UP),
                (BroadcastSection::Past, text::watch::RECENTLY_FINISHED),
            ]
            .into_iter()
            .map(|(key, title)| {
                (
                    Some(key),
                    title,
                    list.iter()
                        .filter(|item| item.section == key)
                        .cloned()
                        .collect::<Vec<_>>(),
                )
            })
            .filter(|(_, _, items)| !items.is_empty())
            .collect()
        }
    }

    /// The directory's title, New broadcast, and the search.
    fn directory_head(&self, cx: &mut Context<Self>) -> Div {
        let broadcasts = &self.broadcasts;
        h_flex()
            .justify_between()
            .flex_wrap()
            .gap(space::M)
            .child(
                div()
                    .text_heading()
                    .child(text::watch::TOURNAMENT_BROADCASTS),
            )
            .child(
                h_flex()
                    .gap(space::S)
                    .when(organise::account(cx).is_some(), |row| {
                        row.child(self.new_broadcast_button(cx))
                    })
                    .child(div().w(px(300.)).child(widgets::search_input(
                        &broadcasts.query,
                        text::watch::SEARCH_BROADCASTS,
                    ))),
            )
    }

    /// Why the last round alert could not be set, until the next one is.
    fn alert_error(&self, palette: &Palette) -> Option<AnyElement> {
        self.broadcasts.alert_error.clone().map(|error| {
            div()
                .id("broadcast-alert-error")
                .test_support()
                .text_size(font::BODY)
                .text_color(palette.error)
                .child(error)
                .into_any_element()
        })
    }

    /// The tournaments: live now, coming up and recently finished, or the search's results.
    pub(super) fn directory(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let broadcasts = &self.broadcasts;
        let searching = !broadcasts.query.read(cx).value().trim().is_empty();
        let sections = self.directory_sections(searching);
        // The page's width inside its padding: the grids share it out.
        let width = self.layout.width(window) - side_padding(window) * 2.;
        let disabled = Self::playing_own_game(cx);
        let now = kchess_games::now_ms() as f64;
        let status = status_line(
            searching,
            broadcasts.searching.busy(),
            broadcasts.loading.busy(),
            broadcasts.results.is_empty(),
            broadcasts.searching.error().is_some(),
        );
        let mut index = 0usize;
        v_flex()
            .gap(space::XL)
            .child(self.directory_head(cx))
            .when(!searching, |body| {
                body.child(self.filter_pills(cx, palette))
            })
            .when(
                !searching
                    && broadcasts.directory.filter != Filter::Top
                    && broadcasts.directory.busy(),
                |body| {
                    body.child(widgets::loading(
                        text::watch::READING_THE_BROADCASTS,
                        palette,
                    ))
                },
            )
            .when_some(
                broadcasts
                    .directory
                    .error()
                    .filter(|_| !searching && broadcasts.directory.filter != Filter::Top)
                    .cloned(),
                |body, error| {
                    let filter = broadcasts.directory.filter;
                    body.child(widgets::retry_line(
                        "broadcasts-filter-retry",
                        error,
                        palette.error,
                        cx.listener(move |this, _, _, cx| this.choose_filter(filter, cx)),
                    ))
                },
            )
            .when(
                !searching && broadcasts.directory.filter == Filter::Mine,
                |body| body.children(self.mine_notice(cx, palette)),
            )
            .children(broadcasts.searching.error().cloned().map(|error| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
            }))
            .children(status.map(|(status, loading)| {
                if loading {
                    widgets::loading(status, palette)
                } else {
                    widgets::hint(status, palette)
                }
            }))
            .when(
                broadcasts.directory.filter == Filter::Top
                    && shows_load_error(searching, broadcasts.loading.error().is_some()),
                |body| {
                    body.child(widgets::retry_line(
                        "broadcasts-retry",
                        broadcasts.loading.error().cloned().unwrap_or_default(),
                        palette.error,
                        cx.listener(|this, _, _, cx| this.broadcasts.load(cx)),
                    ))
                },
            )
            .children(self.alert_error(palette))
            .when(
                !searching && !self.broadcasts.alerts(cx).is_empty(),
                |body| body.child(self.alert_list(width, cx, palette)),
            )
            .children(sections.into_iter().map(|(section, title, items)| {
                let list = if section == Some(BroadcastSection::Past) {
                    self.broadcast_rows(&items, width, &mut index, disabled, cx, palette)
                } else {
                    self.broadcast_cards(&items, width, &mut index, disabled, now, cx, palette)
                };
                v_flex()
                    .gap(space::M)
                    .child(widgets::heading(title, palette))
                    .child(list)
            }))
            .children(if searching {
                self.creator_pager(false, cx)
            } else if self.broadcasts.directory.filter == Filter::Mine {
                self.creator_pager(true, cx)
            } else {
                None
            })
            .into_any_element()
    }

    /// One broadcast's card: its cover, round, timing, alert bell, name and players; it
    /// opens the tournament.
    fn broadcast_card(
        &self,
        item: &BroadcastSummary,
        index: usize,
        (card_width, cover_height): (Pixels, Pixels),
        (disabled, now): (bool, f64),
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tour = item.tour_id.clone();
        let live = item.ongoing;
        // A finished broadcast has no round left to be alerted to.
        let alertable = item.section != BroadcastSection::Past && !disabled;
        let cover = self.cover(item, cx);
        v_flex()
            .id(("broadcast-card", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(item.tour_name.clone())
            .w(card_width)
            .flex_none()
            .rounded(radii::BOX)
            .overflow_hidden()
            .border_1()
            .border_color(palette.border)
            .bg(palette.elevated)
            .when(disabled, |card| {
                card.opacity(kchess_ui::theme::fade::DISABLED)
            })
            .when(!disabled, |card| {
                card.cursor_pointer().pressable_card(palette).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.open_tour(tour.clone(), window, cx)
                    }),
                )
            })
            .child(
                // Inside the card's border; GPUI does not clip to the card's rounded
                // corners.
                div()
                    .h(cover_height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .rounded_t(radii::BOX - px(1.))
                    .bg(palette.accented)
                    .map(|area| match cover {
                        Some(cover) => area.child(
                            img(cover)
                                .size_full()
                                .rounded_t(radii::BOX - px(1.))
                                .object_fit(ObjectFit::Cover),
                        ),
                        None => area.child(
                            icon("radio")
                                .size(icon_size::HUGE)
                                .text_color(palette.text_muted),
                        ),
                    }),
            )
            .child(
                v_flex()
                    .gap(space::XS)
                    .p(space::M)
                    .child(
                        h_flex()
                            .justify_between()
                            .gap(space::S)
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .child(
                                div()
                                    .truncate()
                                    .child(item.round_name.clone().unwrap_or_default()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .when(live, |time| {
                                        time.text_color(palette.error)
                                            .font_weight(FontWeight::MEDIUM)
                                    })
                                    .child(timing(item, now)),
                            )
                            .when(alertable, |row| {
                                row.child(self.alert_bell(
                                    ElementId::NamedInteger("broadcast-bell".into(), index as u64),
                                    &item.tour_id,
                                    cx,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .text_size(font::LARGE)
                            .font_weight(FontWeight::MEDIUM)
                            .line_clamp(2)
                            .child(item.tour_name.clone()),
                    )
                    .children(item.players.clone().map(|players| {
                        div()
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .line_clamp(2)
                            .child(players)
                    })),
            )
            .into_any_element()
    }

    /// Live and coming broadcasts, and a search's: cards with their covers, as many to a row as
    /// fit the page's width at `CARD_MIN` each, sharing it.
    #[allow(clippy::too_many_arguments)]
    fn broadcast_cards(
        &self,
        items: &[BroadcastSummary],
        width: Pixels,
        index: &mut usize,
        disabled: bool,
        now: f64,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (count, card_width) = widgets::columns(width, CARD_MIN, GRID_GAP);
        // Lichess's covers are twice as wide as they are tall.
        let cover_height = (card_width / 2.).floor();
        let mut cards = items
            .iter()
            .map(|item| {
                *index += 1;
                self.broadcast_card(
                    item,
                    *index,
                    (card_width, cover_height),
                    (disabled, now),
                    palette,
                    cx,
                )
            })
            .peekable();
        let mut rows = Vec::new();
        while cards.peek().is_some() {
            rows.push(
                h_flex()
                    .items_stretch()
                    .gap(GRID_GAP)
                    .children(cards.by_ref().take(count)),
            );
        }
        v_flex().gap(GRID_GAP).children(rows).into_any_element()
    }

    /// Finished broadcasts: a row each with a small cover, as many to a line as fit at
    /// `ROW_MIN`, so a long list takes little room.
    fn broadcast_rows(
        &self,
        items: &[BroadcastSummary],
        width: Pixels,
        index: &mut usize,
        disabled: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (count, row_width) = widgets::columns(width, ROW_MIN, ROW_GAP);
        let mut rows = items
            .iter()
            .map(|item| {
                *index += 1;
                let tour = item.tour_id.clone();
                let cover = self.cover(item, cx);
                h_flex()
                    .id(("broadcast-row", *index))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(item.tour_name.clone())
                    .w(row_width)
                    .flex_none()
                    .gap(space::M)
                    .p(space::S)
                    .rounded(radii::BOX)
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.elevated)
                    .when(disabled, |row| {
                        row.opacity(kchess_ui::theme::fade::DISABLED)
                    })
                    .when(!disabled, |row| {
                        row.cursor_pointer()
                            .pressable_card(palette)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_tour(tour.clone(), window, cx)
                            }))
                    })
                    .child(
                        div()
                            .flex_none()
                            .w(THUMB_WIDTH)
                            .h(THUMB_WIDTH / 2.)
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .rounded(radii::SMALL)
                            .bg(palette.accented)
                            .map(|area| match cover {
                                Some(cover) => area.child(
                                    img(cover)
                                        .size_full()
                                        .rounded(radii::SMALL)
                                        .object_fit(ObjectFit::Cover),
                                ),
                                None => area.child(
                                    icon("radio")
                                        .size(icon_size::MEDIUM)
                                        .text_color(palette.text_muted),
                                ),
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(font::BODY)
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(item.tour_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(font::SMALL)
                                    .text_color(palette.text_muted)
                                    .truncate()
                                    .child(
                                        item.players
                                            .clone()
                                            .or_else(|| item.round_name.clone())
                                            .unwrap_or_default(),
                                    ),
                            ),
                    )
                    .into_any_element()
            })
            .peekable();
        let mut lines = Vec::new();
        while rows.peek().is_some() {
            lines.push(h_flex().gap(ROW_GAP).children(rows.by_ref().take(count)));
        }
        v_flex().gap(ROW_GAP).children(lines).into_any_element()
    }

    /// A broadcast's cover once it has arrived; the placeholder until then.
    fn cover(
        &self,
        item: &BroadcastSummary,
        cx: &mut Context<Self>,
    ) -> Option<std::sync::Arc<Image>> {
        let url = item.image.as_deref()?;
        crate::remote_image::handle(cx).read(cx).get(url)
    }
}
