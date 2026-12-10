# 0139. The interface's words live in one Fluent catalog, with a pseudo-locale the layout audit runs

Status: Accepted, 2026-12-10.

## Context
Stage 1 of localization (ADR 0084) put dates, times and numbers in the system's region, but every
word was still a literal in the code: about 4,000 user-visible strings in the app, five nouns that
added "s" by hand, and decimals written with `{:.1}` outside the shared helpers. Nothing showed
which pages would break when a translation ran longer than English. This is stage 2 of five: a
catalog, a first slice of strings through it, a check that keeps the slice from regressing, and a
pseudo-locale run of the layout audit.

## Decision
- **Fluent, in `kchess-ui`.** `fluent-bundle` 0.16 reads one catalog,
  `crates/kchess-ui/src/text/en-GB.ftl`, compiled into the binary with `include_str!`. Fluent's select expressions carry
  CLDR's plural categories (through `intl_pluralrules`), so a translation into Polish or Arabic
  writes its own `few` and `many` forms where English has `one` and `other`; Fluent is also what
  Firefox and Thunderbird ship, with tooling translators know. `kchess-ui` is the crate every page
  and the shell already depend on, so the catalog reaches every caller without a new crate.
- **Typed lookups.** `crates/kchess-ui/src/text/messages.rs` names every message: a message without arguments is a
  `Message` constant (`text::TRY_AGAIN`), which turns into a `SharedString` or an element and is
  cached per thread; one with arguments is a function with typed parameters
  (`text::games_count(count: u64)`). Counts are numbers, so Fluent selects their plural form;
  decimals are `text::Decimal`, with their fraction digits. Fluent's own number formatting is
  replaced by `kchess_ui::locale::decimal`, so a number in a message takes the region's grouping
  and decimal mark ("4.512 games" in Germany), as stage 1 decided.
- **Missing keys fail a test.** `crates/kchess-ui/src/text/tests.rs` parses the catalog and fails when a name in
  `messages.rs` has no message, when a message's variables differ from the function's parameters,
  when a label has variables, or when the catalog holds a message nothing names. At run time a
  missing message shows its id rather than panicking.
- **No isolation marks yet.** Fluent wraps each placeable in Unicode isolates (FSI and PDI) for
  right-to-left text; GPUI draws them as blanks in some fonts and tests compare plain text, so
  they are off until stage 4 brings the right-to-left audit.
- **A pseudo-locale for development.** `Language::Pseudo` accents every letter, doubles vowels
  until the text is 40 per cent longer and wraps each message in brackets
  ("[Ţŕýý ååĝååîîñ]" for "Try again"); numbers and names passed in stay as they are. `KCHESS_PSEUDO_LOCALE=1`
  chooses it at launch in development builds (`kchess_host::dev_override`, never in a packaged
  build), so `KCHESS_PSEUDO_LOCALE=1 cargo xtask app` shows which words are not yet in the
  catalog. Tests choose it for their own thread only (`use_language_on_this_thread`), as the app's
  tests share one process.
- **The layout audit runs in the pseudo-locale.**
  `the_translated_pages_hold_their_place_when_their_words_grow` (`apps/gpui/src/e2e/audit.rs`) draws Home at the three audit sizes and every
  page's chrome at the smallest, and holds them to the audit's rules (named controls, inside the
  window across, no overlaps, no target under 24 px) and every named element inside the window.
  At 40 per cent it passes; at 400 per cent it finds Puzzles' button pushed off the page, so it can
  see what growing words break.
- **The first slice, and a lint that keeps it.** The shared widgets (`kchess-ui/src/widgets/`),
  the shell's chrome (top bar, sidebar, activity), every page's name and the sidebar's groups,
  and all of Home go through the catalog, with the hand-built plurals and the stray `{:.1}`
  numbers. `literal_text` (`tooling/xtask/src/gpui_lints/literal_text.rs`, run by
  `cargo xtask lints`) refuses a string literal in those files that reads as words: one with a capital, a space
  between words, or any word passed straight to a text sink (`child`, `label`, `tooltip`,
  `heading`…). Ids, icon names, constants' names, log lines, panics, tests and Quick Pick's search
  keywords are left alone; a line that must keep its words says why on the line before
  (`// gpui-lints: allow(literal_text) …`). The lint reads syntax, so a lower-case word that never
  reaches a sink directly ("never" returned from a function) can slip past it; the pseudo-locale
  shows such a word in plain English.

## Consequences
- 106 labels and 41 messages with arguments; 20 pages name themselves with a `Message`
  (`PageInfo::label`, `short`), so Quick Pick, the menus, the window's title and the sidebar read
  them from the catalog.
- Quick Pick's search keywords stay English: they are words a person types, which a translation
  adds to rather than replaces.
- Messages composed in the core (errors, notices) are not in the catalog; they reach the app as
  text and need a typed reason first.
- What remains: every page through the catalog and the lint's list grown to all of them
  (stage 3), logical edges and a right-to-left audit with the isolation marks back on (stage 4),
  and two real locales (stage 5).
