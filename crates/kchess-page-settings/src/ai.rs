//! Settings → AI: connecting a ChatGPT plan, and the model and effort every AI feature uses.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::Select;
use gpui_kit::component::{Disableable as _, IndexPath, Sizable as _};
use gpui_kit::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;

use super::SettingsPage;
use crate::theme::Palette;
use kchess_contracts::types::AiEffort;
use kchess_ui::icon;
use kchess_ui_board::ai::{self, SENT_TO_OPENAI, USAGE_SETTINGS};

/// What the pickers show: the models, and the chosen model and effort.
pub(super) type Shown = (Vec<(String, String)>, Option<String>, AiEffort);

/// The efforts on offer, with their labels.
pub(crate) const EFFORTS: [(AiEffort, kchess_ui::text::Message); 4] = [
    (AiEffort::Auto, text::settings::AUTO),
    (AiEffort::Low, text::settings::LOW),
    (AiEffort::Medium, text::settings::MEDIUM),
    (AiEffort::High, text::settings::HIGH),
];

fn chatgpt_hint(email: Option<String>, connected: bool) -> SharedString {
    match email {
        Some(email) if connected => format!("{email} · {SENT_TO_OPENAI}").into(),
        _ if connected => text::settings::connected_2(SENT_TO_OPENAI).into(),
        _ => text::settings::explain_mistakes_and_puzzles_with_your(SENT_TO_OPENAI).into(),
    }
}

impl SettingsPage {
    /// Puts the account's models and the saved choices into the pickers.
    pub(super) fn sync_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ai = ai::handle(cx);
        let (models, model, effort) = {
            let ai = ai.read(cx);
            (ai.models.clone(), ai.status.model.clone(), ai.status.effort)
        };
        let shown = (models.clone(), model.clone(), effort);
        if self.ai_shown.as_ref() == Some(&shown) {
            return;
        }
        self.ai_shown = Some(shown);
        let items: Vec<SharedString> = models
            .iter()
            .map(|(_, name)| SharedString::from(name.clone()))
            .collect();
        let row = model
            .and_then(|model| models.iter().position(|(slug, _)| *slug == model))
            .or((!models.is_empty()).then_some(0));
        self.ai_model.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_index(row.map(IndexPath::new), window, cx);
        });
        let row = EFFORTS
            .iter()
            .position(|(key, _)| *key == effort)
            .unwrap_or(0);
        self.ai_effort.update(cx, |select, cx| {
            select.set_selected_index(Some(IndexPath::new(row)), window, cx);
        });
    }

    /// Saves what the pickers show.
    pub(super) fn save_ai(&mut self, cx: &mut Context<Self>) {
        let ai = ai::handle(cx);
        let model_row = self
            .ai_model
            .read(cx)
            .selected_index(cx)
            .map(|index| index.row);
        let effort_row = self
            .ai_effort
            .read(cx)
            .selected_index(cx)
            .map(|index| index.row);
        let model = model_row
            .and_then(|row| ai.read(cx).models.get(row))
            .map(|(slug, _)| slug.clone());
        let effort = EFFORTS[effort_row.unwrap_or(0).min(EFFORTS.len() - 1)].0;
        ai.update(cx, |ai, cx| ai.choose(model, effort, cx));
    }

    pub(super) fn ai_section(&self, cx: &Context<Self>, palette: &Palette) -> Div {
        let handle = ai::handle(cx);
        let ai = handle.read(cx);
        let connected = ai.connected();
        let email = ai.status.email.clone();
        let refused = ai.status.effort_refused;
        let busy = ai.busy;
        let connect = handle.clone();
        let disconnect = handle.clone();
        let account = if connected {
            h_flex()
                .gap(space::S)
                .justify_row_end()
                .child(
                    Button::new("ai-usage")
                        .ghost()
                        .small()
                        .label(text::settings::MANAGE_USAGE)
                        .on_click(|_, _, cx| cx.open_url(USAGE_SETTINGS)),
                )
                .child(
                    Button::new("ai-disconnect")
                        .outline()
                        .small()
                        .label(text::settings::DISCONNECT)
                        .on_click(move |_, _, cx| {
                            disconnect.update(cx, |ai, cx| ai.disconnect(cx));
                        }),
                )
                .into_any_element()
        } else {
            Button::new("ai-connect")
                .primary()
                .icon(icon("lightbulb"))
                .label(text::settings::CONTINUE_WITH_CHATGPT)
                .disabled(busy)
                .on_click(move |_, window, cx| {
                    connect.update(cx, |ai, cx| ai.connect(window, cx));
                })
                .into_any_element()
        };
        let hint = chatgpt_hint(email, connected);
        let rows = self
            .rows()
            .row("ChatGPT", Some(hint), account, None, palette);
        if !connected {
            return rows.card(palette);
        }
        rows.row(
            text::settings::MODEL,
            None,
            crate::widgets::setting_field(
                Select::new(&self.ai_model).accessibility_label(text::settings::MODEL),
            ),
            None,
            palette,
        )
        .row(
            text::settings::EFFORT,
            refused.then(|| text::settings::THIS_MODEL_CHOOSES_ITS_OWN_EFFORT.into()),
            crate::widgets::setting_field(
                Select::new(&self.ai_effort)
                    .accessibility_label(text::settings::EFFORT)
                    .disabled(refused),
            ),
            None,
            palette,
        )
        .card(palette)
    }
}

#[cfg(test)]
mod tests {
    use super::chatgpt_hint;

    #[test]
    fn the_chatgpt_row_says_what_goes_to_openai_before_and_after_connecting() {
        for (email, connected) in [
            (None, false),
            (None, true),
            (Some("player@example.org".to_string()), true),
        ] {
            let hint = chatgpt_hint(email, connected);
            assert!(hint.contains("go to OpenAI"), "{hint}");
            assert!(hint.contains("the position, the move"), "{hint}");
        }
        assert!(chatgpt_hint(Some("player@example.org".into()), true).starts_with("player@"));
    }
}
