use gpui_kit::*;
use kchess_contracts::types::{ProfileArea, TablebasePhase, TablebaseProgress};
use kchess_contracts::voice::{Phase, Progress};

use crate::core::{AppCore, ClientEvent, CoreEvent};
use crate::widgets::format_bytes;
use kchess_ui::text;

pub struct Downloads {
    tablebases: Option<TablebaseProgress>,
    speech: Option<Progress>,
    stockfish: bool,
    _heard: Subscription,
    _speech_changed: Subscription,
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
        stockfish: false,
        _speech_changed: speech_changed(cx),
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
        cx.notify();
    }

    pub fn speech_ended(&mut self, cx: &mut Context<Self>) {
        self.speech = None;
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

fn speech_changed(cx: &mut Context<Downloads>) -> Subscription {
    let downloads = cx.entity().downgrade();
    crate::core::profile_changes(cx, &[ProfileArea::VoiceModel], move |cx| {
        downloads
            .update(cx, |downloads, cx| downloads.speech_ended(cx))
            .ok();
    })
}

pub fn line(received: u64, total: u64) -> (Option<f32>, String) {
    let share = (total > 0).then(|| (received as f64 / total as f64).min(1.) as f32);
    (
        share,
        text::settings::downloading_of(format_bytes(received as f64), format_bytes(total as f64)),
    )
}

pub fn speech_line(progress: &Progress) -> (Option<f32>, String) {
    match progress.phase {
        Phase::Checking => (None, text::settings::CHECKING_THE_SPEECH_MODEL.to_string()),
        Phase::Preparing => (
            None,
            text::settings::PREPARING_OFFLINE_SPEECH_RECOGNITION.to_string(),
        ),
        Phase::Downloading => {
            let total = progress.total.filter(|total| *total > 0);
            (
                total.map(|total| (progress.received as f64 / total as f64).min(1.) as f32),
                match total {
                    Some(total) => text::settings::downloading_of(
                        format_bytes(progress.received as f64),
                        format_bytes(total as f64),
                    ),
                    None => text::settings::downloading(format_bytes(progress.received as f64)),
                },
            )
        }
    }
}
