//! A part of a view drawn as a cached view of its own.
//!
//! GPUI redraws a view when it is notified and also when any view inside it is: a board sliding a
//! piece, or a clock ticking, redraws the page and the shell around it, and their whole trees are
//! built and laid out again. A `Part` holds a slice of its owner's render (the shell's sidebar, a
//! page's panel) and is embedded with `AnyView::cached`. It redraws when its owner is notified
//! (the owner's own state changed), when a view inside it is, or when the windows refresh
//! (settings, preferences); while the owner only redraws for a view beside it, the part's last
//! frame, layout included, is reused.

use gpui_kit::*;

type RenderPart<V> = fn(&mut V, &mut Window, &mut Context<V>) -> AnyElement;

pub struct Part<V: 'static> {
    owner: WeakEntity<V>,
    render: RenderPart<V>,
    /// Whether the part fills the slot it is cached in (`Part::panel`).
    fill: bool,
    _owner_changed: Subscription,
}

impl<V: 'static> Part<V> {
    /// A part of the view `cx` belongs to, drawn by `render`, drawn again whenever its owner is
    /// notified.
    pub fn new(render: RenderPart<V>, cx: &mut Context<V>) -> Entity<Self> {
        let owner = cx.entity();
        cx.new(|cx| Part {
            owner: owner.downgrade(),
            render,
            fill: false,
            _owner_changed: cx.observe(&owner, |_, _, cx| cx.notify()),
        })
    }

    /// A part as `new`, drawn across the whole slot it is cached in. A cached view is laid out
    /// alone in its slot, so a panel sized for a flex row (`flex_1`, a minimum and a maximum
    /// width) would take its content's width instead: long engine lines pushed the analysis
    /// panel past the window's edge.
    pub fn panel(render: RenderPart<V>, cx: &mut Context<V>) -> Entity<Self> {
        let part = Self::new(render, cx);
        part.update(cx, |part, _| part.fill = true);
        part
    }

    /// A part drawn again when its owner is notified only if `inputs`, everything `render`
    /// shows of the owner and the models it reads, changed. A notification that changes none of
    /// them (a model only the page shows, a redraw of the owner for another part) reuses the
    /// part's last frame. `inputs` must cover all of `render`'s reads that are not settings or
    /// the window's size, which refresh the window.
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
        // The owner draws its part with its own context, as its `render` would: no state changes.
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

#[cfg(test)]
mod tests {}
