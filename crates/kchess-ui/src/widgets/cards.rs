//! Choice and study cards.

use super::*;
use crate::space;
use crate::theme::font;
use crate::theme::icon_size;

/// A select's entry, known by its value: two entries may share a label (a study and an opening).
#[derive(Clone)]
pub struct Choice {
    pub value: SharedString,
    pub label: SharedString,
}

impl gpui_kit::component::searchable_list::SearchableListItem for Choice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &SharedString {
        &self.value
    }
}

impl Choice {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Choice {
        Choice {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// A card's picture.
pub enum CardPicture {
    /// A position as a small board: a still picture, kept from frame to frame until it changes.
    Board(AnyView),
    /// A picture of its own shape, a book's cover say, fitted in whole.
    Image(std::sync::Arc<RenderImage>),
}

/// What a study card shows: a study, an opening or a book as a card in a grid.
#[derive(IntoElement)]
pub struct StudyCard {
    pub id: String,
    pub name: String,
    /// Its picture; a book stands in when there is none.
    pub picture: Option<CardPicture>,
    /// The first detail line (where it is kept, or an opening's code).
    pub location: String,
    /// The second line (its players and event, or an opening's moves).
    pub description: Option<String>,
    /// "Edited 2 days ago".
    pub edited: Option<String>,
    /// Detail rows kept for every card, so cards in a grid line up (3 with dates, 2 without).
    pub rows: usize,
    pub menu: Option<AnyElement>,
    pub action: AnyElement,
    pub width: Pixels,
    /// Clicking its picture or its name opens it.
    pub on_open: OpenHandler,
    /// The words a search found it by (in lower case), lit in its name and second line.
    pub found: Vec<String>,
}

impl RenderOnce for StudyCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        study_card(self, cx.global::<Palette>())
    }
}

/// The corners of a card's picture: the card's own on top, 1px in for its border, and square
/// where the card's text begins. A board shown there takes them (`BoardState::corners`), so its
/// corner squares follow the card's outline.
pub fn card_picture_corners() -> Corners<Pixels> {
    let top = radii::BOX - px(1.);
    Corners {
        top_left: top,
        top_right: top,
        bottom_right: px(0.),
        bottom_left: px(0.),
    }
}

fn study_card(card: StudyCard, palette: &Palette) -> AnyElement {
    let (width, open) = (card.width, card.on_open.clone());
    let open_title = open.clone();
    let words: Vec<&str> = card.found.iter().map(String::as_str).collect();
    let lit = |text: String| {
        let found = crate::quick_pick::found(&text, &words, crate::quick_pick::lower);
        highlighted(text, &found, palette)
    };
    let row = |text: Option<StyledText>| {
        div()
            .h(px(15.))
            .text_size(font::SMALL)
            .text_color(palette.text_muted)
            .truncate()
            .children(text)
    };
    let mut details = vec![
        row(Some(StyledText::new(card.location))),
        row(card.description.map(&lit)),
        row(card.edited.map(StyledText::new)),
    ];
    details.truncate(card.rows);
    v_flex()
        .id(SharedString::from(format!("card-{}", card.id)))
        .w(width)
        .overflow_hidden()
        .border_1()
        .border_color(palette.border)
        .rounded(radii::BOX)
        .bg(palette.elevated)
        .child(
            div()
                .id(SharedString::from(format!("card-picture-{}", card.id)))
                .test_support()
                .role(Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(format!("Open {}", card.name))
                .w_full()
                .aspect_ratio(1.)
                .flex()
                .items_center()
                .justify_center()
                // GPUI does not clip to the card's rounded corners.
                .rounded_t(card_picture_corners().top_left)
                .bg(palette.bg)
                .cursor_pointer()
                .on_click(move |_, window, cx| open(window, cx))
                .child(match card.picture {
                    Some(CardPicture::Board(board)) => {
                        // A still picture: kept from frame to frame until it changes.
                        let mut style = StyleRefinement::default();
                        style.size.width = Some(relative(1.).into());
                        style.size.height = Some(relative(1.).into());
                        div()
                            .size_full()
                            .child(board.cached(style))
                            .into_any_element()
                    }
                    Some(CardPicture::Image(image)) => img(image)
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    None => icon("library-big")
                        .size(icon_size::GIANT)
                        .text_color(palette.text_muted)
                        .into_any_element(),
                }),
        )
        .child(
            v_flex()
                .flex_1()
                .p(space::M)
                .gap(space::S)
                .child(
                    h_flex()
                        .items_start()
                        .gap(space::S)
                        .child(
                            div()
                                .id(SharedString::from(format!("card-name-{}", card.id)))
                                .test_support()
                                .role(Role::Button)
                                .keyboard_focus(palette.primary)
                                .aria_label(card.name.clone())
                                .flex_1()
                                .min_w_0()
                                .min_h(px(44.))
                                .text_size(font::TITLE)
                                .font_weight(FontWeight::MEDIUM)
                                .line_height(relative(1.4))
                                // `-webkit-line-clamp: 2`: a longer name ends in "…".
                                .line_clamp(2)
                                .text_ellipsis()
                                .cursor_pointer()
                                .on_click(move |_, window, cx| open_title(window, cx))
                                .child(lit(card.name)),
                        )
                        .children(card.menu),
                )
                .child(v_flex().gap(space::S).children(details))
                .child(div().mt_auto().pt(space::XS).child(card.action)),
        )
        .into_any_element()
}

/// A grid's last card, the place another goes: an outline as wide as the cards and as tall as
/// their row, naming what it adds.
pub fn add_card(
    id: &'static str,
    label: &'static str,
    width: Pixels,
    palette: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover = palette.elevated;
    v_flex()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .w(width)
        .min_h(px(160.))
        .items_center()
        .justify_center()
        .gap(space::S)
        .rounded(radii::BOX)
        .border_1()
        .border_dashed()
        .border_color(palette.border_accented)
        .text_color(palette.text_muted)
        .cursor_pointer()
        .hover(move |card| card.bg(hover))
        .on_click(on_click)
        .child(icon("plus").size(icon_size::XL))
        .child(
            div()
                .text_size(font::BODY)
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
}
