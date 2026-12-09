//! Settings → Voice input → Voice history: what voice input heard, how it
//! was read and what the player meant. The point is to find what gets misheard: the weakest
//! words, and the phrases that stood for another move.

use kchess_contracts::calls;
use kchess_ui::space;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::check::VoiceLimit;
use kchess_contracts::types::{VoiceAttempt, VoiceOutcome};
use kchess_ui::notice::PushNotice as _;

use crate::core::AppCore;
use crate::theme::{Palette, radii};
use crate::widgets::{self, Look};
use kchess_ui::icon;

/// Entries read, and shown at first and per Show more.
const LIMIT: usize = 2000;
const SHOWN: usize = 40;
const MORE: usize = 80;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Word {
    pub word: String,
    pub conf: f64,
}

/// One logged phrase (`VoiceAttempt`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub id: f64,
    pub at: f64,
    pub heard: String,
    pub confidence: f64,
    pub words: Vec<Word>,
    pub outcome: VoiceOutcome,
    pub parsed: Option<String>,
    pub expected: Option<String>,
    pub retry_of: Option<f64>,
}

impl From<VoiceAttempt> for Entry {
    fn from(attempt: VoiceAttempt) -> Entry {
        let input = attempt.input;
        Entry {
            id: attempt.id as f64,
            at: attempt.at as f64,
            heard: input.heard,
            confidence: input.confidence,
            words: input
                .words
                .into_iter()
                .map(|word| Word {
                    word: word.word,
                    conf: word.conf,
                })
                .collect(),
            outcome: input.outcome,
            parsed: input.parsed,
            expected: input.expected,
            retry_of: input.retry_of.map(|id| id as f64),
        }
    }
}

/// A phrase that did what was meant.
fn succeeded(outcome: VoiceOutcome) -> bool {
    use VoiceOutcome::*;
    matches!(outcome, Played | Confirmed | Picked | Correct)
}

/// A phrase that missed what was meant. Pending, abandoned and command phrases neither
/// succeeded nor missed.
fn missed(outcome: VoiceOutcome) -> bool {
    use VoiceOutcome::*;
    matches!(outcome, Invalid | Unclear | Wrong | Cancelled | Replaced)
}

fn outcome_label(outcome: VoiceOutcome) -> &'static str {
    match outcome {
        VoiceOutcome::Played => "Played",
        VoiceOutcome::Pending => "Waiting",
        VoiceOutcome::Confirmed => "Confirmed",
        VoiceOutcome::Picked => "Picked",
        VoiceOutcome::Cancelled => "Cancelled",
        VoiceOutcome::Replaced => "Said again",
        VoiceOutcome::Abandoned => "Moved by hand",
        VoiceOutcome::Invalid => "No match",
        VoiceOutcome::Unclear => "Unclear",
        VoiceOutcome::Command => "Command",
        VoiceOutcome::Correct => "Correct",
        VoiceOutcome::Wrong => "Wrong square",
    }
}

fn outcome_look(outcome: VoiceOutcome) -> Look {
    if succeeded(outcome) {
        Look::Success
    } else if matches!(
        outcome,
        VoiceOutcome::Unclear | VoiceOutcome::Cancelled | VoiceOutcome::Replaced
    ) {
        Look::Warning
    } else if missed(outcome) {
        Look::Error
    } else {
        Look::NeutralSoft
    }
}

/// Advice for words that keep scoring low.
fn tip_for(word: &str) -> Option<&'static str> {
    match word {
        "pawn" | "pond" => {
            Some("For pawn moves you can skip the word: just say the square, like “E four”.")
        }
        "b" | "c" | "d" | "e" | "g" => Some(
            "B, C, D, E and G rhyme. The phonetic names (Bravo, Charlie, Delta, Echo, Golf) are much clearer.",
        ),
        "to" | "two" => {
            Some("“To” and “two” sound the same. Leaving “to” out (“E two E four”) works too.")
        }
        _ => None,
    }
}

/// The headline counts.
#[derive(Debug, PartialEq)]
pub(crate) struct Stats {
    pub phrases: usize,
    /// Understood, of the phrases that either succeeded or missed (percent).
    pub rate: u32,
    pub repeats: usize,
    pub unclear: usize,
    pub noise: usize,
}

pub(crate) fn stats(entries: &[Entry]) -> Stats {
    let counted: Vec<&Entry> = entries
        .iter()
        .filter(|entry| succeeded(entry.outcome) || missed(entry.outcome))
        .collect();
    let success = counted
        .iter()
        .filter(|entry| succeeded(entry.outcome))
        .count();
    Stats {
        phrases: entries.len(),
        rate: if counted.is_empty() {
            0
        } else {
            (success as f64 / counted.len() as f64 * 100.).round() as u32
        },
        repeats: entries
            .iter()
            .filter(|entry| entry.retry_of.is_some())
            .count(),
        unclear: entries
            .iter()
            .filter(|entry| entry.outcome == VoiceOutcome::Unclear)
            .count(),
        noise: entries
            .iter()
            .filter(|entry| entry.heard.contains("[unk]"))
            .count(),
    }
}

/// Words by average confidence, weakest first; only words heard a few times say anything.
pub(crate) fn weak_words(entries: &[Entry]) -> Vec<(String, usize, f64)> {
    let mut by_word: HashMap<&str, (f64, usize)> = HashMap::new();
    for word in entries.iter().flat_map(|entry| &entry.words) {
        let item = by_word.entry(word.word.as_str()).or_default();
        item.0 += word.conf;
        item.1 += 1;
    }
    let mut words: Vec<(String, usize, f64)> = by_word
        .into_iter()
        .map(|(word, (sum, count))| (word.to_string(), count, sum / count as f64))
        .filter(|(_, count, conf)| *count >= 2 && *conf < 0.85)
        .collect();
    words.sort_by(|a, b| a.2.total_cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    words.truncate(10);
    words
}

/// Phrases that missed, paired with what the player meant, most frequent first.
pub(crate) fn mishearings(entries: &[Entry]) -> Vec<(String, String, usize)> {
    let mut groups: Vec<(String, String, usize)> = Vec::new();
    for entry in entries {
        let Some(meant) = &entry.expected else {
            continue;
        };
        if !missed(entry.outcome) {
            continue;
        }
        match groups
            .iter_mut()
            .find(|(heard, expected, _)| *heard == entry.heard && expected == meant)
        {
            Some(group) => group.2 += 1,
            None => groups.push((entry.heard.clone(), meant.clone(), 1)),
        }
    }
    // Stable: equal counts keep the newest first, as the entries come.
    groups.sort_by_key(|group| std::cmp::Reverse(group.2));
    groups.truncate(10);
    groups
}

/// A confidence, 0 to 1, in percent.
fn percent(confidence: f64) -> String {
    widgets::format_percent(confidence * 100.)
}

fn when(at: f64) -> String {
    crate::dates::local_format(at, "%b %-d, %-I:%M %p")
}

pub(crate) struct VoiceHistory {
    entries: Vec<Entry>,
    loading: crate::loading::Loading,
    shown: usize,
}

impl VoiceHistory {
    pub(crate) fn new(cx: &mut Context<Self>) -> VoiceHistory {
        let mut history = VoiceHistory {
            entries: Vec::new(),
            loading: Default::default(),
            shown: SHOWN,
        };
        history.load(cx);
        history
    }

    /// The history as stored: a reload (after clearing it, or Refresh) replaces an earlier read
    /// still on its way, which would bring back what was cleared.
    pub(crate) fn load(&mut self, cx: &mut Context<Self>) {
        let read = cx.global::<AppCore>().lookup(calls::VoiceHistory {
            limit: VoiceLimit(LIMIT as u32),
        });
        self.loading.load(
            cx,
            "voice-history",
            |this: &mut Self| &mut this.loading,
            read,
            |this, answer, _| {
                if let Ok(list) = answer {
                    this.entries = list.into_iter().map(Entry::from).collect();
                }
            },
        );
        cx.notify();
    }

    fn export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let document = cx
            .global::<AppCore>()
            .request(calls::VoiceHistoryDocument {});
        cx.spawn_in(window, async move |_, cx| {
            let outcome = match document.await {
                Err(cause) => Some(Err(kchess_ui_app::loading::failure(
                    "voice-history",
                    &cause,
                ))),
                Ok(text) => {
                    let name = format!(
                        "kchess-voice-history-{}.json",
                        crate::dates::today("%Y-%m-%d")
                    );
                    match cx.update(|_, cx| crate::export::save_text(&name, text, cx)) {
                        Ok(saving) => saving.await,
                        Err(_) => None,
                    }
                }
            };
            cx.update(|window, cx| match outcome {
                Some(Ok(path)) => window.push_notice(
                    crate::export::saved_notice("Saved the voice history", path),
                    cx,
                ),
                Some(Err(cause)) => kchess_ui_app::notifications::error(
                    Some("The export failed"),
                    cause,
                    window,
                    cx,
                ),
                None => {}
            })
            .ok();
        })
        .detach();
    }

    fn ask_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            "Clear voice history?",
            "Every logged phrase is deleted. Export it first if you want to keep it.",
            "Clear",
            move |_, cx| {
                this.update(cx, |this, cx| this.clear(cx)).ok();
            },
        );
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        let clearing = cx.global::<AppCore>().request(calls::ClearVoiceHistory {});
        cx.spawn(async move |this, cx| {
            let cleared = clearing.await;
            this.update(cx, |this, cx| match cleared {
                Ok(_) => this.load(cx),
                Err(cause) => {
                    this.loading.failed("voice-history", &cause);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

fn subtitle(text: &'static str, palette: &Palette) -> Div {
    div()
        .text_size(font::BODY)
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.highlighted)
        .child(text)
}

impl VoiceHistory {
    /// The history's heading, with Refresh, Export JSON and Clear.
    fn history_header(&self, empty: bool, palette: &Palette, cx: &Context<Self>) -> Div {
        h_flex()
            .justify_between()
            .gap(space::M)
            .child(widgets::heading("Voice history", palette))
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        Button::new("voice-history-refresh")
                            .ghost()
                            .icon(icon("rotate-cw"))
                            .loading(self.loading.busy())
                            .accessibility_label("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    )
                    .child(
                        Button::new("voice-history-export")
                            .outline()
                            .icon(icon("download"))
                            .label("Export JSON")
                            .disabled(empty)
                            .on_click(cx.listener(|this, _, window, cx| this.export(window, cx))),
                    )
                    .child(
                        Button::new("voice-history-clear")
                            .ghost()
                            .danger()
                            .icon(icon("trash-2"))
                            .label("Clear")
                            .disabled(empty)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.ask_clear(window, cx)),
                            ),
                    ),
            )
    }
}

/// A figure of the history, with what it counts.
fn stat_tile(value: String, label: &'static str, palette: &Palette) -> Div {
    v_flex()
        .flex_1()
        .min_w(px(110.))
        .px(space::M)
        .py(space::S)
        .rounded(radii::BOX)
        .bg(palette.elevated)
        .child(
            div()
                .text_size(font::HEADING)
                .font_weight(FontWeight::MEDIUM)
                .child(value),
        )
        .child(widgets::caption(label, palette))
}

/// How many phrases were said, understood, repeated, unclear or noisy.
fn stat_tiles(entries: &[Entry], palette: &Palette) -> Div {
    let stats = stats(entries);
    h_flex()
        .flex_wrap()
        .gap(space::S)
        .child(stat_tile(stats.phrases.to_string(), "phrases", palette))
        .child(stat_tile(format!("{}%", stats.rate), "understood", palette))
        .child(stat_tile(
            stats.repeats.to_string(),
            "had to repeat",
            palette,
        ))
        .child(stat_tile(stats.unclear.to_string(), "too unclear", palette))
        .child(stat_tile(
            stats.noise.to_string(),
            "with unknown sounds",
            palette,
        ))
}

/// The words least certainly heard, each with a tip where there is one.
fn weak_words_column(entries: &[Entry], palette: &Palette) -> Div {
    let weak = weak_words(entries);
    v_flex()
        .flex_1()
        .min_w(px(260.))
        .gap(space::S)
        .child(subtitle("Least certain words", palette))
        .when(weak.is_empty(), |column| {
            column.child(widgets::caption("No word stands out yet", palette))
        })
        .children(weak.into_iter().map(|(word, count, conf)| {
            v_flex()
                .gap(space::XXS)
                .child(
                    h_flex()
                        .gap(space::S)
                        .text_size(font::BODY)
                        .child(
                            div()
                                .w(px(70.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(word.clone()),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .h(px(6.))
                                .rounded_full()
                                .bg(palette.accented)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(if conf < 0.6 {
                                            palette.error
                                        } else {
                                            palette.primary
                                        })
                                        .w(relative(conf as f32)),
                                ),
                        )
                        .child(widgets::caption(
                            format!("{} · {count}×", percent(conf)),
                            palette,
                        )),
                )
                .children(tip_for(&word).map(|tip| widgets::caption(tip, palette)))
        }))
}

/// What was heard, and the move meant instead.
fn heard_meant_column(entries: &[Entry], palette: &Palette) -> Div {
    let pairs = mishearings(entries);
    v_flex()
        .flex_1()
        .min_w(px(260.))
        .gap(space::S)
        .child(subtitle("Heard → meant", palette))
        .when(pairs.is_empty(), |column| {
            column.child(widgets::caption("No corrections yet", palette))
        })
        .children(pairs.into_iter().map(|(heard, meant, count)| {
            h_flex()
                .gap(space::S)
                .text_size(font::BODY)
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(format!("“{heard}”")),
                )
                .child(
                    icon("arrow-right")
                        .size(icon_size::SMALL)
                        .text_color(palette.text_muted),
                )
                .child(div().font_weight(FontWeight::MEDIUM).child(meant))
                .when(count > 1, |row| {
                    row.child(widgets::caption(format!("{count}×"), palette))
                })
        }))
}

/// A heading of the recent phrases' table.
fn head(text: &'static str, palette: &Palette) -> AnyElement {
    widgets::caption(text, palette).into_any_element()
}

/// A column of the recent phrases' table.
fn column(width: f32) -> Div {
    div().w(px(width)).flex_shrink_0().min_w_0()
}

/// A row of the recent phrases' table: when, heard, read as, meant and the result.
fn history_row(cells: [AnyElement; 5], palette: &Palette) -> Div {
    let [at, heard, parsed, meant, result] = cells;
    h_flex()
        .gap(space::M)
        .py(space::S_NUDGE)
        .border_b_1()
        .border_color(palette.border)
        .text_size(font::BODY)
        .child(column(120.).child(at))
        .child(div().flex_1().min_w_0().child(heard))
        .child(column(110.).child(parsed))
        .child(column(70.).child(meant))
        .child(column(110.).child(result))
}

/// A phrase said lately, its uncertain words marked.
fn entry_row(entry: &Entry, palette: &Palette) -> Div {
    let words: Vec<AnyElement> = if entry.words.is_empty() {
        vec![div().child(entry.heard.clone()).into_any_element()]
    } else {
        entry
            .words
            .iter()
            .map(|word| {
                div()
                    .when(word.conf < 0.6, |word| {
                        word.text_color(palette.error).underline()
                    })
                    .child(word.word.clone())
                    .into_any_element()
            })
            .collect()
    };
    history_row(
        [
            widgets::caption(when(entry.at), palette).into_any_element(),
            h_flex()
                .gap(space::XS)
                .flex_wrap()
                .when(entry.retry_of.is_some(), |cell| {
                    cell.child(
                        icon("repeat")
                            .size(icon_size::SMALL)
                            .text_color(palette.text_muted),
                    )
                })
                .children(words)
                .child(widgets::caption(percent(entry.confidence), palette))
                .into_any_element(),
            div()
                .child(
                    entry
                        .parsed
                        .as_deref()
                        .map_or("—".to_string(), |parsed| parsed.replace('|', " / ")),
                )
                .into_any_element(),
            div()
                .child(entry.expected.clone().unwrap_or_else(|| "—".into()))
                .into_any_element(),
            h_flex()
                .child(widgets::badge(
                    outcome_label(entry.outcome),
                    outcome_look(entry.outcome),
                    palette,
                ))
                .into_any_element(),
        ],
        palette,
    )
}

impl Render for VoiceHistory {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.entries.is_empty();
        let header = self.history_header(empty, &palette, cx);
        let mut card = widgets::card(&palette).gap(space::L).child(header);
        if let Some(error) = self.loading.error() {
            return card.child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error.clone()),
            );
        }
        if empty {
            if !self.loading.busy() {
                card = card.child(widgets::caption(
                    "Nothing yet. Speak a few moves in Play with computer or answer a practice drill by voice, then come back.",
                    &palette,
                ));
            }
            return card;
        }
        let tiles = stat_tiles(&self.entries, &palette);
        let words = weak_words_column(&self.entries, &palette);
        let heard_meant = heard_meant_column(&self.entries, &palette);
        let recent = self
            .entries
            .iter()
            .take(self.shown)
            .map(|entry| entry_row(entry, &palette));
        card.child(tiles)
            .child(
                h_flex()
                    .flex_wrap()
                    .items_start()
                    .gap(space::XXXL)
                    .child(words)
                    .child(heard_meant),
            )
            .child(subtitle("Recent", &palette))
            .child(
                v_flex()
                    .child(history_row(
                        [
                            head("When", &palette),
                            head("Heard", &palette),
                            head("Read as", &palette),
                            head("Meant", &palette),
                            head("Result", &palette),
                        ],
                        &palette,
                    ))
                    .children(recent),
            )
            .when(self.entries.len() > self.shown, |card| {
                card.child(
                    h_flex().child(
                        Button::new("voice-history-more")
                            .ghost()
                            .small()
                            .label("Show more")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.shown += MORE;
                                cx.notify();
                            })),
                    ),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, VoiceOutcome, Word, mishearings, stats, weak_words};

    fn entry(heard: &str, outcome: &str, expected: Option<&str>, words: &[(&str, f64)]) -> Entry {
        Entry {
            id: 0.,
            at: 0.,
            heard: heard.into(),
            confidence: 0.,
            outcome: VoiceOutcome::from_key(outcome).expect("an outcome"),
            parsed: None,
            retry_of: None,
            expected: expected.map(String::from),
            words: words
                .iter()
                .map(|(word, conf)| Word {
                    word: (*word).into(),
                    conf: *conf,
                })
                .collect(),
        }
    }

    #[test]
    fn the_history_finds_weak_words_and_mishearings() {
        let entries = vec![
            entry("e four", "played", Some("e4"), &[("e", 0.5), ("four", 0.9)]),
            entry(
                "b four",
                "invalid",
                Some("e4"),
                &[("b", 0.4), ("four", 0.95)],
            ),
            entry("b four", "wrong", Some("e4"), &[("b", 0.45), ("four", 0.9)]),
            entry("e four [unk]", "unclear", None, &[("e", 0.3)]),
            entry("back", "command", None, &[("back", 0.99)]),
        ];
        let stats = stats(&entries);
        assert_eq!((stats.phrases, stats.unclear, stats.noise), (5, 1, 1));
        // One success among four that either succeeded or missed; commands do not count.
        assert_eq!(stats.rate, 25);
        // “e” averages 0.4 and “b” 0.425; “four” is heard well, and “back” only once.
        let weak = weak_words(&entries);
        assert_eq!(
            weak.iter()
                .map(|(word, ..)| word.as_str())
                .collect::<Vec<_>>(),
            ["e", "b"]
        );
        assert_eq!(mishearings(&entries), [("b four".into(), "e4".into(), 2)]);
    }
}
