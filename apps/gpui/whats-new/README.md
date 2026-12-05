# The next release's notes

Each item of the next release's notes (`../WHATS_NEW.md`) is a file of its own here, so pull
requests that add one never edit the same lines. A pull request a player would notice adds one:

- Name it `<name>.added.md` (something you can do now), `<name>.changed.md` (something that
  works differently or better) or `<name>.fixed.md` (something that went wrong and no longer
  does). Any short name of what it is about will do: `missed-puzzles-return.added.md`.
- Write the item in it: one plain sentence, two at most, 280 characters at most, for players:
  what the app or a screen now does, in everyday words (`cargo nextest run -p xtask wording`
  checks the rest). No `- `, heading or title.
- A later change that grows the same feature edits its file.

`cargo xtask release-version` lists them under `## Unreleased`, by group and name, dates the
section and deletes the files. The summary is written there by whoever releases, once the items
are in.
