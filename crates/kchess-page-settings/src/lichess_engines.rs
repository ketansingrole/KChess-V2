//! Settings → Chess engine → Lichess engines: the engines registered on the connected accounts'
//! Lichess, registering this computer's, renaming and deleting one, and whether this computer
//! answers their analysis requests.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::space;
use kchess_ui::type_scale;

use super::{SettingsPage, info};
use crate::name_dialog::NameDialog;
use crate::theme::Palette;
use crate::widgets;
use kchess_ui::icon;
use kchess_ui_app::lichess_engines::{self, Registered};

fn rename(registered: Registered, window: &mut Window, cx: &mut App) {
    NameDialog::open(
        "Rename engine",
        &registered.engine.name.clone(),
        "Rename",
        window,
        cx,
        move |name, dialog, window, cx| {
            if name.chars().count() < 3 {
                dialog.update(cx, |dialog, cx| {
                    dialog.fail("Names are 3 characters or more.", cx)
                });
                return;
            }
            window.close_dialog(cx);
            lichess_engines::handle(cx).update(cx, |engines, cx| {
                engines.rename(&registered, name, window, cx)
            });
        },
    );
}

fn ask_delete(registered: Registered, window: &mut Window, cx: &mut App) {
    widgets::confirm_danger(
        window,
        cx,
        format!("Delete {}?", registered.engine.name),
        "Lichess will no longer offer it for analysis.",
        "Delete",
        move |window, cx| {
            let registered = registered.clone();
            lichess_engines::handle(cx)
                .update(cx, |engines, cx| engines.delete(&registered, window, cx));
        },
    );
}

/// Renaming or deleting a registered engine.
fn engine_buttons(registered: &Registered, busy: bool, palette: &Palette) -> Vec<AnyElement> {
    let engine = &registered.engine;
    let id = &engine.id;
    let (to_rename, to_delete) = (registered.clone(), registered.clone());
    vec![
        Button::new(SharedString::from(format!("lichess-engine-rename-{id}")))
            .ghost()
            .small()
            .icon(icon("pencil"))
            .label("Rename")
            .accessibility_label(SharedString::from(format!("Rename {}", engine.name)))
            .disabled(busy)
            .on_click(move |_, window, cx| rename(to_rename.clone(), window, cx))
            .into_any_element(),
        Button::new(SharedString::from(format!("lichess-engine-delete-{id}")))
            .ghost()
            .small()
            .icon(icon("trash-2"))
            .label("Delete")
            .accessibility_label(SharedString::from(format!("Delete {}", engine.name)))
            .text_color(palette.error)
            .disabled(busy)
            .on_click(move |_, window, cx| ask_delete(to_delete.clone(), window, cx))
            .into_any_element(),
    ]
}

/// Registering this computer's engine on each account that need not connect again.
fn register_buttons(
    accounts: &[String],
    reconnect: &[String],
    several: bool,
    (busy, loading): (bool, bool),
) -> Vec<AnyElement> {
    accounts
        .iter()
        .filter(|account| !reconnect.contains(account))
        .map(|account| {
            let name = account.clone();
            Button::new(SharedString::from(format!(
                "lichess-engine-register-{account}"
            )))
            .outline()
            .small()
            .icon(icon("plus"))
            .label(if several {
                SharedString::from(format!("Register on @{account}"))
            } else {
                SharedString::new_static("Register this computer")
            })
            .loading(busy)
            .disabled(busy || loading)
            .on_click(move |_, window, cx| {
                let name = name.clone();
                lichess_engines::handle(cx)
                    .update(cx, |engines, cx| engines.register(name, window, cx));
            })
            .into_any_element()
        })
        .collect()
}

impl SettingsPage {
    /// The card, once an account is connected.
    pub(super) fn lichess_engines(&self, cx: &mut Context<Self>, palette: &Palette) -> Option<Div> {
        let accounts = kchess_ui_app::accounts::handle(cx).read(cx).connected();
        if accounts.is_empty() {
            return None;
        }
        let model = lichess_engines::handle(cx).read(cx);
        let busy = model.busy;
        let serving = model.serving;
        let engines = model.engines.clone().unwrap_or_default();
        let reconnect = model.reconnect.clone();
        let error = model.error.clone();
        let loading = model.engines.is_none();
        let several = accounts.len() > 1;
        let mut rows = self.rows();
        for registered in &engines {
            let engine = &registered.engine;
            let description = format!(
                "{}{} threads · {} MB",
                if several {
                    format!("@{} · ", registered.account)
                } else {
                    String::new()
                },
                engine.max_threads,
                engine.max_hash,
            );
            let buttons = engine_buttons(registered, busy, palette);
            rows.rows.push(self.engine_option(
                engine.name.clone(),
                description,
                engine.here.then_some("This computer"),
                buttons,
                palette,
            ));
        }
        if engines.iter().any(|registered| registered.engine.here) {
            rows = rows.row(
                "Answer analysis requests",
                Some("Lichess analyses with this computer's engine while KChess is open".into()),
                Switch::new("lichess-engine-serve")
                    .large()
                    .checked(serving)
                    .disabled(busy)
                    .accessibility_label("Answer analysis requests")
                    .on_click(|on, window, cx| {
                        let on = *on;
                        lichess_engines::handle(cx)
                            .update(cx, |engines, cx| engines.serve(on, window, cx));
                    }),
                None,
                palette,
            );
        }
        let registers = register_buttons(&accounts, &reconnect, several, (busy, loading));
        let status = if loading {
            Some("Loading…".into())
        } else if engines.is_empty() {
            Some("None registered".into())
        } else {
            None
        };
        let header = v_flex()
            .gap(space::M)
            .child(
                h_flex()
                    .justify_between()
                    .gap(space::M)
                    .flex_wrap()
                    .child(info("Lichess engines", status, palette))
                    .child(h_flex().gap(space::S).flex_wrap().children(registers)),
            )
            .children(reconnect.iter().map(|account| {
                widgets::reconnect_banner(
                    SharedString::from(format!("lichess-engine-reconnect-{account}")),
                    format!("Connect @{account} again to allow Lichess engines"),
                    false,
                )
            }))
            .when_some(error, |header, error| {
                header.child(
                    div()
                        .text_size(type_scale::CALLOUT)
                        .text_color(palette.error)
                        .child(error),
                )
            });
        Some(rows.card_under(Some(header.into_any_element()), palette))
    }
}
