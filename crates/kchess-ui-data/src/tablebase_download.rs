use gpui_kit::*;
use kchess_contracts::types::{TablebasePhase, TablebaseProgress};

use crate::core::{AppCore, ClientEvent, CoreEvent};
use crate::widgets::format_bytes;

pub struct TablebaseDownload {
    progress: Option<TablebaseProgress>,
    _heard: Subscription,
}

#[derive(Clone)]
pub struct TablebaseDownloadHandle(pub Entity<TablebaseDownload>);

impl Global for TablebaseDownloadHandle {}

pub fn handle(cx: &mut App) -> Entity<TablebaseDownload> {
    if let Some(handle) = cx.try_global::<TablebaseDownloadHandle>() {
        return handle.0.clone();
    }
    let events = cx.global::<AppCore>().events.clone();
    let download = cx.new(|cx: &mut Context<TablebaseDownload>| TablebaseDownload {
        progress: None,
        _heard: cx.subscribe(&events, |this, _, event: &ClientEvent, cx| {
            if let ClientEvent::Event(CoreEvent::TablebaseProgress(progress)) = event {
                this.heard(progress, cx);
            }
        }),
    });
    cx.set_global(TablebaseDownloadHandle(download.clone()));
    download
}

impl TablebaseDownload {
    pub fn progress(&self) -> Option<&TablebaseProgress> {
        self.progress.as_ref()
    }

    pub fn started(&mut self, received: u64, total: u64, cx: &mut Context<Self>) {
        self.progress = Some(TablebaseProgress {
            phase: TablebasePhase::Downloading,
            received,
            total,
            message: None,
        });
        cx.notify();
    }

    pub fn ended(&mut self, cx: &mut Context<Self>) {
        self.progress = None;
        cx.notify();
    }

    fn heard(&mut self, progress: &TablebaseProgress, cx: &mut Context<Self>) {
        self.progress = (!progress.phase.is_terminal()).then(|| progress.clone());
        cx.notify();
    }

    pub fn progress_line(&self) -> Option<(Option<f32>, String)> {
        let progress = self.progress.as_ref()?;
        Some(line(progress.received, progress.total))
    }
}

pub fn line(received: u64, total: u64) -> (Option<f32>, String) {
    let share = (total > 0).then(|| (received as f64 / total as f64).min(1.) as f32);
    (
        share,
        format!(
            "Downloading… {} of {}",
            format_bytes(received as f64),
            format_bytes(total as f64)
        ),
    )
}
