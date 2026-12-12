use super::*;
use crate::space;
use crate::theme::font;
use crate::theme::font::TextRole as _;
use crate::theme::icon_size;

#[derive(IntoElement)]
pub struct DownloadRow {
    id: ElementId,
    glyph: Icon,
    tint: Option<Hsla>,
    title: SharedString,
    detail: SharedString,
    progress: Option<Option<f32>>,
    error: Option<(&'static str, SharedString)>,
    actions: Vec<AnyElement>,
}

impl DownloadRow {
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

    pub fn tint(mut self, color: Hsla) -> Self {
        self.tint = Some(color);
        self
    }

    pub fn progress(mut self, share: Option<f32>) -> Self {
        self.progress = Some(share);
        self
    }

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
                    .child(div().text_label().child(self.title))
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
