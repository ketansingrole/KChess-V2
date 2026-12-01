//! Settings → My accounts: the Lichess accounts on this
//! computer, connecting another, which one plays online, syncing, and disconnecting.

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::Account;

use super::SettingsPage;
use super::lichess_prefs::adopted;
use crate::accounts::{Accounts, AccountsHandle};
use crate::assets::icon;
use crate::theme::Palette;
use crate::widgets::{self, Look};

/// Ask before disconnecting one's own account or dropping a tracked one.
fn ask_remove(username: String, connected: bool, window: &mut Window, cx: &mut App) {
    let (title, label, text) = if connected {
        (
            "Disconnect your Lichess account?",
            "Disconnect",
            format!(
                "@{username} will be signed out and its synced games removed from this device. Your games on Lichess are not affected."
            ),
        )
    } else {
        (
            "Stop tracking this account?",
            "Stop tracking",
            format!("@{username} and its synced games will be removed from this device"),
        )
    };
    let handle = cx.global::<AccountsHandle>().0.downgrade();
    crate::widgets::confirm_danger(window, cx, title, text, label, move |window, cx| {
        let username = username.clone();
        handle
            .update(cx, |accounts, cx| accounts.remove(username, window, cx))
            .ok();
    });
}

/// Reads `username`'s Lichess preferences, lists what they would change, and applies them on
/// OK; the change's own notice offers Undo.
fn use_lichess_settings(username: String, window: &mut Window, cx: &mut App) {
    let handle = cx.global::<AccountsHandle>().0.clone();
    handle.update(cx, |accounts, cx| {
        accounts.read_lichess_settings(username.clone(), window, cx, move |prefs, window, cx| {
            let (_, changes) = adopted(&prefs, crate::settings::frontend(cx));
            if changes.is_empty() {
                window.push_notification("Your settings already match Lichess", cx);
                return;
            }
            let list: Vec<String> = changes
                .iter()
                .map(|change| format!("{}: {}", change.setting, change.value))
                .collect();
            let list = SharedString::from(list.join("\n"));
            let title = SharedString::from(format!("Use @{username}'s Lichess settings?"));
            let prefs = std::rc::Rc::new(prefs);
            widgets::open_alert_dialog(window, cx, move |dialog, _, _| {
                let prefs = prefs.clone();
                dialog
                    .title(title.clone())
                    .description(list.clone())
                    .ok_text("Apply")
                    .ok_variant(ButtonVariant::Primary)
                    .cancel_text("Cancel")
                    .show_cancel(true)
                    .on_ok(move |_, _, cx| {
                        // Mapped again onto the settings as they are now: one changed while the dialog
                        // was open stays changed unless Lichess's differs.
                        let prefs = (*prefs).clone();
                        crate::settings::change(cx, move |settings| {
                            settings.frontend = adopted(&prefs, &settings.frontend).0;
                        });
                        true
                    })
            });
        });
    });
}

/// An account's initials, `@name` with its badges, and its muted lines (sync state, what it keeps).
fn identity(
    username: &str,
    badges: impl IntoIterator<Item = Option<Div>>,
    lines: impl IntoIterator<Item = String>,
    palette: &Palette,
) -> Div {
    let initials: String = username.chars().take(2).collect::<String>().to_uppercase();
    h_flex()
        .gap(px(12.))
        .min_w_0()
        .child(
            div()
                .size(px(36.))
                .flex_none()
                .rounded_full()
                .bg(palette.accented)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(initials),
        )
        .child(
            v_flex()
                .min_w_0()
                .gap(px(2.))
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(format!("@{username}")),
                        )
                        .children(badges.into_iter().flatten()),
                )
                .children(lines.into_iter().map(|text| {
                    div()
                        .text_size(px(12.))
                        .text_color(palette.text_muted)
                        .child(text)
                })),
        )
}

/// When an account last synced.
fn synced_line(last_synced_at: Option<i64>) -> String {
    last_synced_at
        .map(|at| format!("Last synced {}", crate::game::game_date(at as f64)))
        .unwrap_or_else(|| "Not synced yet".into())
}

/// An account, what it keeps and downloaded, and what can be done with it.
fn account_row(
    account: &Account,
    accounts: &Accounts,
    several: bool,
    active: Option<&str>,
    palette: &Palette,
) -> AnyElement {
    let username = account.username.clone();
    let connected = account.connected;
    let plays = several && active == Some(username.as_str());
    let synced = synced_line(account.last_synced_at);
    let reconnect = connected && accounts.needs_reconnect(&username);
    let details = accounts.details(&username);
    let (games, stored) = accounts.stored(&username);
    let usage = format!(
        "{} games · {} stored · {} downloaded",
        widgets::format_count(games),
        widgets::format_bytes(stored),
        widgets::format_bytes(accounts.downloaded(&username)),
    );
    let busy = accounts.busy;
    let act = {
        let handle_name = username.clone();
        move |run: fn(&mut Accounts, String, &mut Window, &mut Context<Accounts>)| {
            let name = handle_name.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let handle = cx.global::<AccountsHandle>().0.clone();
                handle.update(cx, |accounts, cx| run(accounts, name.clone(), window, cx));
            }
        }
    };
    let remove_name = username.clone();
    h_flex()
        .flex_wrap()
        .justify_between()
        .gap(px(12.))
        .py(px(14.))
        .border_t_1()
        .border_color(palette.border)
        .child(identity(
            &username,
            [
                Some(widgets::badge(
                    if connected { "Connected" } else { "Tracked" },
                    if connected {
                        Look::Success
                    } else {
                        Look::NeutralSoft
                    },
                    palette,
                )),
                plays.then(|| widgets::badge("Plays online", Look::Primary, palette)),
            ],
            details
                .email
                .clone()
                .into_iter()
                .chain([synced, usage])
                .chain(reconnect.then(|| "Reconnect to allow newer features".to_string())),
            palette,
        ))
        .child(
            h_flex()
                .gap(px(8.))
                .when(several && connected && !plays, |row| {
                    row.child(
                        Button::new(SharedString::from(format!("account-activate-{username}")))
                            .ghost()
                            .small()
                            .icon(icon("gamepad-2"))
                            .label("Use for online play")
                            .disabled(busy)
                            .on_click(act(|accounts, name, _, cx| accounts.set_active(&name, cx))),
                    )
                })
                .when(reconnect, |row| {
                    row.child(
                        Button::new(SharedString::from(format!("account-reconnect-{username}")))
                            .primary()
                            .small()
                            .icon(icon("log-in"))
                            .label("Reconnect")
                            .disabled(busy)
                            .on_click(act(|accounts, _, window, cx| accounts.connect(window, cx))),
                    )
                })
                .when(connected, |row| {
                    let name = username.clone();
                    row.child(
                        Button::new(SharedString::from(format!("account-prefs-{username}")))
                            .ghost()
                            .small()
                            .icon(icon("sliders-horizontal"))
                            .label("Use Lichess settings")
                            .disabled(busy)
                            .on_click(move |_, window, cx| {
                                use_lichess_settings(name.clone(), window, cx)
                            }),
                    )
                })
                .when_some(details.kid.filter(|_| connected), |row, kid| {
                    let name = username.clone();
                    row.child(
                        h_flex()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .child(
                                Switch::new(SharedString::from(format!("account-kid-{username}")))
                                    .large()
                                    .checked(kid)
                                    .accessibility_label("Kid mode")
                                    .on_click(move |on, window, cx| {
                                        let (name, on) = (name.clone(), *on);
                                        crate::accounts::handle(cx).update(cx, |accounts, cx| {
                                            accounts.set_kid(name, on, window, cx)
                                        });
                                    }),
                            )
                            .child("Kid mode"),
                    )
                })
                .child(
                    Button::new(SharedString::from(format!("account-sync-{username}")))
                        .outline()
                        .small()
                        .icon(icon("refresh-cw"))
                        .label("Sync")
                        .disabled(accounts.syncing())
                        .on_click(act(|accounts, name, window, cx| {
                            accounts.sync(Some(name), window, cx)
                        })),
                )
                .child(
                    Button::new(SharedString::from(format!("account-remove-{username}")))
                        .ghost()
                        .small()
                        .icon(if connected {
                            icon("unlink")
                        } else {
                            icon("user-minus")
                        })
                        .label(if connected {
                            "Disconnect"
                        } else {
                            "Stop tracking"
                        })
                        .text_color(palette.error)
                        .on_click(move |_, window, cx| {
                            ask_remove(remove_name.clone(), connected, window, cx)
                        }),
                ),
        )
        .into_any_element()
}

impl SettingsPage {
    pub(super) fn accounts(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let handle = cx.global::<AccountsHandle>().0.clone();
        let accounts = handle.read(cx);
        let connected = accounts.connected();
        let active = accounts.active(cx);
        let rows: Vec<Account> = accounts
            .all()
            .iter()
            .filter(|account| account.connected)
            .cloned()
            .collect();
        let several = connected.len() > 1;
        let target = handle.downgrade();
        widgets::card(palette)
            .gap(px(8.))
            .child(
                h_flex().justify_end().child(
                    Button::new("accounts-connect")
                        .when(connected.is_empty(), |button| button.primary())
                        .when(!connected.is_empty(), |button| button.outline())
                        .icon(icon("link"))
                        .label(if connected.is_empty() {
                            "Connect my account"
                        } else {
                            "Connect another account"
                        })
                        .loading(accounts.busy)
                        .disabled(accounts.busy)
                        .on_click(move |_, window, cx| {
                            target
                                .update(cx, |accounts, cx| accounts.connect(window, cx))
                                .ok();
                        }),
                ),
            )
            .when(!connected.is_empty(), |card| {
                card.child(widgets::hint(
                    "To add another account, sign in to it on lichess.org first",
                    palette,
                ))
            })
            .when(connected.is_empty(), |card| {
                card.child(widgets::empty_state(
                    icon("user-x"),
                    "No account connected",
                    None,
                    palette,
                ))
            })
            .children(
                rows.iter().map(|account| {
                    account_row(account, accounts, several, active.as_deref(), palette)
                }),
            )
    }

    /// Chess.com players whose games are synced: add one by name, sync, remove.
    pub(super) fn chesscom_accounts(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let accounts = cx.global::<AccountsHandle>().0.read(cx);
        let players = accounts.chesscom();
        let syncing = accounts.syncing();
        let typed = !self.chesscom_input.read(cx).value().trim().is_empty();
        let rows: Vec<Div> = players
            .iter()
            .map(|player| {
                let username = player.username.clone();
                let (games, stored) = accounts.stored(&format!(
                    "{username}{}",
                    kchess_domain::chesscom::ACCOUNT_SUFFIX
                ));
                let usage = format!(
                    "{} games · {} stored",
                    widgets::format_count(games),
                    widgets::format_bytes(stored),
                );
                let (sync_name, remove_name) = (username.clone(), username.clone());
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .gap(px(12.))
                    .py(px(14.))
                    .border_t_1()
                    .border_color(palette.border)
                    .child(identity(
                        &username,
                        [],
                        [synced_line(player.last_synced_at), usage],
                        palette,
                    ))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(
                                Button::new(SharedString::from(format!(
                                    "chesscom-sync-{username}"
                                )))
                                .outline()
                                .small()
                                .icon(icon("refresh-cw"))
                                .label("Sync")
                                .disabled(syncing)
                                .on_click(
                                    move |_, window, cx| {
                                        let name = sync_name.clone();
                                        crate::accounts::handle(cx).update(cx, |accounts, cx| {
                                            accounts.sync_chesscom(Some(name), window, cx)
                                        });
                                    },
                                ),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "chesscom-remove-{username}"
                                )))
                                .ghost()
                                .small()
                                .icon(icon("user-minus"))
                                .label("Remove")
                                .text_color(palette.error)
                                .on_click(
                                    move |_, window, cx| {
                                        ask_remove_chesscom(remove_name.clone(), window, cx)
                                    },
                                ),
                            ),
                    )
            })
            .collect();
        widgets::card(palette)
            .gap(px(8.))
            .child(widgets::heading("Chess.com", palette))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        div().flex_1().min_w(px(160.)).max_w(px(352.)).child(
                            gpui_kit::component::input::Input::new(&self.chesscom_input)
                                .prefix(icon("user-plus").size(px(16.)))
                                .aria_label("Chess.com username"),
                        ),
                    )
                    .child(
                        Button::new("chesscom-add")
                            .when(players.is_empty(), |button| button.primary())
                            .when(!players.is_empty(), |button| button.outline())
                            .icon(icon("plus"))
                            // gpui-lints: allow(icon_per_label) adds the Chess.com account whose games it syncs
                            .label("Sync games")
                            .tooltip("Downloads the player's public Chess.com games")
                            .loading(syncing && typed)
                            .disabled(!typed || syncing)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add_chesscom(window, cx)),
                            ),
                    ),
            )
            .children(rows)
    }

    /// Add the Chess.com player typed, and empty the field once they are added.
    pub(super) fn add_chesscom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.chesscom_input.read(cx).value().trim().to_string();
        if name.is_empty() || crate::accounts::handle(cx).read(cx).syncing() {
            return;
        }
        let input = self.chesscom_input.downgrade();
        crate::accounts::handle(cx).update(cx, |accounts, cx| {
            accounts.add_chesscom(name, window, cx, move |added, window, cx| {
                if added {
                    input
                        .update(cx, |input, cx| input.set_value("", window, cx))
                        .ok();
                }
            })
        });
    }
}

/// Ask before removing a Chess.com player and their games.
fn ask_remove_chesscom(username: String, window: &mut Window, cx: &mut App) {
    let handle = cx.global::<AccountsHandle>().0.downgrade();
    let description =
        format!("@{username} and their synced games will be removed from this device");
    crate::widgets::confirm_danger(
        window,
        cx,
        "Remove this Chess.com player?",
        description,
        "Remove",
        move |window, cx| {
            let username = username.clone();
            handle
                .update(cx, |accounts, cx| {
                    accounts.remove_chesscom(username, window, cx)
                })
                .ok();
        },
    );
}
