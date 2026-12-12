use crate::theme::font;
use crate::theme::font::TextRole as _;
use crate::theme::icon_size;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{NotificationEntry, NotificationLink};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;

use crate::assets::icon;
use crate::pages::Page;
use crate::theme::Palette;
use crate::widgets::KeyboardFocus as _;

pub(crate) use kchess_ui_app::notifications::{clear, handle, mark_read, record, unread};

const PANEL_WIDTH: Pixels = px(360.);
const PANEL_MAX_HEIGHT: Pixels = px(440.);

pub(crate) struct Bell {
    open: bool,
    redraw_on_challenge_changes: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

struct MainWindowBell(WeakEntity<Bell>);

impl Global for MainWindowBell {}

impl Bell {
    pub(crate) fn new(cx: &mut Context<Self>) -> Bell {
        let centre = handle(cx);
        cx.set_global(MainWindowBell(cx.entity().downgrade()));
        Bell {
            open: false,
            redraw_on_challenge_changes: None,
            _subscriptions: vec![cx.observe(&centre, |_, _, cx| cx.notify())],
        }
    }

    fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open == open {
            return;
        }
        self.open = open;
        self.redraw_on_challenge_changes = open.then(|| {
            let online = crate::online::handle(cx);
            cx.observe(&online, |_, _, cx| cx.notify())
        });
        cx.notify();
    }
}

pub(crate) fn toggle_panel(_: &mut Window, cx: &mut App) {
    if let Some(bell) = cx
        .try_global::<MainWindowBell>()
        .and_then(|bell| bell.0.upgrade())
    {
        bell.update(cx, |bell, cx| bell.set_open(!bell.open, cx));
    }
}

pub(crate) fn open_panel(cx: &mut App) {
    if let Some(bell) = cx
        .try_global::<MainWindowBell>()
        .and_then(|bell| bell.0.upgrade())
    {
        bell.update(cx, |bell, cx| bell.set_open(true, cx));
    }
}

pub(crate) fn bell_label(unread: usize) -> String {
    match unread {
        0 => text::app::NOTIFICATIONS.into(),
        n => text::app::notifications_unread(n.into()),
    }
}

impl Render for Bell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let unread = unread(cx);
        let palette = *cx.global::<Palette>();
        let bell = cx.entity().downgrade();
        let popover = Popover::new("notifications")
            .anchor(Anchor::TopRight)
            .open(self.open)
            .on_open_change({
                let bell = bell.clone();
                move |open, _, cx| {
                    let open = *open;
                    bell.update(cx, |bell, cx| bell.set_open(open, cx)).ok();
                }
            })
            .trigger(
                Button::new("notifications-button")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("bell"))
                    .accessibility_label(bell_label(unread))
                    .tooltip_with_action(
                        text::app::NOTIFICATIONS,
                        &crate::menu::ShowNotifications,
                        None,
                    ),
            )
            .content(move |_, _, cx| panel(bell.clone(), cx));
        crate::shell::over_title_bar(div().relative().child(popover).when(unread > 0, |bell| {
            bell.child(
                div()
                    .id("notifications-unread")
                    .test_support()
                    .absolute()
                    .top(px(3.))
                    .inset_end(px(3.))
                    .size(px(8.))
                    .rounded_full()
                    .border_1()
                    .border_color(cx.theme().background)
                    .bg(palette.primary),
            )
        }))
    }
}

fn grouped(
    entries: &[NotificationEntry],
    now: f64,
) -> [(&'static str, Vec<&NotificationEntry>); 2] {
    let day = |at: f64| crate::dates::local(at).map(|moment| moment.date());
    let today = day(now);
    let (recent, earlier) = entries.iter().partition(|entry| day(entry.at) == today);
    [
        (text::app::TODAY.as_str(), recent),
        (text::app::EARLIER.as_str(), earlier),
    ]
}

pub(crate) fn standing(cx: &App) -> Vec<String> {
    crate::online::handle(cx)
        .read(cx)
        .challenges
        .iter()
        .map(|challenge| challenge.id.clone())
        .collect()
}

pub(crate) fn expired(link: &NotificationLink, standing: &[String]) -> bool {
    matches!(link, NotificationLink::Challenge { id } if !standing.contains(id))
}

fn detail(body: &str, expired: bool) -> String {
    match (expired, body.is_empty()) {
        (true, true) => text::app::EXPIRED.into(),
        (true, false) => text::app::expired_2(body),
        (false, _) => body.into(),
    }
}

fn panel(bell: WeakEntity<Bell>, cx: &mut App) -> AnyElement {
    let centre = handle(cx);
    let entries = centre.read(cx).entries().to_vec();
    let unread = centre.read(cx).unread();
    let palette = *cx.global::<Palette>();
    let now = kchess_games::now_ms() as f64;
    let standing = standing(cx);
    let header = h_flex()
        .gap(space::XS)
        .px(space::S)
        .pb(space::XS)
        .child(div().flex_1().text_label().child(text::app::NOTIFICATIONS))
        .when(unread > 0, |header| {
            header.child(
                crate::widgets::text_button("notifications-mark-read")
                    .label(text::app::MARK_ALL_READ)
                    .on_click(|_, _, cx| mark_read(None, cx)),
            )
        })
        .when(!entries.is_empty(), |header| {
            header.child(
                crate::widgets::text_button("notifications-clear")
                    .label(text::app::CLEAR_ALL)
                    .on_click(|_, window, cx| {
                        crate::widgets::confirm_danger(
                            window,
                            cx,
                            text::app::CLEAR_ALL_NOTIFICATIONS,
                            text::app::THEY_CANNOT_BE_BROUGHT_BACK,
                            text::app::CLEAR_ALL,
                            |_, cx| clear(None, cx),
                        )
                    }),
            )
        });
    let mut list = v_flex()
        .id("notifications-list")
        .gap(space::XXS)
        .overflow_y_scroll()
        .max_h(PANEL_MAX_HEIGHT);
    if entries.is_empty() {
        list = list.child(
            div()
                .id("notifications-empty")
                .test_support()
                .py(space::XXL)
                .text_center()
                .text_size(font::LARGE)
                .text_color(palette.text_muted)
                .child(text::app::NO_NOTIFICATIONS),
        );
    }
    for (heading, group) in grouped(&entries, now) {
        if group.is_empty() {
            continue;
        }
        list = list.child(
            div()
                .px(space::S)
                .pt(space::S)
                .pb(space::XXS)
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(heading),
        );
        for entry in group {
            let expired = expired(&entry.link, &standing);
            list = list.child(row(entry, expired, now, bell.clone(), &palette, cx));
        }
    }
    v_flex()
        .id("notifications-panel")
        .test_support()
        .w(PANEL_WIDTH)
        .py(space::XS)
        .child(header)
        .child(list)
        .into_any_element()
}

fn link_icon(link: &NotificationLink) -> &'static str {
    match link {
        NotificationLink::None => "bell",
        NotificationLink::Challenge { .. } => "swords",
        NotificationLink::Correspondence { .. } => "mail",
        NotificationLink::LiveGame => "swords",
        NotificationLink::ComputerGame => "cpu",
        NotificationLink::BroadcastRound { .. } => "radio",
        NotificationLink::Update { .. } => "download",
        NotificationLink::Watch { .. } => "tv",
    }
}

fn row(
    entry: &NotificationEntry,
    expired: bool,
    now: f64,
    bell: WeakEntity<Bell>,
    palette: &Palette,
    cx: &App,
) -> impl IntoElement {
    let open = entry.clone();
    let end = row_end(entry, bell.clone(), palette);
    let when = crate::widgets::time_ago(entry.at, now);
    let hovered = cx.theme().accent;
    let detail = detail(&entry.body, expired);
    let name = [
        (!entry.read).then_some(text::app::UNREAD.as_str()),
        Some(entry.title.as_ref()),
        (!detail.is_empty()).then_some(detail.as_ref()),
        Some(when.as_str()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    h_flex()
        .id(SharedString::from(format!("notification-{}", entry.id)))
        .test_support()
        .role(Role::Button)
        .aria_label(name)
        .keyboard_focus(palette.text)
        .group("notification")
        .items_start()
        .gap(space::M_NUDGE)
        .px(space::S)
        .py(space::S_NUDGE)
        .rounded(cx.theme().radius)
        .cursor_pointer()
        .hover(move |row| row.bg(hovered))
        .on_click(move |_, window, cx| {
            bell.update(cx, |bell, cx| bell.set_open(false, cx)).ok();
            go(&open, window, cx);
        })
        .child(
            icon(link_icon(&entry.link))
                .size(icon_size::MEDIUM)
                .mt(space::XXS)
                .flex_none()
                .text_color(if entry.read {
                    palette.text_muted
                } else {
                    palette.text
                }),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(font::LARGE)
                        .when(!entry.read, |title| title.font_weight(FontWeight::SEMIBOLD))
                        .child(entry.title.clone()),
                )
                .when(!detail.is_empty(), |text| {
                    text.child(
                        div()
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .truncate()
                            .child(detail),
                    )
                })
                .child(
                    div()
                        .text_size(font::SMALL)
                        .text_color(palette.dimmed)
                        .child(when),
                ),
        )
        .child(end)
}

fn row_end(
    entry: &NotificationEntry,
    bell: WeakEntity<Bell>,
    palette: &Palette,
) -> impl IntoElement {
    let id = entry.id.clone();
    let actions = notification_actions(entry, bell);
    h_flex()
        .flex_none()
        .gap(space::XS)
        .when(!entry.read, |end| {
            end.child(div().size(px(6.)).rounded_full().bg(palette.primary))
        })
        .child(
            div()
                .id(SharedString::from(format!(
                    "notification-actions-{}",
                    entry.id
                )))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    Button::new(SharedString::from(format!(
                        "notification-more-{}",
                        entry.id
                    )))
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("ellipsis"))
                    .accessibility_label(text::app::MORE_ACTIONS)
                    .tooltip(text::app::MORE_ACTIONS)
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| actions(menu)),
                ),
        )
        .child(
            Button::new(SharedString::from(format!(
                "notification-dismiss-{}",
                entry.id
            )))
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon("x"))
            .accessibility_label(text::app::DISMISS)
            .tooltip(text::app::DISMISS)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                clear(Some(id.clone()), cx)
            }),
        )
}

fn notification_actions(
    entry: &NotificationEntry,
    bell: WeakEntity<Bell>,
) -> impl Fn(PopupMenu) -> PopupMenu + 'static {
    let entry = entry.clone();
    move |menu| {
        let opening = entry.clone();
        let bell = bell.clone();
        let reading = entry.id.clone();
        let dismissing = entry.id.clone();
        menu.when(!matches!(entry.link, NotificationLink::None), |menu| {
            menu.item(
                PopupMenuItem::new(text::DROP_TO_OPEN)
                    .icon(icon(link_icon(&entry.link)))
                    .on_click(move |_, window, cx| {
                        bell.update(cx, |bell, cx| bell.set_open(false, cx)).ok();
                        go(&opening, window, cx);
                    }),
            )
        })
        .when(!entry.read, |menu| {
            menu.item(
                PopupMenuItem::new(text::app::MARK_AS_READ)
                    .icon(icon("check"))
                    .on_click(move |_, _, cx| mark_read(Some(reading.clone()), cx)),
            )
        })
        .item(
            PopupMenuItem::new(text::app::DISMISS)
                .icon(icon("x"))
                .on_click(move |_, _, cx| clear(Some(dismissing.clone()), cx)),
        )
    }
}

pub(crate) fn go(entry: &NotificationEntry, window: &mut Window, cx: &mut App) {
    mark_read(Some(entry.id.clone()), cx);
    match &entry.link {
        NotificationLink::None => {}
        NotificationLink::Challenge { .. } | NotificationLink::LiveGame => {
            crate::shell::open(Page::Online, window, cx)
        }
        NotificationLink::ComputerGame => crate::shell::open(Page::Computer, window, cx),
        NotificationLink::Correspondence { account, game } => {
            crate::shell::open(Page::Online, window, cx);
            let (account, game) = (account.clone(), game.clone());
            crate::online::handle(cx).update(cx, |online, cx| online.open(&account, &game, cx));
        }
        NotificationLink::BroadcastRound { round, game } => crate::pages::watch::open_broadcast(
            crate::game::BroadcastLink::Round {
                round: round.clone(),
                game: game.clone(),
            },
            window,
            cx,
        ),
        NotificationLink::Update { .. } => {
            crate::shell::open_settings(crate::pages::settings::Section::Updates, window, cx)
        }
        NotificationLink::Watch { game } => crate::pages::watch::watch_game(game, window, cx),
    }
}
