# 0086. Page names are fixed in the shell; what pages do is registered on each App

Status: Accepted, 2026-12-10.

## Context
The shell (`kchess-ui-nav`) cannot depend on the page crates, so the app handed it every page
through a process-wide `OnceLock` set by `pages::register_pages()`. That registry held both each
page's name, icon and sidebar group and what the page does (create its view, its Quick Pick
places, the action that opens it, following links). Anything asking a page's name, such as the Go
menu built by `menu::init`, panicked unless something had registered first. Under `cargo test`
another test in the same process always had, so the app's CI passed; under nextest, a process per
test, the shortcuts test failed every run (issue #980). Each harness also copied the app's start
by hand, and the copies had drifted (some skipped `help::init`).

## Decision
- A page's name, short name, icon, sidebar group and search words are constants in
  `kchess-ui-nav` (`PageExt::info`, read from `PAGE_INFO`); a `PageView` names only its `PAGE`. Asking about a
  page needs nothing registered and cannot panic.
- What a page does is still registered by the app, as a GPUI global on each `App`
  (`page::set_registry(registry, cx)`), not a process-wide static: no test can lean on one that
  ran before it, and `cargo test` and nextest behave alike.
- The app and every test harness start through one `startup::init`: pages, keys and menus, Help
  and notices. Only what follows the machine's own settings (motion, contrast) is the app's alone.

## Consequences
A new page adds its `Page` variant in `kchess-contracts` (where view preferences keep it) and its
`PageInfo` in `kchess-ui-nav/src/page.rs`, away from its view; the build fails if `PAGE_INFO` or
the app's registry is out of order. A new start-up step
goes in `startup::init` once and reaches the app and its tests together.

## Where
- `crates/kchess-contracts/src/types/view_preferences.rs`: `Page`, `Page::ALL`
- `crates/kchess-ui-nav/src/page.rs`: `PAGE_INFO`, `PageExt`, `Registry`, `set_registry`
- `apps/gpui/src/startup.rs`: `init`
- `apps/gpui/src/pages/mod.rs`: `register_pages`
