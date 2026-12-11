use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use gpui_kit::*;
use kchess_contracts::calls::CoreCall;
use kchess_contracts::{CoreError, Level};

use crate::core::{Answer, AppCore, Reads};

type Pending<T> = Pin<Box<dyn Future<Output = Result<T, CoreError>>>>;

type Source<C> = Rc<dyn Fn(C, &App) -> Pending<<C as CoreCall>::Answer>>;

pub struct Live<C: CoreCall> {
    call: C,
    log_area: &'static str,
    value: Option<C::Answer>,
    error: Option<kchess_contracts::said::Said>,
    busy: bool,
    reads: Reads,
    work: Option<Task<()>>,
    source: Source<C>,
    _changes: Option<Subscription>,
}

impl<C> Live<C>
where
    C: CoreCall + Clone + PartialEq,
    C::Answer: PartialEq,
{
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
            log_area: area,
            value: None,
            error: None,
            busy: false,
            reads: Reads::default(),
            work: None,
            source,
            _changes: changes,
        }
    }

    pub fn value(&self) -> Option<&C::Answer> {
        self.value.as_ref()
    }

    pub fn error(&self) -> Option<SharedString> {
        self.error
            .as_ref()
            .map(|error| kchess_ui::text::said(error).into())
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn busy(&self) -> bool {
        self.busy
    }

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
            Err(cause) => self.error = Some(crate::loading::failed(self.log_area, &cause)),
        }
        cx.notify();
    }

    pub fn edit(&mut self, change: impl FnOnce(&mut C::Answer), cx: &mut Context<Self>) {
        self.reads.edited();
        if let Some(value) = &mut self.value {
            change(value);
            cx.notify();
        }
    }

    pub fn adopt(&mut self, value: C::Answer, cx: &mut Context<Self>) {
        self.reads.edited();
        self.error = None;
        self.value = Some(value);
        cx.notify();
    }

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

    pub(crate) fn send<W: CoreCall + Send + 'static>(
        &mut self,
        write: W,
        change: impl FnOnce(&mut C::Answer),
        cx: &mut Context<Self>,
    ) -> Task<Result<W::Answer, CoreError>> {
        self.edit(change, cx);
        let area = self.log_area;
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
