use super::*;

pub fn highlighted(
    text: impl Into<SharedString>,
    ranges: &[(usize, usize)],
    palette: &Palette,
) -> StyledText {
    let text = text.into();
    let style = HighlightStyle {
        color: Some(palette.primary),
        font_weight: Some(FontWeight::MEDIUM),
        ..HighlightStyle::default()
    };
    let highlights: Vec<_> = crate::quick_pick::byte_ranges(&text, ranges)
        .into_iter()
        .map(|range| (range, style))
        .collect();
    StyledText::new(text).with_highlights(highlights)
}
