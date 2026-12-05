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
    /// The latest read's wait for its answer: replaced, the earlier read is dropped.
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
        let source: Source<C> = Rc::new(|call, cx| Box::pin(cx.global::<AppCore>().request(call)));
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
    pub fn with_source(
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
    pub fn busy(&self) -> bool {
        self.busy
    }

    /// The call it keeps answered.
    pub fn call(&self) -> &C {
        &self.call
    }

    /// Answer `call` from now on (another filter, another page): earlier reads no longer count.
    /// The answer shown stays until the new one arrives.
    pub fn set_call(&mut self, call: C, cx: &mut Context<Self>) {
        if call != self.call {
            self.call = call;
            self.refresh(cx);
        }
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
    pub fn send<W: CoreCall + Send + 'static>(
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

    /// However the reads' answers interleave (`SEED=<n>` replays an order), only the latest
    /// read's answer is shown: an earlier read answered late never overwrites it. (Home's first
    /// read of the unfinished game, answering after a later one, once took the saved game's card
    /// away: Linux CI, 2026-11-20.)
    #[gpui_kit::test(iterations = 64)]
    fn only_the_latest_read_is_shown(cx: &mut TestAppContext) {
        let executor = cx.executor();
        let asked = Rc::new(Cell::new(0usize));
        let live = cx.update(|cx| {
            let asked = asked.clone();
            Live::with_source(
                calls::Notifications {},
                "live-test",
                move |_, _| {
                    let n = asked.get();
                    asked.set(n + 1);
                    let delay = executor.simulate_random_delay();
                    Box::pin(async move {
                        delay.await;
                        Ok(vec![entry(&format!("read {n}"))])
                    })
                },
                cx,
            )
        });
        for _ in 0..5 {
            live.update(cx, |live, cx| live.refresh(cx));
        }
        cx.run_until_parked();
        live.read_with(cx, |live, _| {
            assert_eq!(live.value(), Some(&vec![entry("read 5")]));
            assert!(!live.busy());
        });
    }

    /// A change made here while a read is under way: the read's answer, made before the change,
    /// is not shown over it; the profile is read again and that answer is shown.
    #[gpui_kit::test]
    fn a_read_from_before_an_edit_is_read_again(cx: &mut TestAppContext) {
        let profile = Rc::new(RefCell::new(vec![entry("a")]));
        let asked = Rc::new(Cell::new(0usize));
        let (release, wait) = futures::channel::oneshot::channel::<()>();
        let wait = RefCell::new(Some(wait));
        let live = cx.update(|cx| {
            let profile = profile.clone();
            let asked = asked.clone();
            Live::with_source(
                calls::Notifications {},
                "live-test",
                move |_, _| {
                    asked.set(asked.get() + 1);
                    // What the profile held when the read was made.
                    let answer = profile.borrow().clone();
                    let wait = wait.borrow_mut().take();
                    Box::pin(async move {
                        if let Some(wait) = wait {
                            wait.await.ok();
                        }
                        Ok(answer)
                    })
                },
                cx,
            )
        });
        cx.run_until_parked();
        assert_eq!(asked.get(), 1, "the first read waits");
        // The first read is still out: a change is made and written to the profile.
        profile.borrow_mut().push(entry("b"));
        live.update(cx, |live, cx| live.edit(|_| {}, cx));
        release.send(()).ok();
        cx.run_until_parked();
        assert_eq!(asked.get(), 2, "read again after the change");
        live.read_with(cx, |live, _| {
            assert_eq!(live.value(), Some(&vec![entry("a"), entry("b")]));
        });
    }

    /// A failed read is shown and logged; the next read that works clears it and keeps nothing
    /// stale.
    #[gpui_kit::test]
    fn a_failure_shows_until_a_read_works(cx: &mut TestAppContext) {
        let fail = Rc::new(Cell::new(true));
        let before = crate::tests::logged_in("live-test-failure");
        let live = cx.update(|cx| {
            let fail = fail.clone();
            Live::with_source(
                calls::Notifications {},
                "live-test-failure",
                move |_, _| {
                    let failed = fail.get();
                    Box::pin(async move {
                        if failed {
                            Err(CoreError::new("the disk is full"))
                        } else {
                            Ok(vec![entry("a")])
                        }
                    })
                },
                cx,
            )
        });
        cx.run_until_parked();
        live.read_with(cx, |live, _| {
            assert_eq!(live.error().map(|e| e.as_ref()), Some("the disk is full"));
            assert_eq!(live.value(), None);
        });
        assert_eq!(crate::tests::logged_in("live-test-failure"), before + 1);
        fail.set(false);
        live.update(cx, |live, cx| live.refresh(cx));
        cx.run_until_parked();
        live.read_with(cx, |live, _| {
            assert!(live.error().is_none());
            assert_eq!(live.value(), Some(&vec![entry("a")]));
        });
    }

    /// Against a real core: a write made elsewhere (another window, here a plain request) that
    /// the core reports as a profile change reaches the live answer with nothing else asked.
    #[gpui_kit::test]
    fn a_change_made_elsewhere_reaches_the_live_answer(cx: &mut TestAppContext) {
        use crate::core::AppCore;
        use kchess_contracts::types::{NotificationInput, NotificationLink};
        cx.executor().allow_parking();
        let _core = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::tests::start_core_delivering(cx, None)
        });
        let live = cx.update(|cx| Live::new(calls::Notifications {}, "live-test", cx));
        let count =
            |cx: &mut TestAppContext| live.read_with(cx, |live, _| live.value().map(Vec::len));
        wait(cx, "the first read", &|cx| count(cx) == Some(0));
        // Another connection's write: the core announces it as a change of Notifications.
        let write = cx.update(|cx| {
            cx.global::<AppCore>().request(calls::RecordNotification {
                entry: NotificationInput {
                    title: "Your game started".into(),
                    body: String::new(),
                    link: NotificationLink::None,
                    read: false,
                    key: None,
                },
            })
        });
        let written = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        cx.background_spawn({
            let written = written.clone();
            async move {
                write.await.expect("recorded");
                written.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        })
        .detach();
        wait(cx, "the write", &|_| {
            written.load(std::sync::atomic::Ordering::SeqCst)
        });
        // This app's own writes are not announced to it: tell it as another window would be.
        cx.update(|cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(crate::core::ClientEvent::Event(
                    kchess_contracts::events::CoreEvent::ProfileChanged(
                        kchess_contracts::types::ProfileChange {
                            areas: vec![kchess_contracts::types::ProfileArea::Notifications],
                            origin: u64::MAX,
                        },
                    ),
                ))
            });
        });
        wait(cx, "the change shown", &|cx| count(cx) == Some(1));
    }

    /// Steps the app until `ready` holds: the core answers on its own threads.
    fn wait(cx: &mut TestAppContext, what: &str, ready: &dyn Fn(&mut TestAppContext) -> bool) {
        for _ in 0..3000 {
            cx.run_until_parked();
            if ready(cx) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}");
    }

    /// Two writes answered the other way round: the later write's answer shows, and the earlier
    /// one's, arriving after it, does not put back the alerts it left; a read from before them
    /// is not shown either.
    #[gpui_kit::test]
    fn an_earlier_writes_answer_does_not_replace_a_later_ones(cx: &mut TestAppContext) {
        use kchess_contracts::check::LichessId;
        use kchess_contracts::types::BroadcastAlert;
        let alert = |tour: &str| BroadcastAlert {
            tour_id: tour.into(),
            tour_name: tour.into(),
            round_id: None,
            round_name: None,
            told: Vec::new(),
        };
        let script = cx.update(crate::scripted::start);
        let kept = std::sync::Mutex::new(Vec::new());
        script.on::<calls::SetBroadcastAlert>(move |call| {
            let mut kept = kept.lock().expect("the alerts");
            kept.push(alert(&call.tour_id.0));
            Ok(kept.clone())
        });
        let live = cx.update(|cx| {
            Live::with_source(
                calls::BroadcastAlerts {},
                "live-test",
                |_, _| Box::pin(async { Ok(Vec::new()) }),
                cx,
            )
        });
        let held = script.hold::<calls::SetBroadcastAlert>();
        let writes: Vec<_> = ["first", "second"]
            .into_iter()
            .map(|tour| {
                let call = calls::SetBroadcastAlert {
                    tour_id: LichessId(tour.into()),
                    on: true,
                    round_id: None,
                };
                live.update(cx, |live, cx| live.write(call, cx))
            })
            .collect();
        cx.run_until_parked();
        held.release_one(1);
        cx.run_until_parked();
        held.release_one(0);
        cx.run_until_parked();
        for written in writes {
            assert!(futures::executor::block_on(written).is_ok());
        }
        live.read_with(cx, |live, _| {
            assert_eq!(live.value(), Some(&vec![alert("first"), alert("second")]));
        });
    }
}
