use gpui_kit::{App, AppContext as _, Entity, Global};
use kchess_contracts::CoreEvent;
use kchess_contracts::calls;

use crate::core::{AppCore, ClientEvent};
use crate::log::ResultExt as _;

pub struct Network {
    pub online: bool,
}

#[derive(Clone)]
pub struct NetworkHandle(pub Entity<Network>);

impl Global for NetworkHandle {}

pub fn online(cx: &App) -> bool {
    cx.try_global::<NetworkHandle>()
        .is_none_or(|network| network.0.read(cx).online)
}

fn set(network: &Entity<Network>, online: bool, cx: &mut App) {
    network.update(cx, |network, cx| {
        if network.online != online {
            network.online = online;
            cx.notify();
        }
    });
}

fn ask(network: Entity<Network>, cx: &mut App) {
    let asked = cx.global::<AppCore>().request(calls::Network {});
    cx.spawn(async move |cx| {
        if let Some(state) = asked.await.warn_on_err() {
            cx.update(|cx| set(&network, state.online, cx));
        }
    })
    .detach();
}

pub fn init(cx: &mut App) {
    let network = cx.new(|_| Network { online: true });
    cx.set_global(NetworkHandle(network.clone()));
    ask(network.clone(), cx);
    let events = cx.global::<AppCore>().events.clone();
    cx.subscribe(&events, move |_, event: &ClientEvent, cx| match event {
        ClientEvent::Event(CoreEvent::Network(state)) => set(&network, state.online, cx),
        ClientEvent::Reconnected => ask(network.clone(), cx),
        _ => {}
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use kchess_contracts::types::NetworkState;

    use super::*;

    #[gpui_kit::test]
    fn the_app_is_online_as_the_core_says_without_looking_itself(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::scripted::start(cx)
        });
        script.answer::<calls::Network>(NetworkState { online: false });
        cx.update(init);
        cx.run_until_parked();
        assert!(!cx.update(|cx| online(cx)));
        cx.update(|cx| script.emit(cx, CoreEvent::Network(NetworkState { online: true })));
        cx.run_until_parked();
        assert!(cx.update(|cx| online(cx)));
        cx.update(|cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Reconnected));
        });
        cx.run_until_parked();
        assert!(!cx.update(|cx| online(cx)));
        assert_eq!(script.count::<calls::Network>(), 2);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(60));
        cx.run_until_parked();
        assert_eq!(script.count::<calls::Network>(), 2);
    }
}
