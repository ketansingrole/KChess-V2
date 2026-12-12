#[cfg(any(test, feature = "test-support"))]
use std::cell::{Cell, RefCell};
#[cfg(any(test, feature = "test-support"))]
use std::panic::Location;

#[track_caller]
pub fn call(what: &'static str) {
    #[cfg(any(test, feature = "test-support"))]
    if DRAWING.get() {
        let at = Location::caller();
        MADE.with_borrow_mut(|made| made.push((what, at)));
    }
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = what;
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static DRAWING: Cell<bool> = const { Cell::new(false) };
    static MADE: RefCell<Vec<(&'static str, &'static Location<'static>)>> =
        const { RefCell::new(Vec::new()) };
}

#[cfg(any(test, feature = "test-support"))]
pub fn drawing<R>(draw: impl FnOnce() -> R) -> R {
    let outer = DRAWING.replace(true);
    let result = draw();
    DRAWING.set(outer);
    let made = MADE.take();
    assert!(
        made.is_empty(),
        "a frame waited outside the main thread while drawing; read it before drawing and keep \
         it (slow_calls.rs):\n{}",
        made.iter()
            .map(|(what, at)| format!("  {what} at {at}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    result
}
