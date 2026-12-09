//! A live answer from the core: a read that keeps itself current.
//!
//! A page used to read the profile once, listen for `profile:changed`, read again, number its
//! reads so a late answer could not overwrite a newer one, and read again when its own change
//! raced a read. `Live` does all of that for one typed call whose declaration names the profile
//! areas it reads (`#[reads(..)]` in `core_api!`, `CoreCall::READS`):
//!
//! - it reads when made, again whenever one of those areas changes (another window, the command
//!   line, the core's own work) and after reconnecting to the core;
//! - only the latest read's answer is shown, and a read that started before a change made here
//!   (`edit`, `send`) is read again rather than shown over it;
//! - a write sent through it (`send`) is shown at once by its `edit`, and the profile's own answer
//!   follows, so a refused write puts back what the profile keeps;
//! - a failure is logged under its area and shown (`error`) until a read succeeds.
//!
//! The answer is replaced only when it differs, so observers redraw only for a real change.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use gpui_kit::*;
use kchess_contracts::calls::CoreCall;
use kchess_contracts::{CoreError, Level};

use crate::core::{Answer, AppCore, Reads};

type Pending<T> = Pin<Box<dyn Future<Output = Result<T, CoreError>>>>;

/// Where a live call's reads go: the core, or a test's stand-in.
type Source<C> = Rc<dyn Fn(C, &App) -> Pending<<C as CoreCall>::Answer>>;

pub struct Live<C: CoreCall> {
    call: C,
    /// The log's scope for a failed read or write.
    area: &'static str,
    value: Option<C::Answer>,
    error: Option<SharedString>,
    busy: bool,
    reads: Reads,
    /// The latest read's wait for its answer: replaced, the earlier read is dropped, and with
    /// it the call, which `AppCore::lookup` stops in the core too.
    work: Option<Task<()>>,
    source: Source<C>,
    _changes: Option<Subscription>,
}

impl<C> Live<C>
where
    C: CoreCall + Clone + PartialEq,
    C::Answer: PartialEq,
{
    /// `call`'s answer, read now and again whenever what it reads changes. Its failures are
    /// logged under `area`.
    pub fn new(call: C, area: &'static str, cx: &mut App) -> Entity<Self> {
        const {
            assert!(
                !C::READS.is_empty(),
                "a live call names the profile areas it reads: #[reads(..)] in core_api!"
            );
        }
        let source: Source<C> = Rc::new(|call, cx| Box::pin(cx.global::<AppCore>().lookup(call)));
        let live = cx.new(|cx| {
            let this: WeakEntity<Self> = cx.weak_entity();
            let changes = crate::core::profile_changes(cx, C::READS, move |cx| {
                this.update(cx, |live, cx| live.refresh(cx)).ok();
            });
            Self::made(call, area, source, Some(changes))
        });
        live.update(cx, |live, cx| live.refresh(cx));
        live
    }

    /// A live call whose reads go to `source` and that hears of no change but `refresh`: for the
    /// tests of `Live` itself.
    #[doc(hidden)]
    pub(crate) fn with_source(
        call: C,
        area: &'static str,
        source: impl Fn(C, &App) -> Pending<C::Answer> + 'static,
        cx: &mut App,
    ) -> Entity<Self> {
        let live = cx.new(|_| Self::made(call, area, Rc::new(source), None));
        live.update(cx, |live, cx| live.refresh(cx));
        live
    }

    fn made(call: C, area: &'static str, source: Source<C>, changes: Option<Subscription>) -> Self {
        Self {
            call,
            area,
            value: None,
            error: None,
            busy: false,
            reads: Reads::default(),
            work: None,
            source,
            _changes: changes,
        }
    }

    /// The latest answer; `None` until the first arrives.
    pub fn value(&self) -> Option<&C::Answer> {
        self.value.as_ref()
    }

    /// Why the latest read failed, until one succeeds.
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Whether a read is waiting for its answer.
    #[cfg(any(test, feature = "test-support"))]
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Read again: what it reads changed, or may have.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let read = self.reads.start();
        self.busy = true;
        let answer = (self.source)(self.call.clone(), cx);
        self.work = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |live, cx| live.settle(read, answer, cx))
                .ok();
        }));
    }

    fn settle(
        &mut self,
        read: crate::core::Read,
        answer: Result<C::Answer, CoreError>,
        cx: &mut Context<Self>,
    ) {
        match self.reads.answer(read) {
            Answer::Superseded => return,
            Answer::Again => return self.refresh(cx),
            Answer::Show => {}
        }
        self.busy = false;
        self.work = None;
        match answer {
            Ok(value) => {
                self.error = None;
                if self.value.as_ref() != Some(&value) {
                    self.value = Some(value);
                }
            }
            Err(cause) => self.error = Some(crate::loading::failure(self.area, &cause).into()),
        }
        cx.notify();
    }

    /// Show a change made here at once (`change` edits the answer shown, when there is one): a
    /// read already under way no longer counts, as it may have been answered before the change.
    pub fn edit(&mut self, change: impl FnOnce(&mut C::Answer), cx: &mut Context<Self>) {
        self.reads.edited();
        if let Some(value) = &mut self.value {
            change(value);
            cx.notify();
        }
    }

    /// Show `value`, the profile's own answer as a write made here left it (a write that answers
    /// what it read after writing): reads asked before the write no longer count.
    pub fn adopt(&mut self, value: C::Answer, cx: &mut Context<Self>) {
        self.reads.edited();
        self.error = None;
        self.value = Some(value);
        cx.notify();
    }

    /// Send `write`, whose answer is this call's own as the write left the profile, and show that
    /// answer unless a change was made here since (`edit`, `send`, `adopt`, or a later `write`):
    /// the later change's answer is newer. Two writes answered the other way round once left the
    /// first one's answer shown, without the second's change. Reads asked before it no longer
    /// count. The task answers the write's failure, for whoever shows it; the answer shown stays.
    pub fn write<W>(&mut self, write: W, cx: &mut Context<Self>) -> Task<Result<(), CoreError>>
    where
        W: CoreCall<Answer = C::Answer> + Send + 'static,
    {
        self.reads.edited();
        let since = self.reads.edits();
        let sent = cx.global::<AppCore>().request(write);
        cx.spawn(async move |this, cx| {
            let value = sent.await?;
            this.update(cx, |live, cx| {
                if !live.reads.edited_since(since) {
                    live.adopt(value, cx);
                }
            })
            .ok();
            Ok(())
        })
    }

    /// Send `write`, showing `change` at once, then read the profile's own answer whether the
    /// write worked or not: a refused one puts back what the profile keeps. A failure is logged
    /// under the live call's area; the task answers the write's answer for whoever wants it.
    pub(crate) fn send<W: CoreCall + Send + 'static>(
        &mut self,
        write: W,
        change: impl FnOnce(&mut C::Answer),
        cx: &mut Context<Self>,
    ) -> Task<Result<W::Answer, CoreError>> {
        self.edit(change, cx);
        let area = self.area;
        let sent = cx.global::<AppCore>().request(write);
        cx.spawn(async move |this, cx| {
            let answer = sent.await;
            if let Err(cause) = &answer {
                crate::log::write(Level::Warn, area, &format!("{cause:#}"));
            }
            this.update(cx, |live, cx| live.refresh(cx)).ok();
            answer
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Live;
    use gpui_kit::{AppContext as _, TestAppContext};
    use kchess_contracts::CoreError;
    use kchess_contracts::calls;
    use kchess_contracts::types::NotificationEntry;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    fn entry(id: &str) -> NotificationEntry {
        NotificationEntry {
            id: id.into(),
            at: 0.0,
            title: id.into(),
            body: String::new(),
            link: Default::default(),
            read: false,
            key: None,
        }
    }

    /// Steps the app until `ready` holds: the core answers on its own threads.
    fn wait(cx: &mut TestAppContext, what: &str, ready: &dyn Fn(&mut TestAppContext) -> bool) {
        crate::tests::wait_in_real_time(cx, what, ready);
    }

}
