use gpui_kit::*;

type RenderPart<V> = fn(&mut V, &mut Window, &mut Context<V>) -> AnyElement;

pub struct Part<V: 'static> {
    owner: WeakEntity<V>,
    render: RenderPart<V>,
    fill: bool,
    _owner_changed: Subscription,
}

impl<V: 'static> Part<V> {
    pub fn new(render: RenderPart<V>, cx: &mut Context<V>) -> Entity<Self> {
        let owner = cx.entity();
        cx.new(|cx| Part {
            owner: owner.downgrade(),
            render,
            fill: false,
            _owner_changed: cx.observe(&owner, |_, _, cx| cx.notify()),
        })
    }

    pub fn panel(render: RenderPart<V>, cx: &mut Context<V>) -> Entity<Self> {
        let part = Self::new(render, cx);
        part.update(cx, |part, _| part.fill = true);
        part
    }

    pub fn keyed<K: PartialEq + 'static>(
        render: RenderPart<V>,
        inputs: fn(&V, &App) -> K,
        cx: &mut Context<V>,
    ) -> Entity<Self> {
        let owner = cx.entity();
        cx.new(|cx| {
            let mut shown: Option<K> = None;
            Part {
                owner: owner.downgrade(),
                render,
                fill: false,
                _owner_changed: cx.observe(&owner, move |_, owner, cx| {
                    let now = inputs(owner.read(cx), cx);
                    if shown.as_ref() != Some(&now) {
                        shown = Some(now);
                        cx.notify();
                    }
                }),
            }
        })
    }
}

impl<V: 'static> Render for Part<V> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let render = self.render;
        let element = self
            .owner
            // gpui-lints: allow(update_in_render) lends the owner's context to its own drawing
            .update(cx, |owner, cx| render(owner, window, cx))
            .unwrap_or_else(|_| Empty.into_any_element());
        if self.fill {
            div().size_full().child(element).into_any_element()
        } else {
            element
        }
    }
}
