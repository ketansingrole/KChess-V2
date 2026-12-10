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

use kchess_ui::text;
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};

use futures::channel::oneshot;
use gpui_kit::{App, AppContext as _};
use kchess_contracts::calls::CoreCall;
use kchess_contracts::types::{ProfileArea, ProfileChange};
use kchess_contracts::{CoreError, CoreEvent};
use serde_json::Value;

use crate::core::{AppCore, ClientEvent, CoreBridge, CoreEvents};

/// The connection the scripted core gives this app: the `origin` of its own writes.
pub(crate) const CONNECTION: u64 = 1;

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
        kchess_host::lock(&self.0)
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
        self.on::<C>(move |_| {
            Err(CoreError::new(kchess_contracts::said::Said::data(
                message.clone(),
            )))
        })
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

    /// The answer to `call`: made now, in the order calls are made, and handed over once nothing
    /// holds it.
    pub(crate) fn request<C: CoreCall>(
        &self,
        call: C,
    ) -> impl Future<Output = Result<C::Answer, CoreError>> + Send + 'static + use<C>
    where
        C::Answer: Send,
    {
        let answer = call.made().map(|call| self.answer_made(call));
        async move { answer?.await }
    }

    fn answer_made<C: CoreCall>(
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
                    Err(CoreError::new(kchess_contracts::said::Said::data(
                        text::services::is_not_scripted(C::METHOD),
                    )))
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

    /// How many held answers a caller still waits for: a call whose wait was dropped (a load a
    /// later one superseded, cancelled) no longer does.
    pub fn waiting(&self) -> usize {
        self.script
            .inner()
            .holding
            .get(self.method)
            .map_or(0, |held| {
                held.iter().filter(|release| !release.is_canceled()).count()
            })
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
    use kchess_contracts::calls;
    use kchess_contracts::check::TeamId;

    use super::*;

    fn team_tournaments(id: &str) -> Result<calls::TeamTournaments, CoreError> {
        calls::build(|| {
            Ok(calls::TeamTournaments {
                id: TeamId::new(id)?,
            })
        })
    }

    #[gpui_kit::test]
    fn a_built_call_is_answered_by_its_script_and_a_refused_one_by_its_refusal(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            start(cx)
        });
        script.answer::<calls::TeamTournaments>(Vec::new());
        let core = cx.update(|cx| cx.global::<AppCore>().clone());
        let made = core.request(team_tournaments("open-rooks"));
        let refused = core.request(team_tournaments("open rooks"));
        cx.run_until_parked();
        assert_eq!(futures::executor::block_on(made), Ok(Vec::new()));
        assert_eq!(
            futures::executor::block_on(refused).map_err(|refusal| refusal.to_string()),
            Err("Invalid team.".to_string())
        );
        assert_eq!(script.count::<calls::TeamTournaments>(), 1);
        assert!(script.unscripted().is_empty());
    }
}
