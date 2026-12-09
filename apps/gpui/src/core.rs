//! Opening the profile's core (`kchess_ui_app::core` holds it, `docs/shared-core.md`) and answering
//! its host requests on the UI thread, which owns the window and the browser (`answer_host`).

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Global};
use kchess_client::{ConnectError, CoreHandle, Embed, Hello, Layout, Mode};
use kchess_contracts::{Capability, HostAsk, HostReply, HostRequest, Level};
use kchess_host::config::{Config, TestSwitches};

pub(crate) use kchess_ui_app::core::*;

/// The test switches the app was started with (`Config::test`), when it was.
pub(crate) struct TestSwitchesGlobal(pub Arc<TestSwitches>);

impl Global for TestSwitchesGlobal {}

/// The test switches the app was started with, when it was.
pub(crate) fn test_switches(cx: &App) -> Option<&TestSwitches> {
    cx.try_global::<TestSwitchesGlobal>().map(|test| &*test.0)
}

/// What the person reads when another KChess release has this profile open
/// (`docs/shared-core.md`, "Version check").
fn refusal(error: &ConnectError) -> String {
    let ConnectError::Refused { clients, .. } = error else {
        return error.to_string();
    };
    let ours = kchess_client::protocol::release();
    let Some(other) = clients.first() else {
        return error.to_string();
    };
    let app = match other.kind.as_str() {
        "gpui" => "GPUI",
        kind => kind,
    };
    if kchess_delta::Version::parse(&other.release) > kchess_delta::Version::parse(&ours) {
        format!(
            "KChess {} ({app}) is open on this profile. Update this app to {} to use them together.",
            other.release, other.release
        )
    } else {
        format!(
            "KChess {} ({app}) is open on this profile. Update it to {ours}, or quit it, to open this app.",
            other.release
        )
    }
}

/// The core in this process (`KCHESS_CORE_MODE=embedded`): the end-to-end tests, and with
/// `embedded-core` the frame benchmark, which runs a copy of the binary with no service beside it.
#[cfg(any(test, feature = "embedded-core"))]
fn embed() -> Embed {
    kchess_service::embed()
}

/// A shipped app links none of the core: it runs in the `kchess-service` beside the app
/// (docs/shared-core.md, "Size"). `mode` never chooses a core in this process for it.
#[cfg(not(any(test, feature = "embedded-core")))]
fn embed() -> Embed {
    Arc::new(|_| Err(no_service()))
}

/// Whether this build can serve the core in its own process (`embed`).
const EMBEDS: bool = cfg!(any(test, feature = "embedded-core"));

/// Where the core runs, as `layout` chooses it, for a build that can (`embeds`) or cannot serve
/// one in its own process. One that cannot says the service is missing, rather than run a core of
/// its own that the command line and other windows cannot share; or, when a service is beside it
/// (`service_beside`) and a development run asked for a core in this process
/// (`KCHESS_CORE_MODE=embedded`), that this build has none.
fn mode(layout: Result<Mode, String>, service_beside: bool, embeds: bool) -> Result<Mode, String> {
    match layout? {
        Mode::Embedded if !embeds && service_beside => Err(NOT_EMBEDDED.into()),
        Mode::Embedded if !embeds => Err(no_service()),
        mode => Ok(mode),
    }
}

/// What a development run that asked for a core in this process reads from a build without one.
const NOT_EMBEDDED: &str = "`KCHESS_CORE_MODE=embedded` needs a build with \
                            `--features embedded-core`; this one runs its core in the service.";

/// What the person reads when the core service is missing beside the app.
fn no_service() -> String {
    if kchess_host::dev_overrides() {
        "The KChess core service is missing beside the app. Start the app with `cargo xtask app`, \
         or build the service with the same profile (`cargo build -p kchess-service`, with \
         `--release` for a release build)."
            .into()
    } else {
        "The KChess core service is missing beside the app. Install KChess again.".into()
    }
}

/// Opens the profile's core in `mode`; a shared one that stops is started again, and its
/// users start again what they had started there on `ClientEvent::Reconnected`.
fn open(
    config: Config,
    mode: Mode,
) -> Result<
    (
        CoreBridge,
        tokio::sync::mpsc::UnboundedReceiver<ClientEvent>,
    ),
    String,
> {
    let runtime =
        kchess_client::core_runtime().map_err(|e| format!("The core could not start: {e}"))?;
    let options = kchess_client::Options {
        config,
        hello: Hello {
            kind: "gpui".into(),
            capabilities: vec![Capability::Browser, Capability::Focus],
        },
        mode,
        embed: embed(),
        reconnect: true,
        log: Arc::new(crate::log::write),
        answer: None,
    };
    let (handle, events) = runtime
        .block_on(CoreHandle::open(options))
        .map_err(|error| refusal(&error))?;
    Ok((CoreBridge::new(runtime, handle), events))
}

pub(crate) struct Opened {
    bridge: CoreBridge,
    receiver: tokio::sync::mpsc::UnboundedReceiver<ClientEvent>,
    test: Option<Arc<TestSwitches>>,
}

pub(crate) fn open_profile(data_dir: PathBuf) -> Result<Opened, String> {
    let layout = Layout::current();
    let config = layout.config(&data_dir, true);
    let test = config.test.clone().map(Arc::new);
    let mode = mode(
        layout.mode(false),
        layout.service_binary().is_some(),
        EMBEDS,
    )?;
    if matches!(mode, Mode::Service { .. }) {
        kchess_ui_app::crashes::report_panics();
    }
    let (bridge, receiver) = open(config, mode)?;
    Ok(Opened {
        bridge,
        receiver,
        test,
    })
}

#[cfg(test)]
pub(crate) fn start(data_dir: PathBuf, cx: &mut App) -> Result<(), String> {
    install(open_profile(data_dir)?, cx);
    Ok(())
}

pub(crate) fn install(opened: Opened, cx: &mut App) {
    let Opened {
        bridge,
        receiver,
        test,
    } = opened;
    let mut receiver = bridge.deliver(receiver);
    if let Some(test) = test {
        if let Some(audio) = test.voice_audio.clone() {
            cx.set_global(kchess_ui_board::voice::capture::TestAudio(audio));
        }
        if let Some(origin) = test.lichess_origin.clone() {
            cx.set_global(kchess_ui_app::core::TestLichessOrigin(origin));
        }
        cx.set_global(TestSwitchesGlobal(test));
    }
    let core = AppCore {
        bridge: Arc::new(bridge),
        events: cx.new(|_| CoreEvents),
    };
    cx.set_global(core.clone());
    cx.spawn(async move |cx| {
        while let Some(event) = receiver.recv().await {
            if let ClientEvent::Event(CoreEvent::HostRequest(ask)) = event {
                cx.update(|cx| answer_host(ask, cx));
                continue;
            }
            if let ClientEvent::Event(CoreEvent::AlertsOwner(owner)) = &event {
                let owner = owner.connection;
                cx.update(|cx| cx.set_global(AlertsOwnerGlobal(owner)));
            }
            core.events.update(cx, |_, cx| cx.emit(event));
        }
    })
    .detach();
}

/// The answer to a host request, given on the UI thread.
fn answer_host(ask: HostAsk, cx: &mut App) {
    let reply = match ask.request {
        // With a local stand-in for Lichess (the test switches), the page a sign-in opens is
        // written to the profile for the test to follow, instead of the person's browser.
        HostRequest::OpenExternal(url)
            if test_switches(cx).is_some_and(|test| test.lichess_origin.is_some()) =>
        {
            let line = format!("{url}\n");
            let written = crate::profile::data_dir().and_then(|dir| {
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join("opened-urls.txt"))
                    .and_then(|mut file| std::io::Write::write_all(&mut file, line.as_bytes()))
            });
            match written {
                Ok(()) => HostReply::done(),
                Err(cause) => HostReply::Error(cause.to_string()),
            }
        }
        HostRequest::OpenExternal(url) if kchess_host::opens_in_browser(&url) => {
            cx.open_url(&url);
            HostReply::done()
        }
        HostRequest::OpenExternal(_) => HostReply::Error(kchess_host::NOT_A_WEB_PAGE.into()),
        HostRequest::Focus => {
            crate::background::show_window(None, cx);
            HostReply::done()
        }
        request => HostReply::Error(format!("Unknown host capability {}", request.kind())),
    };
    let delivery = cx.global::<AppCore>().bridge.reply(ask.id, reply);
    cx.background_executor()
        .spawn(async move {
            if let Err(cause) = delivery.await {
                crate::log::write(
                    Level::Debug,
                    "native-core",
                    &format!("Host reply was not delivered: {}", cause.message),
                );
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-03: with no service beside it the app ran a core of its own, so it linked the whole
    /// core to do so. A build without `embedded-core` says the service is missing instead.
    #[test]
    fn a_build_that_embeds_no_core_says_the_service_is_missing() {
        let service = || {
            Ok(Mode::Service {
                binary: PathBuf::from("kchess-service"),
            })
        };
        assert!(matches!(
            mode(service(), true, false),
            Ok(Mode::Service { .. })
        ));
        assert!(matches!(
            mode(service(), true, true),
            Ok(Mode::Service { .. })
        ));
        assert!(matches!(
            mode(Ok(Mode::Embedded), false, true),
            Ok(Mode::Embedded)
        ));
        assert_eq!(
            mode(Ok(Mode::Embedded), false, false).err(),
            Some(no_service())
        );
        assert_eq!(
            mode(
                Err("The KChess core service is missing".into()),
                false,
                false
            )
            .err(),
            Some("The KChess core service is missing".into())
        );
    }

    /// A development run that asks for a core in this process (`KCHESS_CORE_MODE=embedded`) from
    /// a build without one is told so, not that the service beside it is missing.
    #[test]
    fn asking_a_build_without_one_for_a_core_in_this_process_says_so() {
        assert_eq!(
            mode(Ok(Mode::Embedded), true, false).err().as_deref(),
            Some(NOT_EMBEDDED)
        );
        assert!(matches!(
            mode(Ok(Mode::Embedded), true, true),
            Ok(Mode::Embedded)
        ));
    }
}
