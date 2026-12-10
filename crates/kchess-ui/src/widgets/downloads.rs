//! One thing KChess downloads, as Settings → Storage lists it: its icon, its name and what it
//! holds (or how far its download has come), and its buttons at the row's end. Every download
//! reads the same way there, whichever page also offers it.

use super::*;
use crate::space;
use crate::theme::font;
use crate::theme::icon_size;

#[derive(IntoElement)]
pub struct DownloadRow {
    id: ElementId,
    glyph: Icon,
    /// Its colour where a chart draws it too: the icon's, on a wash of it.
    tint: Option<Hsla>,
    title: SharedString,
    detail: SharedString,
    /// Under way: how far (0 to 1), when that is known.
    progress: Option<Option<f32>>,
    error: Option<(&'static str, SharedString)>,
    actions: Vec<AnyElement>,
}

impl DownloadRow {
    /// `detail` is what it holds and its size, or what a download would take.
    pub fn new(
        id: impl Into<ElementId>,
        glyph: Icon,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) -> Self {
        DownloadRow {
            id: id.into(),
            glyph,
            tint: None,
            title: title.into(),
            detail: detail.into(),
            progress: None,
            error: None,
            actions: Vec::new(),
        }
    }

    /// The colour a chart of the rows draws this one in, so the row is that chart's legend.
    pub fn tint(mut self, color: Hsla) -> Self {
        self.tint = Some(color);
        self
    }

    /// A download runs: a bar shows `share` of it, and the detail says how far in words.
    pub fn progress(mut self, share: Option<f32>) -> Self {
        self.progress = Some(share);
        self
    }

    /// What went wrong the last time, as `id`, announced to a screen reader.
    pub fn error(mut self, id: &'static str, error: Option<SharedString>) -> Self {
        self.error = error.map(|error| (id, error));
        self
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for DownloadRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let label = format!("{}, {}", self.title, self.detail);
        h_flex()
            .id(self.id)
            .test_support()
            .aria_label(label)
            .w_full()
            .gap(space::M)
            .py(space::M_NUDGE)
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .size(px(32.))
                    .items_center()
                    .justify_center()
                    .rounded(radii::BOX)
                    .bg(self.tint.map_or(palette.accented, |color| {
                        crate::theme::tint(color, crate::theme::Tint::Light)
                    }))
                    .child(
                        self.glyph
                            .size(icon_size::MEDIUM)
                            .text_color(self.tint.unwrap_or(palette.text_muted)),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(space::XXS)
                    .child(
                        div()
                            .text_size(font::LARGE)
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.title),
                    )
                    .when_some(self.progress, |column, share| {
                        column
                            .child(progress_bar("download-progress", share, &palette).my(space::XS))
                    })
                    .child(caption(self.detail, &palette))
                    .children(self.error.map(|(id, error)| {
                        div()
                            .id(id)
                            .test_support()
                            .role(Role::Status)
                            .aria_label(error.clone())
                            .text_size(font::SMALL)
                            .text_color(palette.error)
                            .child(error)
                    })),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap(space::XS)
                    .children(self.actions),
            )
    }
}
