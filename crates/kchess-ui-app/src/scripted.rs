//! A scripted core for tests: the app's `AppCore` answered by the test itself, in the call's own
//! types, on GPUI's test executor. No core runs, so nothing answers on another thread or in real
//! time: an answer is ready once the executor runs (`run_until_parked`), and a test decides the
//! order answers and events arrive in (`Script::hold`, `Script::emit`). The crates the app is built
//! from test their pages against it without building the core.
//!
//! A call nobody scripted fails, as a core that cannot answer it would, and is listed in
//! `Script::unscripted`, so a test sees what a page asked that it did not expect. A test starts
//! one (`start`, or `kchess_ui_board::testing::Started::scripted`), says what calls answer
//! (`Script::answer`, `on`, `fail`), drives the page, and reads what was asked (`calls`, `count`).

use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::channel::oneshot;
use gpui_kit::{App, AppContext as _};
use kchess_contracts::calls::CoreCall;
use kchess_contracts::types::{ProfileArea, ProfileChange};
use kchess_contracts::{CoreError, CoreEvent};
use serde_json::Value;

use crate::core::{AppCore, ClientEvent, CoreBridge, CoreEvents};

/// The connection the scripted core gives this app: the `origin` of its own writes.
pub const CONNECTION: u64 = 1;

/// What answers one method: the call in, its answer out.
type Handler<C> = Box<dyn FnMut(C) -> Result<<C as CoreCall>::Answer, CoreError> + Send>;

/// The scripted core a test holds: what each method answers, and what was asked of it. Cloning
/// shares it.
#[derive(Clone, Default)]
pub struct Script(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    /// Each method's handler (a `Handler<C>`), by method.
    handlers: HashMap<&'static str, Box<dyn Any + Send>>,
    /// Every call made, in order: its method and its arguments as the core's checks read them.
    calls: Vec<(&'static str, Vec<Value>)>,
    /// The methods whose answers are held, and the answers held so far, in the order asked.
    holding: HashMap<&'static str, Vec<oneshot::Sender<()>>>,
    /// The methods called that nobody scripted, in order.
    unscripted: Vec<&'static str>,
}

impl Script {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `C`'s calls are answered by `handler`, from now on.
    pub fn on<C: CoreCall>(
        &self,
        handler: impl FnMut(C) -> Result<C::Answer, CoreError> + Send + 'static,
    ) -> &Script {
        let handler: Handler<C> = Box::new(handler);
        self.inner().handlers.insert(C::METHOD, Box::new(handler));
        self
    }

    /// `C`'s calls are answered with `answer`, every time.
    pub fn answer<C: CoreCall>(&self, answer: C::Answer) -> &Script
    where
        C::Answer: Clone + Send,
    {
        self.on::<C>(move |_| Ok(answer.clone()))
    }

    /// `C`'s calls fail with `message`, every time.
    pub fn fail<C: CoreCall>(&self, message: &str) -> &Script {
        let message = message.to_string();
        self.on::<C>(move |_| Err(CoreError::new(message.clone())))
    }

    /// The arguments of every call to `C` so far, in order, as the core's checks read them.
    pub fn calls<C: CoreCall>(&self) -> Vec<Vec<Value>> {
        self.inner()
            .calls
            .iter()
            .filter(|(method, _)| *method == C::METHOD)
            .map(|(_, args)| args.clone())
            .collect()
    }

    /// How many times `C` was called so far.
    pub fn count<C: CoreCall>(&self) -> usize {
        self.inner()
            .calls
            .iter()
            .filter(|(method, _)| *method == C::METHOD)
            .count()
    }

    /// Every method called so far, in order.
    pub fn methods(&self) -> Vec<&'static str> {
        self.inner()
            .calls
            .iter()
            .map(|(method, _)| *method)
            .collect()
    }

    /// The methods called that nobody scripted, in order: each failed.
    pub fn unscripted(&self) -> Vec<&'static str> {
        self.inner().unscripted.clone()
    }

    /// `C`'s answers, made as each call comes, reach the app only once released: a test makes a
    /// later call's answer arrive first, as an answer from the core's threads can on a loaded
    /// machine. Dropping the hold releases what it holds.
    pub fn hold<C: CoreCall>(&self) -> Hold {
        self.inner().holding.entry(C::METHOD).or_default();
        Hold {
            script: self.clone(),
            method: C::METHOD,
        }
    }

    /// The core sends `event`: the app's views hear it as they would the core's.
    pub fn emit(&self, cx: &mut App, event: CoreEvent) {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
    }

    /// Another client of the core changed `areas` of the profile: views reading them read again.
    pub fn changed_elsewhere(&self, cx: &mut App, areas: Vec<ProfileArea>) {
        self.emit(
            cx,
            CoreEvent::ProfileChanged(ProfileChange {
                origin: CONNECTION + 1,
                areas,
            }),
        );
    }

    /// The core was started again (the shared core restarted): views read again what they show.
    pub fn reconnected(&self, cx: &mut App) {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| cx.emit(ClientEvent::Reconnected));
    }

    /// The answer to `call`: made now, in the order calls are made, and handed over once nothing
    /// holds it.
    pub(crate) fn request<C: CoreCall>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + Send + 'static + use<C>
    where
        C::Answer: Send,
    {
        let args = call.checked().unwrap_or_default();
        let (answer, held) = {
            let mut inner = self.inner();
            inner.calls.push((C::METHOD, args));
            let answer = match inner
                .handlers
                .get_mut(C::METHOD)
                .and_then(|handler| handler.downcast_mut::<Handler<C>>())
            {
                Some(handler) => handler(call),
                None => {
                    inner.unscripted.push(C::METHOD);
                    Err(CoreError::new(format!("{} is not scripted", C::METHOD)))
                }
            };
            let held = inner.holding.get_mut(C::METHOD).map(|held| {
                let (release, released) = oneshot::channel();
                held.push(release);
                released
            });
            (answer, held)
        };
        async move {
            if let Some(released) = held {
                // A dropped sender releases it too: the hold or the script went.
                released.await.ok();
            }
            answer
        }
    }
}

/// `Script::hold`'s answers, held until released.
pub struct Hold {
    script: Script,
    method: &'static str,
}

impl Hold {
    /// How many answers are held now.
    pub fn held(&self) -> usize {
        self.script
            .inner()
            .holding
            .get(self.method)
            .map_or(0, Vec::len)
    }

    /// The answer to the `index`th call still held (0 the oldest) reaches the app; later calls
    /// are still held.
    pub fn release_one(&self, index: usize) {
        let release = {
            let mut inner = self.script.inner();
            let held = inner.holding.get_mut(self.method);
            held.filter(|held| index < held.len())
                .map(|held| held.remove(index))
        };
        let release = release.expect("an answer held at that place");
        release.send(()).ok();
    }

    /// Every answer held reaches the app, oldest first, and later calls are answered at once.
    pub fn release(self) {}
}

impl Drop for Hold {
    fn drop(&mut self) {
        let held = self.script.inner().holding.remove(self.method);
        for release in held.into_iter().flatten() {
            release.send(()).ok();
        }
    }
}

/// A scripted core of the test's own, as the app holds its core (`cx.global::<AppCore>()`): what
/// it answers is the test's to say.
pub fn start(cx: &mut App) -> Script {
    let script = Script::default();
    let core = AppCore {
        bridge: Arc::new(CoreBridge::scripted(script.clone())),
        events: cx.new(|_| CoreEvents),
    };
    cx.set_global(core);
    script
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use kchess_contracts::calls::{self, CoreCall as _};
    use kchess_contracts::types::{ProfileArea, UsageReport};

    use crate::core::{AppCore, ClientEvent, CoreEvent};

    fn usage(db_bytes: u64) -> UsageReport {
        UsageReport {
            db_bytes,
            ..UsageReport::default()
        }
    }

    /// A scripted call is answered in its own type once the executor runs, and is recorded.
    #[gpui_kit::test]
    fn a_scripted_call_is_answered_and_recorded(cx: &mut TestAppContext) {
        let script = cx.update(super::start);
        script.answer::<calls::Usage>(usage(1));
        let answer = cx.update(|cx| cx.global::<AppCore>().request(calls::Usage {}));
        let answer = cx.foreground_executor().block_test(answer);
        assert_eq!(answer.ok(), Some(usage(1)));
        assert_eq!(script.count::<calls::Usage>(), 1);
        assert!(script.unscripted().is_empty());
    }

    /// A call nobody scripted fails and is listed, so a test sees what it did not expect.
    #[gpui_kit::test]
    fn an_unscripted_call_fails_and_is_listed(cx: &mut TestAppContext) {
        let script = cx.update(super::start);
        let answer = cx.update(|cx| cx.global::<AppCore>().request(calls::Usage {}));
        let answer = cx.foreground_executor().block_test(answer);
        assert!(answer.is_err());
        assert_eq!(script.unscripted(), [calls::Usage::METHOD]);
    }

    /// A held answer comes only once released, after a later call's: the order a loaded machine
    /// can give, made on purpose and the same every run.
    #[gpui_kit::test]
    fn a_held_answer_arrives_after_a_later_one(cx: &mut TestAppContext) {
        use std::sync::{Arc, Mutex};
        let script = cx.update(super::start);
        let mut asked = 0;
        script.on::<calls::Usage>(move |_| {
            asked += 1;
            Ok(usage(asked))
        });
        let hold = script.hold::<calls::Usage>();
        let order = Arc::new(Mutex::new(Vec::new()));
        for _ in 0..2 {
            let answer = cx.update(|cx| cx.global::<AppCore>().request(calls::Usage {}));
            let order = Arc::clone(&order);
            cx.executor()
                .spawn(async move {
                    let answer = answer.await.ok();
                    order.lock().unwrap().push(answer);
                })
                .detach();
        }
        cx.run_until_parked();
        assert_eq!(hold.held(), 2);
        assert!(order.lock().unwrap().is_empty());
        hold.release_one(1);
        cx.run_until_parked();
        hold.release();
        cx.run_until_parked();
        let order = order.lock().unwrap();
        assert_eq!(*order, [Some(usage(2)), Some(usage(1))]);
    }

    /// An event the script sends reaches the views subscribed to the core's events.
    #[gpui_kit::test]
    fn an_emitted_event_reaches_subscribers(cx: &mut TestAppContext) {
        use std::cell::Cell;
        use std::rc::Rc;
        let script = cx.update(super::start);
        let heard = Rc::new(Cell::new(0));
        let _subscription = cx.update(|cx| {
            let events = cx.global::<AppCore>().events.clone();
            let heard = Rc::clone(&heard);
            cx.subscribe(&events, move |_, event: &ClientEvent, _| {
                if let ClientEvent::Event(CoreEvent::ProfileChanged(change)) = event {
                    assert_eq!(change.areas, [ProfileArea::DesktopSettings]);
                    heard.set(heard.get() + 1);
                }
            })
        });
        cx.update(|cx| script.changed_elsewhere(cx, vec![ProfileArea::DesktopSettings]));
        assert_eq!(heard.get(), 1);
    }
}
