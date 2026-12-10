//! The engines registered on the connected accounts' Lichess: Settings → Engine lists them and
//! registers, renames, deletes and serves them; the analysis board can analyse with one.

use gpui_kit::{App, AppContext as _, Context, Entity, Global, SharedString, Window};
use kchess_contracts::calls;
use kchess_contracts::check::{LichessEngineId, LichessEngineName, Username};
use kchess_contracts::types::{LichessEngine, LichessEngineChoice, ProfileArea, Reply};
use kchess_ui::notice::PushNotice as _;

use crate::loading::Epoch;

/// An engine and the account it is registered on.
#[derive(Clone, Debug, PartialEq)]
pub struct Registered {
    pub account: String,
    pub engine: LichessEngine,
}

impl Registered {
    pub fn choice(&self) -> LichessEngineChoice {
        LichessEngineChoice {
            account: self.account.clone(),
            id: self.engine.id.clone(),
        }
    }
}

#[derive(Default)]
pub struct LichessEngines {
    /// Every connected account's engines, by account in the accounts' order; `None` until read.
    pub engines: Option<Vec<Registered>>,
    /// The connected accounts whose login lacks the engine permissions.
    pub reconnect: Vec<String>,
    /// This computer answers its engines' analysis requests.
    pub serving: bool,
    /// An action runs.
    pub busy: bool,
    /// Why the list could not be read.
    pub error: Option<SharedString>,
    reads: Epoch,
}

#[derive(Clone)]
pub(crate) struct LichessEnginesHandle(pub Entity<LichessEngines>);

impl Global for LichessEnginesHandle {}

pub fn init(cx: &mut App) {
    let engines = cx.new(|_| LichessEngines::default());
    cx.set_global(LichessEnginesHandle(engines.clone()));
    // Another window registered or deleted one, or an account came or went.
    crate::core::on_profile_change(cx, &[ProfileArea::Engine, ProfileArea::Accounts], {
        let engines = engines.downgrade();
        move |cx| {
            engines
                .update(cx, |engines, cx| {
                    if engines.engines.is_some() {
                        engines.refresh(cx);
                    }
                })
                .ok();
        }
    });
}

pub fn handle(cx: &App) -> Entity<LichessEngines> {
    cx.global::<LichessEnginesHandle>().0.clone()
}

fn say(window: &mut Window, cx: &mut App, message: impl Into<SharedString>) {
    window.push_notice(message.into(), cx);
}

fn reconnect_message(account: &str) -> String {
    format!("Connect @{account} again to allow Lichess engines")
}

impl LichessEngines {
    /// The engine `choice` names, when it is still registered.
    pub fn find(&self, choice: &LichessEngineChoice) -> Option<&Registered> {
        self.engines.as_ref()?.iter().find(|registered| {
            registered.engine.id == choice.id
                && registered.account.eq_ignore_ascii_case(&choice.account)
        })
    }

    /// Reads every connected account's engines and whether this computer serves them.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let accounts = crate::accounts::handle(cx).read(cx).connected();
        let core = cx.global::<crate::core::AppCore>().clone();
        let lists: Vec<_> = accounts
            .iter()
            .map(|account| {
                (
                    account.clone(),
                    core.lookup(calls::build(|| {
                        Ok(calls::LichessEngines {
                            account: Username::new(account.clone())?,
                        })
                    })),
                )
            })
            .collect();
        let serving = core.lookup(calls::LichessEngineServing {});
        let turn = self.reads.start();
        let task = cx.spawn(async move |this, cx| {
            let mut engines = Vec::new();
            let mut reconnect = Vec::new();
            let mut error = None;
            for (account, list) in lists {
                match list.await {
                    Ok(Reply::Done(list)) => {
                        engines.extend(list.into_iter().map(|engine| Registered {
                            account: account.clone(),
                            engine,
                        }))
                    }
                    Ok(Reply::NeedsReconnect) => reconnect.push(account),
                    Err(cause) => error = Some(crate::loading::failure("lichess-engines", &cause)),
                }
            }
            let serving = serving.await;
            this.update(cx, |this, cx| {
                if !this.reads.is_current(turn) {
                    return;
                }
                this.engines = Some(engines);
                this.reconnect = reconnect;
                this.error = error.map(SharedString::from);
                match serving {
                    Ok(serving) => this.serving = serving,
                    Err(cause) => {
                        crate::loading::failure("lichess-engines", &cause);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.reads.hold(task);
    }

    /// Runs an action that answers `Reply<T>`, then reads the list again; `done` takes its
    /// answer.
    fn act<T: Send + 'static>(
        &mut self,
        account: String,
        request: impl std::future::Future<Output = Result<Reply<T>, kchess_contracts::CoreError>>
        + 'static,
        done: impl FnOnce(T, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match answer {
                    Ok(Reply::Done(value)) => done(value, window, cx),
                    Ok(Reply::NeedsReconnect) => say(window, cx, reconnect_message(&account)),
                    Err(cause) => say(
                        window,
                        cx,
                        crate::loading::failure("lichess-engines", &cause),
                    ),
                }
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Registers this computer's engine on `account`'s Lichess; it is served from here.
    pub fn register(&mut self, account: String, window: &mut Window, cx: &mut Context<Self>) {
        let request = cx
            .global::<crate::core::AppCore>()
            .request(calls::build(|| {
                Ok(calls::RegisterLichessEngine {
                    account: Username::new(account.clone())?,
                })
            }));
        self.act(account, request, |_, _, _| {}, window, cx);
    }

    pub fn rename(
        &mut self,
        registered: &Registered,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = cx
            .global::<crate::core::AppCore>()
            .request(calls::build(|| {
                Ok(calls::build(|| {
                    Ok(calls::RenameLichessEngine {
                        account: Username::new(registered.account.clone())?,
                        id: LichessEngineId::new(registered.engine.id.clone())?,
                        name: LichessEngineName::new(name)?,
                    })
                }))
            }));
        self.act(
            registered.account.clone(),
            request,
            |_, _, _| {},
            window,
            cx,
        );
    }

    pub fn delete(&mut self, registered: &Registered, window: &mut Window, cx: &mut Context<Self>) {
        let request = cx
            .global::<crate::core::AppCore>()
            .request(calls::build(|| {
                Ok(calls::build(|| {
                    Ok(calls::DeleteLichessEngine {
                        account: Username::new(registered.account.clone())?,
                        id: LichessEngineId::new(registered.engine.id.clone())?,
                    })
                }))
            }));
        self.act(
            registered.account.clone(),
            request,
            |_, _, _| {},
            window,
            cx,
        );
    }

    /// Starts or stops answering the analysis requests of the engines served here.
    pub fn serve(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let request = cx
            .global::<crate::core::AppCore>()
            .request(calls::ServeLichessEngines { on });
        self.busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match answer {
                    Ok(serving) => this.serving = serving,
                    Err(cause) => say(
                        window,
                        cx,
                        crate::loading::failure("lichess-engines", &cause),
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
