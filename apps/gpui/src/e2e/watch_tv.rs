//! Watch → TV: a featured game's moves show as soon as Lichess's export answers, though the
//! export leaves out the last three plies (`fake_lichess::tv` does as Lichess does).

use super::Harness;
use super::fake_lichess::TV_CLASSICAL_EXPORTED;
use std::sync::atomic::Ordering;

fn watch(app: &mut Harness, channel: &'static str) {
    app.with_window(|window, cx| crate::pages::watch::open_channel(channel.into(), window, cx));
    app.find("watch-stop");
}

