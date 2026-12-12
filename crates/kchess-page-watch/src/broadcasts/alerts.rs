//! Round alerts: the tournaments and rounds you are told of when they start, their bells and
//! their list.

use super::{Broadcasts, ROW_GAP, ROW_MIN};
use crate::WatchPage;
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::LichessId;
use kchess_contracts::types::{BroadcastAlert, BroadcastTourDetail};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

impl Broadcasts {
    /// The alerts as last read.
    pub(super) fn alerts<'a>(&self, cx: &'a App) -> &'a [BroadcastAlert] {
        self.alerts.read(cx).value().map_or(&[], Vec::as_slice)
    }

    /// Whether every round of `tour` is alerted.
    fn alerted_tour(&self, tour: &str, cx: &App) -> bool {
        self.alerts(cx)
            .iter()
            .any(|alert| alert.tour_id == tour && alert.round_id.is_none())
    }

    /// Whether any round of `tour` is alerted.
    fn alerted_any(&self, tour: &str, cx: &App) -> bool {
        self.alerts(cx).iter().any(|alert| alert.tour_id == tour)
    }

    /// Whether `round` of `tour` is alerted, alone or with every round.
    fn alerted_round(&self, tour: &str, round: &str, cx: &App) -> bool {
        self.alerts(cx)
            .iter()
            .any(|alert| alert.covers(tour, round))
    }
}

impl WatchPage {
    /// The broadcasts the player is alerted to, afresh.
    pub(crate) fn load_alerts(&mut self, cx: &mut Context<Self>) {
        self.broadcasts
            .alerts
            .update(cx, |live, cx| live.refresh(cx));
    }

    /// Alert the player (`on`) or no longer when `tour`'s rounds start: every round, or `round`.
    pub(super) fn set_alert(
        &mut self,
        tour: String,
        round: Option<String>,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        let call = calls::build(|| {
            Ok(calls::SetBroadcastAlert {
                tour_id: LichessId::new(tour)?,
                on,
                round_id: round.map(LichessId::new).transpose()?,
            })
        });
        self.broadcasts.alert_error = None;
        // The alerts as this write left them show unless a later bell's answer is newer.
        let written = self
            .broadcasts
            .alerts
            .update(cx, |live, cx| live.write(call, cx));
        cx.spawn(async move |this, cx| {
            if let Err(cause) = written.await {
                // The page may have closed meanwhile.
                this.update(cx, |this, cx| {
                    this.broadcasts.alert_error = Some(crate::loading::failed("watch", &cause));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// A broadcast's bell: on while any of its rounds is alerted; it turns every round's alert
    /// on, or every one off.
    pub(super) fn alert_bell(&self, id: ElementId, tour: &str, cx: &mut Context<Self>) -> Button {
        let on = self.broadcasts.alerted_any(tour, cx);
        let tour = tour.to_string();
        Button::new(id)
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon(if on { "bell-ring" } else { "bell" }))
            .accessibility_label(if on {
                text::watch::STOP_ROUND_ALERTS
            } else {
                text::watch::ALERT_ME_WHEN_A_ROUND_STARTS
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                // The bell sits on the card, which opens the broadcast.
                cx.stop_propagation();
                this.set_alert(tour.clone(), None, !on, cx);
            }))
    }

    /// The round list's bell: alerts for every round, or for chosen rounds still to come.
    pub(super) fn round_alerts(
        &self,
        tour: &BroadcastTourDetail,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = tour.id.clone();
        let every = self.broadcasts.alerted_tour(&id, cx);
        let any = self.broadcasts.alerted_any(&id, cx);
        let rounds: Vec<(String, String, bool)> = tour
            .rounds
            .iter()
            .filter(|round| !round.finished && !round.ongoing)
            .map(|round| {
                let on = self.broadcasts.alerted_round(&id, &round.id, cx);
                (round.id.clone(), round.name.clone(), on)
            })
            .collect();
        let page = cx.entity().downgrade();
        Button::new("broadcast-alerts")
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon(if any { "bell-ring" } else { "bell" }))
            .accessibility_label(text::watch::ROUND_ALERTS)
            .dropdown_menu(move |menu, _, _| {
                let alert = |round: Option<String>, on: bool| {
                    let (page, tour) = (page.clone(), id.clone());
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        page.update(cx, |this, cx| {
                            this.set_alert(tour.clone(), round.clone(), on, cx)
                        })
                        .ok();
                    }
                };
                let mut menu = menu.item(
                    PopupMenuItem::new(text::watch::EVERY_ROUND)
                        .checked(every)
                        .on_click(alert(None, !every)),
                );
                if !rounds.is_empty() {
                    menu = menu.separator();
                }
                for (round, name, on) in &rounds {
                    menu = menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(*on)
                            .on_click(alert(Some(round.clone()), !on)),
                    );
                }
                menu
            })
    }

    /// The alerts the player set, each with its remove button: above the listings while any.
    pub(super) fn alert_list(
        &self,
        width: Pixels,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (count, row_width) = widgets::columns(width, ROW_MIN, ROW_GAP);
        // Copied: each row's button borrows the page's context.
        let alerts = self.broadcasts.alerts(cx).to_vec();
        let mut rows = alerts
            .iter()
            .enumerate()
            .map(|(index, alert)| {
                let tour = alert.tour_id.clone();
                let (remove_tour, remove_round) = (alert.tour_id.clone(), alert.round_id.clone());
                h_flex()
                    .id(("broadcast-alert", index))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(alert.tour_name.clone())
                    .w(row_width)
                    .flex_none()
                    .gap(space::M)
                    .py(space::S_NUDGE)
                    .pad_start(space::M)
                    .pad_end(space::S_NUDGE)
                    .rounded(radii::BOX)
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.elevated)
                    .cursor_pointer()
                    .pressable_card(palette)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_tour(tour.clone(), window, cx)
                    }))
                    .child(
                        icon("bell-ring")
                            .size(icon_size::MEDIUM)
                            .flex_none()
                            .text_color(palette.text_muted),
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
                                    .child(alert.tour_name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(font::SMALL)
                                    .text_color(palette.text_muted)
                                    .truncate()
                                    .child(
                                        alert
                                            .round_name
                                            .clone()
                                            .unwrap_or_else(|| text::watch::EVERY_ROUND.into()),
                                    ),
                            ),
                    )
                    .child(
                        Button::new(("broadcast-alert-remove", index))
                            .ghost()
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .icon(icon("x"))
                            .accessibility_label(text::watch::remove_alert_for(&alert.tour_name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.set_alert(
                                    remove_tour.clone(),
                                    remove_round.clone(),
                                    false,
                                    cx,
                                );
                            })),
                    )
                    .into_any_element()
            })
            .peekable();
        let mut lines = Vec::new();
        while rows.peek().is_some() {
            lines.push(h_flex().gap(ROW_GAP).children(rows.by_ref().take(count)));
        }
        v_flex()
            .gap(space::M)
            .child(widgets::heading(text::watch::ALERTS, palette))
            .child(v_flex().gap(ROW_GAP).children(lines))
            .into_any_element()
    }
}
