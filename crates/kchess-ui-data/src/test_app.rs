//! The app as these modules' tests need it, with no board: a core of the test's own, real
//! (`Started::new`, waited for in real time) or scripted (`Started::scripted`, answered when the
//! test says), Settings and the game databases, as the app starts them beside its core, and a
//! window to work in.
