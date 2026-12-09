

/// The motion the widgets draw themselves, stepped on GPUI's test clock.
mod motion {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _,
        TestAppContext, Window, WindowHandle, div, px,
    };

    use super::super::{BANNER_ENTER, FILL_GLIDE, StatusBanner, Tone, progress_bar};
    use crate::icon;
    use crate::theme::{Palette, colors};

    fn start(cx: &mut TestAppContext, reduce: bool) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            cx.set_global(Palette::of(&colors("kchess", &[], false), false));
            cx.set_reduce_motion(reduce);
        });
    }

    /// A 200 px progress bar at a share.
    struct Bar(f32);

    impl Render for Bar {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let palette = *cx.global::<Palette>();
            div()
                .w(px(200.))
                .child(progress_bar("bar", Some(self.0), &palette))
        }
    }

    /// Draw the bar and read how wide its fill is.
    fn fill(window: WindowHandle<Bar>, cx: &mut TestAppContext) -> f32 {
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            f32::from(window.find("progress-fill").bounds().size.width)
        })
        .unwrap()
    }

    fn set(window: WindowHandle<Bar>, share: f32, cx: &mut TestAppContext) {
        window
            .update(cx, |bar, _, cx| {
                bar.0 = share;
                cx.notify();
            })
            .unwrap();
    }

    fn assert_near(actual: f32, expected: f32, what: &str) {
        assert!(
            (actual - expected).abs() < 1.,
            "{what}: {actual} px, not {expected}"
        );
    }

    /// A banner under a 30 px line, easing in or not.
    struct Banner(bool);

    impl Render for Banner {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let banner = StatusBanner::new(Tone::Win, icon("trophy"), "You won".into());
            div()
                .flex()
                .flex_col()
                .w(px(400.))
                .child(div().h(px(30.)))
                .child(if self.0 { banner.enter() } else { banner })
        }
    }

    fn banner_top(window: WindowHandle<Banner>, cx: &mut TestAppContext) -> f32 {
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            f32::from(window.find("status-banner").bounds().top())
        })
        .unwrap()
    }

}
