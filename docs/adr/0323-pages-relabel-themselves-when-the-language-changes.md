# 0323. Pages relabel themselves when the language changes

Status: Accepted, 2026-12-10.

## Context
ADR 0322 made the language a setting that takes effect at once: the menus relabel, the layout
direction flips, and every window redraws. A redraw is enough for text a page writes in `render`,
but pages are kept alive once opened, and some text is held in state made when the page opened:
an input's placeholder, a select's items and the item it shows. After a switch to German those
stayed English until the app restarted.

## Decision
- **One notification.** `kchess_ui::relabel::LanguageShown` is a global that
  `interface_language::apply` sets after the menus relabel (the same place, in the same order, for
  the same change). Anything holding text observes it with `relabel::on_change`.
- **Inputs.** `InputState` and `TextareaState` get `placeholder_in_language(wording, window, cx)`
  in place of `placeholder`: the wording is a catalog `Message` or a closure that writes the text,
  and the input sets its placeholder again on every change of language.
- **Selects.** `relabel::select(items, selected, window, cx)` replaces `SelectState::new` for a
  list whose items are fixed but worded: it builds the items from the closure, and builds them
  again on a change of language, keeping the row chosen (`relabel_select`).
- **Lists that follow data.** A select whose items come from data (accounts, studies, variants
  in a report) keeps `SelectState::new`; its page registers `on_change` and rebuilds through the
  method that already fills it (`sync_targets`, `sync_variants`, the players page's `relabel`).
  The command palette refreshes its placeholder and results the same way.
- **Dialogs are left as they are.** A modal dialog cannot be open while Settings changes the
  language, so text a dialog holds is made in the language already shown.
- **A test holds it.** `every_page_relabels_itself_when_the_language_changes` opens every page in
  English, switches the setting to German, returns to each page (kept, not rebuilt) and fails on
  any visible name, value or placeholder that is still an English label with a German translation.

## Consequences
- A new input or fixed select on a page uses `placeholder_in_language` or `relabel::select`;
  the test names the page and the English text when one does not.
- Text kept in other state (a status line stored as a string) still needs its own `on_change`;
  the test catches it when it is visible on a page as it opens.
