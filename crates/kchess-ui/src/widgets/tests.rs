#[test]
fn a_count_of_one_takes_the_singular() {
    use super::format_counted;
    assert_eq!(format_counted(1., "request", "requests"), "1 request");
    assert_eq!(format_counted(0., "game", "games"), "0 games");
    assert_eq!(
        format_counted(2048., "request", "requests"),
        "2,048 requests"
    );
}

/// GPUI announces nothing by itself: a move or a result was heard only when the reader went
/// back to the board. Each adapter speaks a live node's text when it changes: macOS its value,
/// Windows and Linux its name.
#[test]
fn a_live_region_is_spoken_on_every_platform() {
    use gpui_kit::{Element as _, accesskit};
    let region = super::live_region("live", "Last move e2–e4 · Black to move");
    assert_eq!(region.a11y_role(), Some(gpui_kit::Role::Status));
    let mut node = accesskit::Node::new(gpui_kit::Role::Status);
    region.write_a11y_info(&mut node);
    assert_eq!(node.live(), Some(accesskit::Live::Polite));
    assert_eq!(node.value(), Some("Last move e2–e4 · Black to move"));
    assert_eq!(node.label(), Some("Last move e2–e4 · Black to move"));
}

/// A clock turns red only in its last ten seconds, when it shows tenths.
#[test]
fn only_the_last_ten_seconds_are_low() {
    assert!(super::low_time("0:09.4"));
    assert!(super::low_time("0:00.0"));
    assert!(!super::low_time("0:10"));
    assert!(!super::low_time("1:05"));
    assert!(!super::low_time("1:00:05"));
    assert!(!super::low_time("2d 4h"));
}

#[test]
fn a_clock_is_spoken_in_minutes_and_seconds() {
    use super::spoken_time;
    assert_eq!(spoken_time("4:12"), "4 minutes 12 seconds");
    assert_eq!(spoken_time("1:00"), "1 minute");
    assert_eq!(spoken_time("0:09.4"), "9.4 seconds");
    assert_eq!(spoken_time("0:00.0"), "0 seconds");
    assert_eq!(spoken_time("1:00:05"), "1 hour 5 seconds");
    assert_eq!(spoken_time("2d 4h"), "2d 4h");
}

/// A list of one page shows that page alone, with no gaps.
#[test]
fn a_single_page_shows_only_itself() {
    use super::{PagerSlot::*, pager_slots};
    assert_eq!(pager_slots(0, 1), vec![Page(0)]);
    // A current page past the end is the last one.
    assert_eq!(pager_slots(7, 1), vec![Page(0)]);
    assert!(pager_slots(0, 0).is_empty());
}

/// A few pages are each shown while they fit beside the current one; a page left out leaves a gap.
#[test]
fn a_few_pages_show_the_ends_and_the_neighbours() {
    use super::{PagerSlot::*, pager_slots};
    assert_eq!(pager_slots(0, 3), vec![Page(0), Page(1), Page(2)]);
    assert_eq!(pager_slots(1, 4), vec![Page(0), Page(1), Page(2), Page(3)]);
    assert_eq!(pager_slots(0, 5), vec![Page(0), Page(1), Gap, Page(4)]);
    assert_eq!(pager_slots(4, 5), vec![Page(0), Gap, Page(3), Page(4)]);
    assert_eq!(
        pager_slots(2, 5),
        vec![Page(0), Page(1), Page(2), Page(3), Page(4)]
    );
    assert_eq!(
        pager_slots(3, 7),
        vec![Page(0), Gap, Page(2), Page(3), Page(4), Gap, Page(6)]
    );
}

/// Thousands of pages keep one short row: the ends, the current page and its neighbours.
#[test]
fn thousands_of_pages_keep_a_short_row() {
    use super::{PagerSlot::*, pager_slots};
    let pages = 225_617;
    assert_eq!(
        pager_slots(0, pages),
        vec![Page(0), Page(1), Gap, Page(pages - 1)]
    );
    assert_eq!(
        pager_slots(4_000, pages),
        vec![
            Page(0),
            Gap,
            Page(3_999),
            Page(4_000),
            Page(4_001),
            Gap,
            Page(pages - 1)
        ]
    );
    assert_eq!(
        pager_slots(pages - 1, pages),
        vec![Page(0), Gap, Page(pages - 2), Page(pages - 1)]
    );
    assert!(pager_slots(usize::MAX - 1, usize::MAX).len() <= 7);
}

/// The range line counts from 1 and stops at the last game.
#[test]
fn the_range_says_which_games_show() {
    use super::page_range;
    assert_eq!(page_range(0, 20, 0), "0 games");
    assert_eq!(page_range(0, 20, 1), "1–1 of 1 game");
    assert_eq!(page_range(1, 20, 45), "21–40 of 45 games");
    assert_eq!(page_range(2, 20, 45), "41–45 of 45 games");
    assert_eq!(
        page_range(50, 20, 4_512_331),
        "1,001–1,020 of 4,512,331 games"
    );
}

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

    /// The core reports a download four times a second: the fill jumped a step at each report.
    /// It now moves there evenly, and a report arriving mid-way carries on from where the fill
    /// is rather than jumping back to the last one's share.
    #[gpui_kit::test]
    fn a_progress_fill_glides_to_each_new_share(cx: &mut TestAppContext) {
        start(cx, false);
        let window = cx.add_window(|_, _| Bar(0.2));
        // A bar that appears part full is drawn there, not swept up from empty.
        assert_near(fill(window, cx), 40., "first frame");
        set(window, 0.6, cx);
        assert_near(fill(window, cx), 40., "as the share changes");
        cx.executor().advance_clock(FILL_GLIDE / 2);
        assert_near(fill(window, cx), 80., "half way");
        cx.executor().advance_clock(FILL_GLIDE / 2);
        assert_near(fill(window, cx), 120., "arrived");
        // Back towards 0.2, then 1.0 half way: from 0.4, not from 0.2 or 0.6.
        set(window, 0.2, cx);
        fill(window, cx);
        cx.executor().advance_clock(FILL_GLIDE / 2);
        assert_near(fill(window, cx), 80., "half way back");
        set(window, 1.0, cx);
        assert_near(fill(window, cx), 80., "turned round");
        cx.executor().advance_clock(FILL_GLIDE / 2);
        assert_near(fill(window, cx), 140., "half way on");
        cx.executor().advance_clock(FILL_GLIDE);
        assert_near(fill(window, cx), 200., "full");
    }

    /// With motion reduced, the fill is at each share as soon as it is reported.
    #[gpui_kit::test]
    fn with_motion_reduced_a_progress_fill_is_at_its_share(cx: &mut TestAppContext) {
        start(cx, true);
        let window = cx.add_window(|_, _| Bar(0.2));
        assert_near(fill(window, cx), 40., "first frame");
        set(window, 0.6, cx);
        assert_near(fill(window, cx), 120., "the frame the share changes");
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

    /// A game's result eases in from 4 px above where it rests, then stays there; a banner that
    /// does not ask to (a puzzle's) is at rest from its first frame.
    #[gpui_kit::test]
    fn a_result_banner_eases_in_and_others_do_not(cx: &mut TestAppContext) {
        start(cx, false);
        let still = cx.add_window(|_, _| Banner(false));
        let rest = banner_top(still, cx);
        let entering = cx.add_window(|_, _| Banner(true));
        assert_near(banner_top(entering, cx), rest - 4., "first frame");
        cx.executor().advance_clock(BANNER_ENTER);
        assert_near(banner_top(entering, cx), rest, "arrived");
        cx.executor().advance_clock(BANNER_ENTER);
        assert_near(banner_top(entering, cx), rest, "stays");
    }

    #[gpui_kit::test]
    fn with_motion_reduced_the_spinner_is_an_hourglass(cx: &mut TestAppContext) {
        start(cx, true);
        assert!(!cx.update(|cx| super::super::Busy::turns(cx)));
        start(cx, false);
        assert!(cx.update(|cx| super::super::Busy::turns(cx)));
    }

    /// With motion reduced, a result banner is at rest from its first frame.
    #[gpui_kit::test]
    fn with_motion_reduced_a_result_banner_is_at_rest(cx: &mut TestAppContext) {
        start(cx, true);
        let still = cx.add_window(|_, _| Banner(false));
        let rest = banner_top(still, cx);
        let entering = cx.add_window(|_, _| Banner(true));
        assert_near(banner_top(entering, cx), rest, "first frame");
    }
}

#[test]
fn a_dialogs_buttons_follow_the_platforms_order() {
    let order = super::platform_order(["Cancel", "Save"]);
    if cfg!(target_os = "windows") {
        assert_eq!(order, ["Save", "Cancel"]);
    } else {
        assert_eq!(order, ["Cancel", "Save"]);
    }
}

#[test]
fn return_cancels_a_danger_alert() {
    use gpui_kit::component::button::ButtonVariant;
    assert!(!super::return_confirms(ButtonVariant::Danger));
    assert!(super::return_confirms(ButtonVariant::Primary));
}

#[test]
fn a_long_list_holds_its_rows_between_a_head_and_a_foot() {
    use super::{fit_long_list, long_list_state};
    let state = long_list_state();
    fit_long_list(&state, 200);
    assert_eq!(state.item_count(), 202);
    fit_long_list(&state, 20);
    assert_eq!(state.item_count(), 22);
    fit_long_list(&state, 0);
    assert_eq!(state.item_count(), 2);
    fit_long_list(&state, 0);
    assert_eq!(state.item_count(), 2);
}
