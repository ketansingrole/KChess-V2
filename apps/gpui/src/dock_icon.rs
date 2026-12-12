use gpui_kit::{App, Global, WindowAppearance};

struct Shown(bool);

impl Global for Shown {}

pub(crate) fn apply(cx: &mut App) {
    let dark = matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    if cx
        .try_global::<Shown>()
        .is_some_and(|shown| shown.0 == dark)
    {
        return;
    }
    if set(dark) {
        cx.set_global(Shown(dark));
    }
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "AppKit's setter for the application icon is unsafe to call"
)]
fn set(dark: bool) -> bool {
    use objc2::{AllocAnyThread as _, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let png: &[u8] = if dark {
        include_bytes!("../build/icon-dark.png")
    } else {
        include_bytes!("../build/icon-light.png")
    };
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(png)) else {
        return false;
    };
    // SAFETY: on the main thread, with an image that is never nil.
    unsafe { NSApplication::sharedApplication(main).setApplicationIconImage(Some(&image)) };
    true
}

#[cfg(not(target_os = "macos"))]
fn set(_: bool) -> bool {
    true
}
