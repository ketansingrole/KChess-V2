//! What one declaration of a core method (`core_api!`, in `core_api.rs`) is made into, and the
//! pieces the generated code shares: argument checks, the assistance gate, the method table.

use std::future::Future;
use std::pin::Pin;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::core_api::CoreApi;
use crate::error::{CoreError, ErrorKind};
use crate::types::{Assistance, ProfileArea};

/// A future a core in this process answers with.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// One core method as a typed call.
pub trait CoreCall: Send + Sized + 'static {
    /// The method's name, as `CoreApi` lists it.
    const METHOD: &'static str;
    /// What the method answers.
    type Answer: DeserializeOwned + Send + 'static;
    /// The parts of the profile its answer is read from: once one changes, the answer may be
    /// out of date (`#[reads(..)]`). Empty for a method whose answer no profile change outdates.
    const READS: &'static [ProfileArea] = &[];
    type Made: CoreCall<Answer = Self::Answer>;
    fn made(self) -> Result<Self::Made, CoreError>;
    /// The arguments, in the method's order; an error when one cannot be written as JSON.
    fn args(self) -> Result<Vec<Value>, CoreError>;
    /// The arguments as the checks read them, written from their types as values, with no JSON
    /// text between: what `self.args()` sends.
    fn checked(&self) -> Result<Vec<Value>, CoreError>;
    /// Runs the call on `api` as `dispatch` runs it by name (the same checks, assistance gates
    /// and reports), and answers in the answer's type rather than as JSON.
    fn run<A: CoreApi>(
        self,
        api: &A,
    ) -> impl Future<Output = Result<Self::Answer, CoreError>> + Send;
}

impl<C: CoreCall> CoreCall for Result<C, CoreError> {
    const METHOD: &'static str = C::METHOD;
    type Answer = C::Answer;
    const READS: &'static [ProfileArea] = C::READS;
    type Made = C::Made;

    fn made(self) -> Result<Self::Made, CoreError> {
        self?.made()
    }

    fn args(self) -> Result<Vec<Value>, CoreError> {
        self?.args()
    }

    fn checked(&self) -> Result<Vec<Value>, CoreError> {
        self.as_ref().map_err(Clone::clone)?.checked()
    }

    fn run<A: CoreApi>(
        self,
        api: &A,
    ) -> impl Future<Output = Result<Self::Answer, CoreError>> + Send {
        let run = self.map(|call| call.run(api));
        async move { run?.await }
    }
}

pub fn build<C: CoreCall>(make: impl FnOnce() -> Result<C, CoreError>) -> Result<C, CoreError> {
    make()
}

/// The core's answer to `C` in its shape, or an error that names the method.
pub fn decode<C: CoreCall>(answer: Value) -> Result<C::Answer, CoreError> {
    serde_json::from_value(answer).map_err(|cause| {
        CoreError::wrap(
            crate::said::the_cores_answer_to_could_not_be(C::METHOD.to_string()),
            cause,
        )
    })
}

/// `args` without the `null`s at its end: an optional argument not given is left out, rather
/// than sent as `null` (which the check reads alike).
pub(crate) fn without_trailing_nulls(mut args: Vec<Value>) -> Vec<Value> {
    while args.last().is_some_and(Value::is_null) {
        args.pop();
    }
    args
}

pub fn arg(method: &str, value: impl Serialize) -> Result<Value, CoreError> {
    serde_json::to_value(value).map_err(|cause| unwritten(method, cause))
}

fn unwritten(method: &str, cause: impl std::fmt::Display) -> CoreError {
    CoreError::wrap(
        crate::said::an_argument_of_could_not_be_written(method.to_string()),
        cause,
    )
}

/// A typed call's argument as the checks read it: what `arg` sends, from a borrowed call.
#[doc(hidden)]
pub(crate) fn checked_arg(method: &str, value: &impl Serialize) -> Result<Value, CoreError> {
    serde_json::to_value(value).map_err(|cause| unwritten(method, cause))
}

pub struct Param {
    pub name: &'static str,
    pub optional: bool,
    /// Its type as declared, for the protocol fingerprint.
    pub ty: &'static str,
}

pub struct Method {
    pub name: &'static str,
    /// What the method does, one line per doc line; empty for none.
    pub doc: &'static str,
    pub params: &'static [Param],
    /// Refused during a live human game.
    pub assist: Option<Assist>,
    /// The parts of the profile a successful call changes.
    pub writes: &'static [ProfileArea],
    /// The parts of the profile its answer is read from (`CoreCall::READS`).
    pub reads: &'static [ProfileArea],
    /// Its answer's type as declared, for the protocol fingerprint: a build whose answer changed
    /// shape does not share a core with one that reads the old shape.
    pub answer: &'static str,
}

/// The assistance a method gives, refused while a live human game is played or Lichess has not
/// confirmed that none is (`Assistance`): before the method runs, and again before its answer is
/// let out, as a game may have started meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assist {
    Engine,
    Analysis,
    Review,
    Lookups,
    Explain,
}

impl Assist {
    /// The method's refusal while help is not lent for `why`: its reason, and the kind that
    /// tells a caller to ask again once help is lent.
    pub fn refused(self, why: Assistance) -> CoreError {
        CoreError::new(self.refusal(why)).with_kind(ErrorKind::Withheld)
    }

    /// Why the method is refused while help is not lent for `why`.
    pub(crate) fn refusal(self, why: Assistance) -> crate::said::Said {
        match (self, why) {
            (Assist::Engine, Assistance::Unverified) => {
                crate::said::ENGINE_ASSISTANCE_IS_UNAVAILABLE_UNTIL_YOUR_LICHESS
            }
            (Assist::Engine, Assistance::Arena) => {
                crate::said::ENGINE_ASSISTANCE_IS_UNAVAILABLE_WHILE_YOU_PLAY
            }
            (Assist::Engine, _) => crate::said::ENGINE_ASSISTANCE_IS_UNAVAILABLE_DURING_A_LIVE,
            (Assist::Analysis, Assistance::Unverified) => {
                crate::said::ANALYSIS_IS_UNAVAILABLE_UNTIL_YOUR_LICHESS_GAME
            }
            (Assist::Analysis, Assistance::Arena) => {
                crate::said::ANALYSIS_IS_UNAVAILABLE_WHILE_YOU_PLAY_IN
            }
            (Assist::Analysis, _) => crate::said::ANALYSIS_IS_UNAVAILABLE_DURING_A_LIVE_LICHESS,
            (Assist::Review, Assistance::Unverified) => {
                crate::said::REVIEW_IS_UNAVAILABLE_UNTIL_YOUR_LICHESS_GAME
            }
            (Assist::Review, Assistance::Arena) => {
                crate::said::REVIEW_IS_UNAVAILABLE_WHILE_YOU_PLAY_IN
            }
            (Assist::Review, _) => crate::said::REVIEW_IS_UNAVAILABLE_DURING_A_LIVE_LICHESS,
            (Assist::Lookups, Assistance::Unverified) => {
                crate::said::POSITION_LOOKUPS_ARE_UNAVAILABLE_UNTIL_YOUR_LICHESS
            }
            (Assist::Lookups, Assistance::Arena) => {
                crate::said::POSITION_LOOKUPS_ARE_UNAVAILABLE_WHILE_YOU_PLAY
            }
            (Assist::Lookups, _) => crate::said::POSITION_LOOKUPS_ARE_UNAVAILABLE_DURING_A_LIVE,
            (Assist::Explain, Assistance::Unverified) => {
                crate::said::EXPLANATIONS_ARE_UNAVAILABLE_UNTIL_YOUR_LICHESS_GAME
            }
            (Assist::Explain, Assistance::Arena) => {
                crate::said::EXPLANATIONS_ARE_UNAVAILABLE_WHILE_YOU_PLAY_IN
            }
            (Assist::Explain, _) => crate::said::EXPLANATIONS_ARE_UNAVAILABLE_DURING_A_LIVE_LICHESS,
        }
    }
}

#[doc(hidden)]
pub(crate) fn count_error(method: &str) -> crate::said::Said {
    crate::said::check_invalid_argument_count(method)
}

/// The argument at `at` (`null` when absent, as a `null` sent is) checked as its type.
#[doc(hidden)]
pub(crate) fn typed<T: DeserializeOwned>(
    args: &[Value],
    at: usize,
) -> Result<T, crate::said::Said> {
    crate::check::check(args.get(at).cloned().unwrap_or(Value::Null))
}

/// A checked argument as `check_arguments` lists it.
#[doc(hidden)]
pub(crate) fn listed(value: &impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|cause| cause.to_string())
}

/// A method's answer as it crosses to the caller.
#[doc(hidden)]
pub(crate) fn answer(value: impl Serialize) -> Result<Value, CoreError> {
    serde_json::to_value(value)
        .map_err(|cause| CoreError::wrap(crate::said::COULD_NOT_SEND_THE_ANSWER, cause))
}

/// Declares the core's methods, grouped by area: each line names the typed call, the method,
/// the function the core implements, each argument with its type (the optional ones after `;`),
/// and the answer. An argument is checked by its type's `Deserialize`. `#[check(f)]` checks
/// the arguments together once each passed (`f(&(a, b, …))`), `#[assist(Gate)]` refuses the method
/// during a live game and `#[writes(Area, …)]` reports the profile areas it changes.
/// `#[reads(Area, …)]` names the profile areas its answer is read from, so a frontend can keep
/// the answer live (`kchess_ui_app::live`): read again once one of them changes.
macro_rules! core_api {
    (@assist) => { None };
    (@assist $gate:ident) => { Some(Assist::$gate) };
    (@count) => { 0usize };
    (@count $head:ident $($tail:ident)*) => { 1usize + core_api!(@count $($tail)*) };
    ($(
        $(#[doc = $area_doc:literal])*
        trait $area:ident {
            $(
                $(#[doc = $doc:literal])*
                $(#[assist($gate:ident)])?
                $(#[writes($($written:ident),*)])?
                $(#[reads($($read:ident),*)])?
                $(#[check($together:path)])?
                $call:ident = $method:literal fn $fn:ident(
                    $($arg:ident : $ty:ty),*
                    $(; $($opt:ident : $opt_ty:ty),+)?
                ) -> $answer:ty;
            )*
        }
    )*) => {
        /// Typed core calls: each names a method, its arguments in order and the shape of its
        /// answer, so a frontend that makes one cannot misspell the method, send arguments of
        /// the wrong shape or misread what comes back.
        pub mod calls {
            use serde_json::Value;
            #[allow(unused_imports)]
            use crate::types::*;
            #[allow(unused_imports)]
            use crate::check::*;

            pub use crate::api::{CoreCall, arg, build, decode};

            $($(
                $(#[doc = $doc])*
                #[derive(Debug, Clone, PartialEq)]
                pub struct $call {
                    $(pub $arg: $ty,)*
                    $($(pub $opt: $opt_ty,)+)?
                }

                impl CoreCall for $call {
                    const METHOD: &'static str = $method;
                    type Answer = $answer;
                    const READS: &'static [ProfileArea] = &[$($(ProfileArea::$read),*)?];
                    type Made = Self;
                    fn made(self) -> Result<Self, crate::error::CoreError> {
                        Ok(self)
                    }
                    fn args(self) -> Result<Vec<Value>, crate::error::CoreError> {
                        Ok(crate::api::without_trailing_nulls(vec![
                            $(crate::api::arg($method, self.$arg)?,)*
                            $($(crate::api::arg($method, self.$opt)?,)+)?
                        ]))
                    }
                    fn checked(
                        &self,
                    ) -> Result<Vec<Value>, crate::error::CoreError> {
                        Ok(vec![
                            $(crate::api::checked_arg($method, &self.$arg)?,)*
                            $($(crate::api::checked_arg($method, &self.$opt)?,)+)?
                        ])
                    }
                    fn run<A: super::CoreApi>(
                        self,
                        api: &A,
                    ) -> impl ::std::future::Future<
                        Output = Result<$answer, crate::error::CoreError>,
                    > + Send {
                        // Written before it runs: the call itself is not kept while it runs.
                        let args = self.checked();
                        async move { super::runs::$fn(api, args?).await }
                    }
                }
            )*)*
        }

        /// Each method's arguments as it receives them: their count, then each in order (the
        /// first refusal is the answer), then together.
        mod arguments {
            #[allow(unused_imports)]
            use super::*;

            $($(
                #[allow(unused_assignments, unused_mut, unused_variables, clippy::unused_unit)]
                pub(super) fn $fn(
                    method: &str,
                    args: &[Value],
                ) -> Result<($($ty,)* $($($opt_ty,)+)?), crate::said::Said> {
                    let required = core_api!(@count $($arg)*);
                    let total = required $(+ core_api!(@count $($opt)+))?;
                    if args.len() < required || args.len() > total {
                        return Err(count_error(method));
                    }
                    let mut at = 0;
                    $(
                        let $arg: $ty = crate::api::typed::<$ty>(args, at)?;
                        at += 1;
                    )*
                    $($(
                        let $opt: $opt_ty = crate::api::typed::<$opt_ty>(args, at)?;
                        at += 1;
                    )+)?
                    let all = ($($arg,)* $($($opt,)+)?);
                    $($together(&all)?;)?
                    Ok(all)
                }
            )*)*
        }

        $(
            $(#[doc = $area_doc])*
            pub trait $area: Sync {
                $(
                    $(#[doc = $doc])*
                    fn $fn(
                        &self,
                        $($arg: $ty,)*
                        $($($opt: $opt_ty,)+)?
                    ) -> impl ::std::future::Future<Output = Result<$answer, CoreError>> + Send;
                )*
            }
        )*

        /// Each method run on its checked arguments, as both the dispatch by name and a typed
        /// call (`CoreCall::run`) run it: its arguments checked (a refusal reported), the
        /// assistance gate before and after, and the profile areas it changed reported.
        #[doc(hidden)]
        pub mod runs {
            #[allow(unused_imports)]
            use super::*;

            $($(
                pub async fn $fn<A: CoreApi>(api: &A, args: Vec<Value>) -> Result<$answer, CoreError> {
                    let checked = arguments::$fn($method, &args);
                    drop(args);
                    let ($($arg,)* $($($opt,)+)?) = match checked {
                        Ok(checked) => checked,
                        Err(cause) => {
                            api.refused_arguments($method, &cause.english());
                            return Err(CoreError::new(cause));
                        }
                    };
                    $(
                        let why = api.assistance();
                        if why != Assistance::Allowed {
                            return Err(Assist::$gate.refused(why));
                        }
                    )?
                    // Boxed: the futures of all the methods would make the dispatch too large
                    // for a worker's stack.
                    let answered = match Box::pin(api.$fn($($arg,)* $($($opt,)+)?)).await {
                        Ok(answered) => answered,
                        Err(cause) => {
                            api.failed($method, &cause);
                            return Err(cause);
                        }
                    };
                    $(
                        let why = api.assistance();
                        if why != Assistance::Allowed {
                            return Err(Assist::$gate.refused(why));
                        }
                    )?
                    $(api.changed(&[$(ProfileArea::$written),*]);)?
                    Ok(answered)
                }
            )*)*
        }

        /// The core's API: every area's methods, and what the generated dispatch asks of it.
        pub trait CoreApi: $($area +)* Sync {
            /// Whether assistance is lent now, and why not: a live human game is played, or one
            /// may be.
            fn assistance(&self) -> Assistance;
            /// A call was refused before it ran: its arguments did not pass their checks.
            fn refused_arguments(&self, method: &str, cause: &str);
            /// A call ran and failed (a refusal by its checks or its assistance gate is not
            /// this): the core logs what the person is not told (`CoreError::detail`).
            fn failed(&self, method: &str, cause: &CoreError);
            /// A call changed these parts of the profile.
            fn changed(&self, areas: &'static [ProfileArea]);
        }

        /// Tests: a core that answers every method with what `answer_method` gives for its name.
        #[doc(hidden)]
        pub trait AnswerEveryMethod: Sync {
            fn answer_method(&self, method: &'static str) -> Result<Value, CoreError>;
        }

        $(
            #[allow(unused_variables)]
            impl<T: AnswerEveryMethod> $area for T {
                $(
                    fn $fn(
                        &self,
                        $($arg: $ty,)*
                        $($($opt: $opt_ty,)+)?
                    ) -> impl ::std::future::Future<Output = Result<$answer, CoreError>> + Send {
                        ::std::future::ready(self.answer_method($method).and_then(|answer| {
                            serde_json::from_value(answer).map_err(|cause| {
                                CoreError::caused_by(crate::said::invalid_answer_of($method.to_string()), cause)
                            })
                        }))
                    }
                )*
            }
        )*

        pub const METHODS: &[Method] = &[$($(
            Method {
                name: $method,
                doc: concat!($($doc, "\n",)*),
                params: &[
                    $(Param { name: stringify!($arg), optional: false, ty: stringify!($ty) },)*
                    $($(Param { name: stringify!($opt), optional: true, ty: stringify!($opt_ty) },)+)?
                ],
                assist: core_api!(@assist $($gate)?),
                writes: &[$($(ProfileArea::$written),*)?],
                reads: &[$($(ProfileArea::$read),*)?],
                answer: stringify!($answer),
            },
        )*)*];

        /// Each method's arguments and answer as JSON Schema, in declaration order: the wire
        /// schema's methods (`crate::wire`), its types' schemas left in `generator`.
        #[doc(hidden)]
        pub fn method_schemas(
            generator: &mut schemars::SchemaGenerator,
        ) -> Vec<crate::wire::MethodSchema> {
            vec![$($(
                crate::wire::MethodSchema {
                    name: $method,
                    params: vec![
                        $(crate::wire::ParamSchema {
                            name: stringify!($arg),
                            optional: false,
                            schema: generator.subschema_for::<$ty>(),
                        },)*
                        $($(crate::wire::ParamSchema {
                            name: stringify!($opt),
                            optional: true,
                            schema: generator.subschema_for::<$opt_ty>(),
                        },)+)?
                    ],
                    answer: generator.subschema_for::<$answer>(),
                },
            )*)*]
        }

        /// The arguments of `method` checked: their count, then each in order (the first refusal
        /// is the answer), normalized. `None` for an unknown method.
        #[allow(unused_variables)]
        pub fn check_arguments(method: &str, args: Vec<Value>) -> Option<Result<Vec<Value>, String>> {
            Some(match method {
                $($(
                    $method => arguments::$fn(method, &args).map_err(|cause| cause.english()).and_then(
                        |($($arg,)* $($($opt,)+)?)| {
                            Ok(vec![
                                $(crate::api::listed(&$arg)?,)*
                                $($(crate::api::listed(&$opt)?,)+)?
                            ])
                        },
                    ),
                )*)*
                _ => return None,
            })
        }

        /// `answer`, an answer of `method` as JSON, read as the method's answer type and written
        /// again: what a frontend reads of it, as the core would send that. `None` for an unknown
        /// method.
        pub fn reread_answer(method: &str, answer: Value) -> Option<Result<Value, String>> {
            Some(match method {
                $($(
                    $method => serde_json::from_value::<$answer>(answer)
                        .map_err(|cause| cause.to_string())
                        .and_then(|read| {
                            serde_json::to_value(read).map_err(|cause| cause.to_string())
                        }),
                )*)*
                _ => return None,
            })
        }

        /// Runs `method` on `api` (`runs`): its arguments checked, the assistance gate before and
        /// after, the profile areas it changed reported, and its answer as JSON.
        pub async fn dispatch<A: CoreApi>(
            api: &A,
            method: &str,
            args: Vec<Value>,
        ) -> Result<Value, CoreError> {
            match method {
                $($(
                    $method => answer(runs::$fn(api, args).await?),
                )*)*
                _ => Err(CoreError::new(crate::said::unknown_core_method(method.to_string()))),
            }
        }
    };
}

pub(crate) use core_api;
