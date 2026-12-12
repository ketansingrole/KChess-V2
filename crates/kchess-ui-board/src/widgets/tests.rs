use super::{FirstMove, MoveSheet, Palette, moves_list};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Context, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, ScrollDelta, StatefulInteractiveElement as _, Styled as _, TestAppContext, Window, div,
    point, px,
};

struct PageWithMoves;

impl Render for PageWithMoves {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("page")
            .size_full()
            .overflow_y_scroll()
            .child(div().h(px(160.)).child(moves_list(
                "moves",
                MoveSheet {
                    sans: &vec!["e4".to_string(); 100],
                    shown: 1,
                    first: FirstMove::default(),
                },
                "".into(),
                |_, _, _| {},
                None,
                cx.global::<Palette>(),
            )))
            .child(div().h_full())
    }
}

#[gpui_kit::test]
fn scrolling_moves_keeps_the_page_in_place(cx: &mut TestAppContext) {
    let (mut app, _) = crate::testing::Started::scripted(cx);
    let (window, _) = app.open_window(Default::default(), |_, cx| cx.new(|_| PageWithMoves));
    app.cx()
        .update_window(window, |_, window, cx| {
            window.render_frame(cx);
            let top = |window: &Window, id| window.try_find(id).expect("visible").bounds().top();
            let list = top(window, ElementId::from("moves"));
            let row = top(window, ElementId::from(("move", 6usize)));
            window.scroll("moves", ScrollDelta::Pixels(point(px(0.), px(-40.))), cx);
            window.render_frame(cx);
            assert_eq!(top(window, ElementId::from("moves")), list);
            assert!(top(window, ElementId::from(("move", 6usize))) < row);
        })
        .expect("moves window");
}
