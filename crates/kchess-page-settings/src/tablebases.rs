//! The endgame tablebases as Settings → Storage lists them: what is on disk, or the download's
//! progress, with Download (Resume after a stop), Cancel and Delete. Once on disk they answer the
//! analysis board's tablebase for up to five pieces without a connection.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::{TablebasePhase, TablebaseProgress, TablebaseStatus};
use kchess_ui::text;

use super::{Section, SettingsPage};
use crate::core::AppCore;
use crate::log::ResultExt as _;
use crate::widgets::{self, DownloadRow, format_bytes};
use kchess_ui::icon;

impl SettingsPage {
    /// Read what the profile holds of the tablebases again (Storage was shown): the failure of
    /// the last download or delete is no longer shown.
    pub(super) fn refresh_tablebases(&mut self, cx: &mut Context<Self>) {
        self.tablebase_error = None;
        self.tablebases.update(cx, |status, cx| status.refresh(cx));
    }

    /// What the profile holds of the tablebases (`tablebaseStatus`), as last read.
    pub(super) fn tablebase_status<'a>(&self, cx: &'a App) -> Option<&'a TablebaseStatus> {
        self.tablebases.read(cx).value()
    }

    /// A download's progress, from this window or another.
    pub(super) fn tablebase_progress(
        &mut self,
        progress: &TablebaseProgress,
        cx: &mut Context<Self>,
    ) {
        if progress.phase.is_terminal() {
            self.tablebase_progress = None;
            self.tablebases.update(cx, |status, cx| {
                status.edit(|status| status.busy = false, cx);
                status.refresh(cx);
            });
            if self.section == Section::Storage {
                self.refresh_free_space(cx);
            }
        } else {
            self.tablebase_progress = Some(progress.clone());
        }
        cx.notify();
    }

    fn download_tablebases_with_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let takes = self
            .tablebase_status(cx)
            .map(|status| status.total_bytes.saturating_sub(status.bytes));
        let this = cx.entity().downgrade();
        crate::room::with_room(
            takes,
            text::settings::DOWNLOAD_ANYWAY.as_str(),
            window,
            cx,
            move |_, cx| {
                this.update(cx, |this, cx| this.download_tablebases(cx))
                    .ok();
            },
        );
    }

    fn download_tablebases(&mut self, cx: &mut Context<Self>) {
        let Some(status) = self.tablebase_status(cx) else {
            return;
        };
        let progress = TablebaseProgress {
            phase: TablebasePhase::Downloading,
            received: status.bytes,
            total: status.total_bytes,
            message: None,
        };
        self.tablebase_error = None;
        self.tablebase_progress = Some(progress);
        cx.notify();
        let install = cx.global::<AppCore>().request(calls::TablebaseInstall {});
        cx.spawn(async move |this, cx| {
            let installed = install.await;
            this.update(cx, |this, cx| {
                this.tablebase_progress = None;
                match installed {
                    Ok(status) => this.tablebases_changed(status, cx),
                    Err(cause) => {
                        this.tablebase_error =
                            Some(kchess_ui_app::loading::failed("tablebases", &cause));
                        this.tablebases.update(cx, |status, cx| status.refresh(cx));
                    }
                }
                this.refresh_free_space(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cancel_tablebases(&mut self, cx: &mut Context<Self>) {
        let cancel = cx.global::<AppCore>().request(calls::TablebaseCancel {});
        cx.background_spawn(async move {
            cancel.await.warn_on_err();
        })
        .detach();
    }

    fn ask_delete_tablebases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::settings::DELETE_THE_ENDGAME_TABLEBASES,
            text::settings::ENDGAMES_THEN_NEED_A_CONNECTION_TO,
            text::settings::DELETE,
            move |_, cx| {
                this.update(cx, |this, cx| this.delete_tablebases(cx)).ok();
            },
        );
    }

    fn delete_tablebases(&mut self, cx: &mut Context<Self>) {
        self.tablebase_error = None;
        let delete = cx.global::<AppCore>().request(calls::TablebaseDelete {});
        cx.spawn(async move |this, cx| {
            let deleted = delete.await;
            this.update(cx, |this, cx| {
                match deleted {
                    Ok(status) => this.tablebases_changed(status, cx),
                    Err(cause) => {
                        this.tablebase_error =
                            Some(kchess_ui_app::loading::failed("tablebases", &cause))
                    }
                }
                this.refresh_free_space(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What an install or a delete left: newer than every read asked before it.
    fn tablebases_changed(&mut self, status: TablebaseStatus, cx: &mut Context<Self>) {
        self.tablebases
            .update(cx, |live, cx| live.adopt(status, cx));
    }

    /// The bytes the tablebases take on disk.
    pub(super) fn tablebase_bytes(&self, cx: &App) -> u64 {
        self.tablebase_status(cx).map_or(0, |status| status.bytes)
    }

    /// The tablebases' row: what is on disk, or how far the download has come.
    pub(super) fn tablebase_row(&self, cx: &mut Context<Self>) -> DownloadRow {
        let row = |detail: String| {
            DownloadRow::new(
                "storage-tablebases",
                icon("chess-king"),
                text::settings::ENDGAME_TABLEBASES,
                detail,
            )
            .error(
                "storage-tablebases-error",
                self.tablebase_error
                    .as_ref()
                    .map(|error| text::said(error).into())
                    .or_else(|| self.tablebases.read(cx).error()),
            )
        };
        let Some(status) = self.tablebase_status(cx).cloned() else {
            return row(text::settings::CHECKING.into());
        };
        let busy = self.tablebase_progress.is_some() || status.busy;
        if busy {
            let (received, total) = self
                .tablebase_progress
                .as_ref()
                .map_or((status.bytes, status.total_bytes), |progress| {
                    (progress.received, progress.total)
                });
            let share = (total > 0).then(|| (received as f64 / total as f64).min(1.) as f32);
            return row(text::settings::downloading_of(
                format_bytes(received as f64),
                format_bytes(total as f64),
            ))
            .progress(share)
            .action(
                Button::new("storage-tablebases-cancel")
                    .ghost()
                    .small()
                    .icon(icon("x"))
                    .label(text::CANCEL)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_tablebases(cx))),
            );
        }
        let pieces = text::settings::up_to_pieces(status.pieces);
        let delete = || {
            Button::new("storage-tablebases-delete")
                .ghost()
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(icon("trash-2"))
                .accessibility_label(text::settings::DELETE_THE_ENDGAME_TABLEBASES_2)
                .on_click(cx.listener(|this, _, window, cx| this.ask_delete_tablebases(window, cx)))
        };
        let download =
            |label: &'static str| {
                Button::new("storage-tablebases-download")
                    .outline()
                    .small()
                    .icon(icon("download"))
                    .label(label)
                    .disabled(!crate::network::online(cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.download_tablebases_with_room(window, cx)
                    }))
            };
        if status.installed {
            return row(format!("{pieces} · {}", format_bytes(status.bytes as f64)))
                .action(delete());
        }
        if status.files > 0 {
            return row(text::settings::of_2(
                &pieces,
                format_bytes(status.bytes as f64),
                format_bytes(status.total_bytes as f64),
            ))
            .action(download(text::settings::RESUME.as_str()))
            .action(delete());
        }
        row(format!(
            "{pieces} · {}",
            format_bytes(status.total_bytes as f64)
        ))
        .action(download(text::settings::DOWNLOAD.as_str()))
    }
}
