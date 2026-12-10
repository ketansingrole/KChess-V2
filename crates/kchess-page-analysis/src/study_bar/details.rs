//! The game's details dialog: its players, event, date and result, edited in place.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_domain::pgn::tag;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use crate::AnalysisPage;
use crate::theme::Palette;
use kchess_contracts::types::GameResult;

/// The Result menu's choices, in its order.
const RESULTS: [GameResult; 4] = [
    GameResult::Unknown,
    GameResult::WhiteWins,
    GameResult::BlackWins,
    GameResult::Draw,
];

/// The game's details (`Game details…`): its players, event, date and result, edited in place.
pub(super) struct GameDetails {
    fields: Vec<(&'static str, text::Message, Entity<InputState>)>,
    result: Entity<SelectState<Vec<SharedString>>>,
    _subscriptions: Vec<Subscription>,
}

impl GameDetails {
    pub(super) fn new(
        analysis: Entity<AnalysisPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        let fields: Vec<_> = [
            (tag::WHITE, text::SIDE_WHITE, ""),
            (tag::BLACK, text::SIDE_BLACK, ""),
            (tag::EVENT, text::analysis::EVENT, ""),
            (tag::DATE, text::analysis::DATE, "YYYY.MM.DD"),
        ]
        .into_iter()
        .map(|(key, label, placeholder)| {
            let value = analysis.read(cx).header(key);
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            });
            let target = analysis.clone();
            subscriptions.push(
                cx.subscribe(&input, move |_, input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        let value = input.read(cx).value().to_string();
                        target.update(cx, |analysis, cx| analysis.set_header(key, &value, cx));
                    }
                }),
            );
            (key, label, input)
        })
        .collect();
        let current = analysis.read(cx).header(tag::RESULT);
        let chosen = RESULTS
            .iter()
            .position(|result| result.as_str() == current)
            .unwrap_or(0);
        let result = cx.new(|cx| {
            SelectState::new(
                RESULTS
                    .iter()
                    .map(|result| SharedString::new_static(result.as_str()))
                    .collect(),
                Some(gpui_kit::component::IndexPath::new(chosen)),
                window,
                cx,
            )
        });
        let target = analysis.clone();
        subscriptions.push(cx.subscribe(
            &result,
            move |_, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    let value = value.to_string();
                    target.update(cx, |analysis, cx| {
                        analysis.set_header(tag::RESULT, &value, cx)
                    });
                }
            },
        ));
        GameDetails {
            fields,
            result,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for GameDetails {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let field = |label: text::Message, control: AnyElement| {
            v_flex()
                .flex_1()
                .gap(space::S)
                .child(
                    div()
                        .text_size(font::LARGE)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.highlighted)
                        .child(label),
                )
                .child(control)
        };
        let mut cells: Vec<AnyElement> = self
            .fields
            .iter()
            .map(|(_, label, input)| {
                field(
                    *label,
                    Input::new(input).aria_label(*label).into_any_element(),
                )
                .into_any_element()
            })
            .collect();
        cells.push(
            field(
                text::analysis::RESULT,
                Select::new(&self.result)
                    .accessibility_label(text::analysis::RESULT)
                    .into_any_element(),
            )
            .into_any_element(),
        );
        let mut rows = Vec::new();
        let mut cells = cells.into_iter().peekable();
        while cells.peek().is_some() {
            let row: Vec<AnyElement> = cells.by_ref().take(2).collect();
            let alone = row.len() == 1;
            rows.push(
                h_flex()
                    .gap(space::M)
                    .items_start()
                    .children(row)
                    .when(alone, |row| row.child(div().flex_1())),
            );
        }
        v_flex().gap(space::M).children(rows)
    }
}
