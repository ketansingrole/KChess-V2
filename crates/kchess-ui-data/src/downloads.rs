use std::time::Duration;

use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::{TablebasePhase, TablebaseProgress};
use kchess_contracts::voice::{Phase, Progress};

use crate::core::{AppCore, ClientEvent, CoreEvent};
use crate::widgets::format_bytes;

pub const SPEECH_CHECK: Duration = Duration::from_secs(2);

pub struct Downloads {
    tablebases: Option<TablebaseProgress>,
    speech: Option<Progress>,
    speech_check: Option<Task<()>>,
    stockfish: bool,
    _heard: Subscription,
}

#[derive(Clone)]
pub struct DownloadsHandle(pub Entity<Downloads>);

impl Global for DownloadsHandle {}

pub fn handle(cx: &mut App) -> Entity<Downloads> {
    if let Some(handle) = cx.try_global::<DownloadsHandle>() {
        return handle.0.clone();
    }
    let events = cx.global::<AppCore>().events.clone();
    let downloads = cx.new(|cx: &mut Context<Downloads>| Downloads {
        tablebases: None,
        speech: None,
        speech_check: None,
        stockfish: false,
        _heard: cx.subscribe(&events, |this, _, event: &ClientEvent, cx| match event {
            ClientEvent::Event(CoreEvent::TablebaseProgress(progress)) => {
                this.heard_tablebases(progress, cx)
            }
            ClientEvent::Event(CoreEvent::VoiceModelProgress(progress)) => {
                this.heard_speech(progress, cx)
            }
            _ => {}
        }),
    });
    cx.set_global(DownloadsHandle(downloads.clone()));
    downloads
}

impl Downloads {
    pub fn tablebases(&self) -> Option<&TablebaseProgress> {
        self.tablebases.as_ref()
    }

    pub fn tablebases_started(&mut self, received: u64, total: u64, cx: &mut Context<Self>) {
        self.tablebases = Some(TablebaseProgress {
            phase: TablebasePhase::Downloading,
            received,
            total,
            message: None,
        });
        cx.notify();
    }

    pub fn tablebases_ended(&mut self, cx: &mut Context<Self>) {
        self.tablebases = None;
        cx.notify();
    }

    fn heard_tablebases(&mut self, progress: &TablebaseProgress, cx: &mut Context<Self>) {
        self.tablebases = (!progress.phase.is_terminal()).then(|| progress.clone());
        cx.notify();
    }

    pub fn tablebases_line(&self) -> Option<(Option<f32>, String)> {
        let progress = self.tablebases.as_ref()?;
        Some(line(progress.received, progress.total))
    }

    pub fn speech(&self) -> Option<&Progress> {
        self.speech.as_ref()
    }

    fn heard_speech(&mut self, progress: &Progress, cx: &mut Context<Self>) {
        self.speech = Some(progress.clone());
        if self.speech_check.is_none() {
            self.speech_check = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(SPEECH_CHECK).await;
                    let status =
                        cx.update(|cx| cx.global::<AppCore>().request(calls::VoiceModelStatus {}));
                    let busy = status.await.is_ok_and(|status| status.busy);
                    if !busy {
                        this.update(cx, |this, cx| this.speech_ended(cx)).ok();
                        return;
                    }
                }
            }));
        }
        cx.notify();
    }

    pub fn speech_ended(&mut self, cx: &mut Context<Self>) {
        self.speech = None;
        self.speech_check = None;
        cx.notify();
    }

    pub fn speech_line(&self) -> Option<(Option<f32>, String)> {
        self.speech.as_ref().map(speech_line)
    }

    pub fn stockfish(&self) -> bool {
        self.stockfish
    }

    pub fn stockfish_started(&mut self, cx: &mut Context<Self>) {
        self.stockfish = true;
        cx.notify();
    }

    pub fn stockfish_ended(&mut self, cx: &mut Context<Self>) {
        self.stockfish = false;
        cx.notify();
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

pub fn speech_line(progress: &Progress) -> (Option<f32>, String) {
    match progress.phase {
        Phase::Checking => (None, "Checking the speech model…".to_string()),
        Phase::Preparing => (None, "Preparing offline speech recognition…".to_string()),
        Phase::Downloading => {
            let total = progress.total.filter(|total| *total > 0);
            (
                total.map(|total| (progress.received as f64 / total as f64).min(1.) as f32),
                format!(
                    "Downloading… {}{}",
                    format_bytes(progress.received as f64),
                    total
                        .map(|total| format!(" of {}", format_bytes(total as f64)))
                        .unwrap_or_default()
                ),
            )
        }
    }
}
