//! Settings → Storage's accounts and housekeeping: what KChess downloaded from Lichess for each
//! account and keeps on this computer, clearing the local scores, and the diagnostics export.

use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::{Account, UsageCell, UsageReport};
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::theme::font;

use super::SettingsPage;
use crate::core::AppCore;
use crate::theme::Palette;
use crate::widgets::{self, Look, format_bytes, format_count};
use kchess_ui::icon;

const DELETE_ALL_DATA: &str = "This signs your accounts out on Lichess and ChatGPT, removes KChess's key from your system's keychain, and deletes your games, databases, studies, puzzle scores, settings and voice history from this computer as KChess quits. It cannot be undone.";

/// One account's line: what it keeps here and what it downloaded.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DataRow {
    pub label: String,
    pub badge: Option<&'static str>,
    pub detail: Option<&'static str>,
    pub stored: f64,
    pub games: f64,
    pub downloaded: f64,
    pub requests: f64,
}

/// One row per account with anything to report, most data first; removed accounts stay listed
/// so past downloads are not hidden, and requests tied to no account have their own row.
pub(crate) fn data_rows(accounts: &[Account], usage: &UsageReport) -> Vec<DataRow> {
    let known = |name: &str| {
        accounts
            .iter()
            .find(|account| account.username.to_lowercase() == name)
    };
    let mut names: Vec<String> = accounts
        .iter()
        .map(|account| account.username.to_lowercase())
        .collect();
    let counted = usage.accounts.iter().map(|(name, _)| name);
    for name in counted.chain(usage.storage.iter().map(|(name, _)| name)) {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    let mut rows: Vec<(bool, DataRow)> = names
        .into_iter()
        .map(|name| {
            let account = known(&name);
            let used = usage
                .accounts
                .get(&name)
                .map(|used| used.total)
                .unwrap_or_default();
            let kept = usage.storage.get(&name).copied().unwrap_or_default();
            let label = if name.is_empty() {
                "App (no account)".to_string()
            } else {
                format!(
                    "@{}",
                    account
                        .map(|account| account.username.as_str())
                        .unwrap_or(&name)
                )
            };
            let badge = match account {
                Some(account) if account.connected => Some("Connected"),
                Some(_) => Some("Friend"),
                None if !name.is_empty() => Some("Removed"),
                None => None,
            };
            (
                account.is_some(),
                DataRow {
                    label,
                    badge,
                    detail: name
                        .is_empty()
                        .then_some("Sign-in and other requests not tied to one account"),
                    stored: (kept.bytes + kept.cache_bytes) as f64,
                    games: kept.games as f64,
                    downloaded: used.bytes_in as f64,
                    requests: used.requests as f64,
                },
            )
        })
        .filter(|(known, row)| {
            *known || row.stored > 0. || row.downloaded > 0. || row.requests > 0.
        })
        .collect();
    rows.sort_by(|(_, a), (_, b)| (b.downloaded + b.stored).total_cmp(&(a.downloaded + a.stored)));
    rows.into_iter().map(|(_, row)| row).collect()
}

/// Every account's total of one of `usage.accounts`' numbers.
fn total(usage: &UsageReport, field: fn(&UsageCell) -> i64) -> f64 {
    usage
        .accounts
        .iter()
        .map(|(_, used)| field(&used.total) as f64)
        .sum()
}

/// A muted line of the usage table.
fn muted(text: String, palette: &Palette) -> Div {
    widgets::caption(text, palette)
}

/// A heading of the usage table.
fn head(text: &'static str, palette: &Palette) -> AnyElement {
    muted(text.into(), palette).into_any_element()
}

/// A number's column of the usage table.
fn number_cell(child: AnyElement) -> Div {
    v_flex()
        .w(px(130.))
        .flex_shrink_0()
        .items_end()
        .child(child)
}

/// A row of the usage table: the account, then what is stored, downloaded and asked.
fn table_row(account: AnyElement, cells: [AnyElement; 3], palette: &Palette) -> Div {
    let [kept, down, count] = cells;
    h_flex()
        .gap(space::M)
        .py(space::S)
        .border_b_1()
        .border_color(palette.border)
        .text_size(font::BODY)
        .child(div().flex_1().min_w_0().child(account))
        .child(number_cell(kept))
        .child(number_cell(down))
        .child(number_cell(count))
}

/// What each account keeps here and downloaded, under the table's headings.
fn usage_table(rows: Vec<DataRow>, palette: &Palette) -> Div {
    v_flex()
        .child(table_row(
            head("Account", palette),
            [
                head("Stored here", palette),
                head("Downloaded", palette),
                head("Requests", palette),
            ],
            palette,
        ))
        .children(rows.into_iter().map(|row| {
            table_row(
                v_flex()
                    .child(
                        h_flex()
                            .gap(space::S)
                            .child(div().font_weight(FontWeight::MEDIUM).child(row.label))
                            .children(
                                row.badge
                                    .map(|badge| widgets::badge(badge, Look::NeutralSoft, palette)),
                            ),
                    )
                    .children(row.detail.map(|detail| muted(detail.into(), palette)))
                    .into_any_element(),
                [
                    v_flex()
                        .items_end()
                        .child(format_bytes(row.stored))
                        .child(muted(
                            widgets::format_counted(row.games, "game", "games"),
                            palette,
                        ))
                        .into_any_element(),
                    div().child(format_bytes(row.downloaded)).into_any_element(),
                    div().child(format_count(row.requests)).into_any_element(),
                ],
                palette,
            )
        }))
}

impl SettingsPage {
    fn ask_reset_usage(window: &mut Window, cx: &mut App) {
        crate::widgets::confirm(
            window,
            cx,
            ButtonVariant::Primary,
            "Reset the data counters?",
            "This only clears the download counts shown here. Your stored games and accounts are not touched.",
            ("Reset", "Cancel"),
            |_, cx| {
                let reset = cx.global::<AppCore>().request(calls::ResetUsage {});
                cx.spawn(async move |cx| {
                    if let Err(cause) = reset.await {
                        crate::log::write(
                            kchess_contracts::Level::Warn,
                            "usage",
                            &format!("Resetting usage failed: {}", cause.message),
                        );
                    }
                    cx.update(|cx| {
                        kchess_ui_app::accounts::handle(cx)
                            .update(cx, |accounts, cx| accounts.refresh(cx))
                    });
                })
                .detach();
            },
        );
    }

    fn ask_clear_runs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            "Clear your local scores?",
            "This deletes the Storm, Streak, Rush and board-training scores and the endgame and lesson progress stored on this computer. Nothing on Lichess is affected.",
            "Clear",
            move |_, cx| {
                this.update(cx, |this, cx| this.clear_runs(cx)).ok();
            },
        );
    }

    fn ask_delete_all_data(window: &mut Window, cx: &mut App) {
        crate::widgets::confirm_danger(
            window,
            cx,
            "Delete all of KChess's data?",
            DELETE_ALL_DATA,
            "Delete all data",
            Self::delete_all_data,
        );
    }

    fn delete_all_data(window: &mut Window, cx: &mut App) {
        let deleting = cx.global::<AppCore>().request(calls::DeleteAllData {});
        window
            .spawn(cx, async move |cx| {
                let deleted = deleting.await;
                cx.update(|window, cx| match deleted {
                    Ok(()) => {
                        window.push_notice(
                            kchess_ui::notice::Notice::warning(
                                "KChess quits now to finish deleting your data",
                            )
                            .title("Data deleted"),
                            cx,
                        );
                        crate::host::quit(cx);
                    }
                    Err(cause) => kchess_ui_app::notifications::error(
                        Some("Could not delete all data"),
                        crate::loading::failure("privacy", &cause),
                        window,
                        cx,
                    ),
                })
                .ok();
            })
            .detach();
    }

    fn clear_runs(&mut self, cx: &mut Context<Self>) {
        self.runs_note = None;
        let clearing = cx
            .global::<AppCore>()
            .request(calls::ClearRuns { kind: None });
        // gpui-lints: allow(unguarded_answer) every answer writes the same note: an earlier one cannot hide a later one
        cx.spawn(async move |this, cx| {
            let cleared = clearing.await;
            this.update(cx, |this, cx| {
                this.runs_note = Some(match cleared {
                    Ok(_) => "Local scores and progress cleared".into(),
                    Err(cause) => {
                        crate::log::write(
                            kchess_contracts::Level::Warn,
                            "settings",
                            &format!("Clearing local scores failed: {}", cause.message),
                        );
                        cause.message.into()
                    }
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The redacted logs and this build's facts, saved where the player chooses (`Diagnostics`).
    fn export_diagnostics(&mut self, cx: &mut Context<Self>) {
        self.exports.exporting = true;
        self.exports.diagnostics_note = None;
        let version = crate::host::version(cx);
        let composing = cx.background_spawn(async move {
            let report = Diagnostics {
                generated_at: crate::dates::rfc3339_millis(jiff::Timestamp::now()),
                session_id: crate::log::session_id(),
                version,
                client: "gpui",
                platform: std::env::consts::OS,
                arch: std::env::consts::ARCH,
                versions: DiagnosticsVersions { app: "gpui" },
                logs: crate::log::read(),
            };
            serde_json::to_string_pretty(&report).unwrap_or_default()
        });
        let name = format!(
            "kchess-diagnostics-{}.json",
            crate::dates::today("%Y-%m-%d")
        );
        let chosen = crate::export::choose_new_path(&name, cx);
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let saved = match chosen.await {
                Some(Ok(path)) => {
                    let text = composing.await;
                    Some(crate::export::write_file(&executor, path, text.into_bytes()).await)
                }
                other => other,
            };
            this.update(cx, |this, cx| {
                this.exports.exporting = false;
                this.exports.diagnostics_note = match saved {
                    Some(Ok(_)) => Some("Diagnostics exported".into()),
                    Some(Err(cause)) => {
                        crate::log::write(
                            kchess_contracts::Level::Warn,
                            "settings",
                            &format!("Diagnostics export failed: {cause}"),
                        );
                        Some(cause.into())
                    }
                    None => None,
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn back_up_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = format!("kchess-settings-{}.json", crate::dates::today("%Y-%m-%d"));
        let chosen = crate::export::choose_new_path(&name, cx);
        let flushed = kchess_ui_app::settings::flush(cx);
        self.exports.backup_task = Some(cx.spawn_in(window, async move |this, cx| {
            let path = match chosen.await {
                Some(Ok(path)) => path,
                Some(Err(cause)) => {
                    this.update(cx, |this, cx| this.backed_up(Err(cause), cx))
                        .ok();
                    return;
                }
                None => return,
            };
            let _ = flushed.await;
            let Ok(export) = this.update(cx, |_, cx| {
                cx.global::<AppCore>().request(calls::SettingsExport {
                    path: kchess_contracts::check::SettingsFilePath(
                        path.to_string_lossy().into_owned(),
                    ),
                })
            }) else {
                return;
            };
            let outcome = export
                .await
                .map(|()| path)
                .map_err(|cause| crate::loading::failure("settings", &cause));
            this.update_in(cx, |this, window, cx| match outcome {
                Ok(path) => {
                    this.exports.backup_note = None;
                    window.push_notice(crate::export::saved_notice("Settings backed up", path), cx);
                    cx.notify();
                }
                Err(cause) => this.backed_up(Err(cause), cx),
            })
            .ok();
        }));
    }

    fn backed_up(&mut self, outcome: Result<(), String>, cx: &mut Context<Self>) {
        self.exports.backup_note = outcome.err().map(SharedString::from);
        cx.notify();
    }

    fn restore_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Restore".into()),
        });
        self.exports.backup_task = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths
                .first()
                .map(|path| path.to_string_lossy().into_owned())
            else {
                return;
            };
            let Ok(import) = this.update(cx, |_, cx| {
                cx.global::<AppCore>().request(calls::SettingsImport {
                    path: kchess_contracts::check::SettingsFilePath(path),
                })
            }) else {
                return;
            };
            let outcome = import.await;
            this.update_in(cx, |this, window, cx| match outcome {
                Ok(_) => {
                    this.exports.backup_note = None;
                    let handle = cx
                        .global::<kchess_ui_app::settings::SettingsHandle>()
                        .0
                        .clone();
                    kchess_ui_app::settings::reload(&handle, cx);
                    window.push_notice("Settings restored", cx);
                    cx.notify();
                }
                Err(cause) => this.backed_up(Err(crate::loading::failure("settings", &cause)), cx),
            })
            .ok();
        }));
    }

    /// What each account keeps here and downloaded from Lichess, with the counters' reset.
    pub(super) fn accounts_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let (rows, usage) = {
            let accounts = kchess_ui_app::accounts::handle(cx);
            let accounts = accounts.read(cx);
            (
                data_rows(accounts.all(), &accounts.usage),
                accounts.usage.clone(),
            )
        };
        let downloaded = total(&usage, |used| used.bytes_in);
        let requests = total(&usage, |used| used.requests);
        let since = usage
            .since
            .and_then(crate::dates::local)
            .map(|date| format!(" since {}", date.strftime("%-m/%-d/%Y")))
            .unwrap_or_default();
        let downloads = format!(
            "{} downloaded from Lichess · {}{since}",
            format_bytes(downloaded),
            widgets::format_counted(requests, "request", "requests")
        );
        widgets::card(palette)
            .gap(space::L)
            .child(
                h_flex()
                    .justify_between()
                    .gap(space::M)
                    .child(
                        v_flex()
                            .gap(space::XXS)
                            .child(widgets::heading("Accounts", palette))
                            .child(
                                div()
                                    .id("storage-downloaded")
                                    .test_support()
                                    .aria_label(downloads.clone())
                                    .child(muted(downloads, palette)),
                            ),
                    )
                    .child(
                        Button::new("data-reset-usage")
                            .outline()
                            .icon(icon("rotate-ccw"))
                            .label("Reset counters")
                            .disabled(requests == 0.)
                            .on_click(|_, window, cx| Self::ask_reset_usage(window, cx)),
                    ),
            )
            .map(|card| {
                if rows.is_empty() {
                    return card.child(widgets::empty_state(
                        icon("database"),
                        "Nothing counted yet",
                        "Each request KChess sends to Lichess or Chess.com is counted here.",
                        palette,
                    ));
                }
                card.child(usage_table(rows, palette))
            })
    }

    /// Clearing the local scores, and the diagnostics export.
    pub(super) fn scores_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        self.rows()
            .row(
                "Local scores",
                self.runs_note.clone(),
                h_flex().child(
                    Button::new("data-clear-runs")
                        .outline()
                        .icon(icon("eraser"))
                        .label("Clear local scores")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.ask_clear_runs(window, cx)),
                        ),
                ),
                None,
                palette,
            )
            .row(
                "Settings backup",
                self.exports.backup_note.clone(),
                h_flex()
                    .gap(space::S)
                    .child(
                        Button::new("data-back-up-settings")
                            .outline()
                            .icon(icon("download"))
                            .label("Back up settings")
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.back_up_settings(window, cx)
                                }),
                            ),
                    )
                    .child(
                        Button::new("data-restore-settings")
                            .outline()
                            .icon(icon("upload"))
                            .label("Restore settings")
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.restore_settings(window, cx)
                                }),
                            ),
                    ),
                None,
                palette,
            )
            .row(
                "Delete all data",
                Some(
                    "Signs out of Lichess and ChatGPT, removes KChess's key from the keychain and deletes everything here".into(),
                ),
                h_flex().child(
                    Button::new("data-delete-all")
                        .outline()
                        .danger()
                        .icon(icon("trash-2"))
                        .label("Delete all data")
                        .on_click(|_, window, cx| Self::ask_delete_all_data(window, cx)),
                ),
                None,
                palette,
            )
            .row(
                "Diagnostics",
                Some(self.exports.diagnostics_note.clone().unwrap_or_else(|| {
                    "Exports logs without tokens, games or account databases".into()
                })),
                h_flex().child(
                    Button::new("data-diagnostics")
                        .outline()
                        .icon(icon("download"))
                        .label("Export diagnostics")
                        .loading(self.exports.exporting)
                        .on_click(cx.listener(|this, _, _, cx| this.export_diagnostics(cx))),
                ),
                None,
                palette,
            )
            .card(palette)
    }
}

#[derive(Default)]
pub(crate) struct Exports {
    pub(crate) diagnostics_note: Option<SharedString>,
    pub(crate) backup_note: Option<SharedString>,
    backup_task: Option<Task<()>>,
    exporting: bool,
}

/// The diagnostics file: this build's facts and the redacted logs.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Diagnostics {
    generated_at: String,
    session_id: &'static str,
    version: String,
    client: &'static str,
    platform: &'static str,
    arch: &'static str,
    versions: DiagnosticsVersions,
    logs: Vec<String>,
}

#[derive(serde::Serialize)]
struct DiagnosticsVersions {
    app: &'static str,
}

#[cfg(test)]
mod tests {
    use super::data_rows;
    use kchess_contracts::types::Account;
    use serde_json::json;

    #[test]
    fn every_account_with_data_gets_a_row_most_first() {
        let account = |username: &str, connected| Account {
            username: username.into(),
            connected,
            last_synced_at: None,
            synced_play_time: None,
            game_alerts: true,
        };
        let accounts = vec![account("Me", true), account("Friend", false)];
        let usage = json!({
            "accounts": {
                "me": { "total": { "bytesIn": 100, "requests": 3 }, "byKind": {} },
                "gone": { "total": { "bytesIn": 5000, "requests": 1 }, "byKind": {} },
                "": { "total": { "bytesIn": 10, "requests": 2 }, "byKind": {} },
                "quiet": { "total": { "bytesIn": 0, "requests": 0 }, "byKind": {} },
            },
            "storage": { "friend": { "games": 4, "bytes": 300, "cacheBytes": 20 } },
            "dbBytes": 0,
        });
        let rows = data_rows(&accounts, &serde_json::from_value(usage).expect("a report"));
        let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, ["@gone", "@Friend", "@Me", "App (no account)"]);
        assert_eq!(rows[0].badge, Some("Removed"));
        assert_eq!(
            (rows[1].badge, rows[1].stored, rows[1].games),
            (Some("Friend"), 320., 4.)
        );
        assert_eq!(rows[2].badge, Some("Connected"));
        assert!(rows[3].detail.is_some());
    }
}
