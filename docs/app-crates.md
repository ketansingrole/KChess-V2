# The app's crates

`apps/gpui` was one crate of about 105,000 lines (186 files, 14,500 of them its end-to-end
tests). This is the plan for splitting it into crates, as Zed does (`ui`, `theme`, `settings`, a
`*_ui` crate per feature) and as GPUI Kit's own guide recommends (`base` → `component` → the
app, with feature crates behind an app shell), and what each step measured.

The crates are named here as they are now, by layer (ARCHITECTURE.md, "Crate names"): until
2026-12 the pages were `kchess-<page>` (`kchess-puzzles`) and the crates under them `kchess-app`,
`kchess-audio`, `kchess-board`, `kchess-nav` and `kchess-explorer`.

## What a split can buy, measured

2026-11-18, a Linux container with 4 cores, the `dev` profile (`cargo build -p kchess-gpui`,
everything built once first; each figure is the mean of two runs):

| Edit | `cargo build` | `cargo check` |
| --- | --- | --- |
| A string in a page's function (`pages/insights.rs`) | 9.2 s | 3.6 s |
| The same in `theme.rs` | 9.3 s | 3.5 s |
| Only the file's modified time (`touch`) | 9.2 s | — |
| A new `pub const` in `theme.rs` or a page | 9.6–10.2 s | — |
| A field added to `theme::Palette` (named in 82 files) | 26 s | — |
| The app crate from scratch (its dependencies built) | 45.7 s | — |

Where an incremental build of the app crate goes (`rustc -Z time-passes`, the string edit, 8.0 s
in all): macro expansion and name resolution 1.0 s, type checking and borrow checking under 1 s,
monomorphization collection and partitioning 2.0 s, code generation 2.4 s, saving the incremental
state 1.7 s, linking 1.5 s. From scratch: type checking 6.9 s, borrow checking 6.0 s, coherence
2.8 s, monomorphization collection 11.4 s, code generation 28 s.

What follows from it:

- **An edit costs the same anywhere in the crate.** The incremental floor (expansion, resolution,
  collection, partitioning, saving the state) grows with the crate's size, not the edit's, so a
  one-word change in a page costs what touching the file costs.
- **A crate costs at least its whole floor whenever a crate it depends on changes.** Cargo
  rebuilds every dependent of a changed crate; incremental compilation reuses some of its work,
  but not that floor. So moving the shared pieces out (`kchess-ui`) speeds up nothing by itself:
  an edit there still rebuilds the whole app after it (and, measured below, slower). The gain comes when the pages leave too, and the crate an edit
  in a page rebuilds after it, the app shell, is small.
- **Changing a widely used type is the expensive edit** (26 s for a field of `Palette`): that is
  the from-scratch work of every function that names it. Split, the crates naming it type-check
  in parallel instead of one after another on one thread.

Each step below measures the same edits again, so a step that buys nothing is seen.

### After steps 1 and 2 (`kchess-ui`)

The same machine and edits, `cargo build`, the mean of two runs:

| Edit | Before | After |
| --- | --- | --- |
| A string in a page's function | 9.2 s | 8.3 s |
| A string in the theme (now `crates/kchess-ui/src/theme.rs`) | 9.3 s | 19.5 s |
| Only a page's modified time | 9.2 s | 8.1 s |
| A field added to `theme::Palette` | 26 s | 26.7 s |

That one theme edit, twice as slow, is not every edit to moved code. After step 2 the app's
rebuild after an edit in `kchess-ui` was measured for several edits (`cargo build -p kchess-gpui`
after `kchess-ui` itself, which takes 1.4 s; the mean of two runs):

| Edit in `kchess-ui` | The app's rebuild |
| --- | --- |
| The theme's error string (in `apply`'s `format!`), the same length | 10.2 s |
| A comment near the top of `theme.rs`, a character longer | 10.6 s |
| A doc comment before `Pressable` (`widgets/mod.rs`), a character shorter | 9.9 s |
| A widget's label (`widgets/panel.rs`), four characters longer | 9.3 s |
| The theme's error string, one or four characters longer | 22.6 s |

Most edits in the crate cost the app what the same edit in the app costs. Only lengthening that
one formatted string doubled it, and why is not known yet: it is not where the edit falls in the
file, nor the items after it (none the app uses). So the cost of moving code is real but narrower
than step 1's one edit suggested; measure it on the code a step moves.

### After step 5 (four pages out)

2026-11-19, the same machine, with `kchess-ui-app`, `kchess-ui-board`, `kchess-ui-nav` and the Puzzles,
History, Home and Over the board crates out of the app. The app is 72,500 lines (14,500 of them
its end-to-end tests), from 105,000. `cargo build -p kchess-gpui`, the mean of four runs (each
edit made and undone twice):

| Edit | Before the split | Now |
| --- | --- | --- |
| A string in a page still in the app (`pages/insights.rs`) | 9.2 s | 5.9 s |
| Only that page's modified time | 9.2 s | 5.7 s |
| A string in a page that moved (`kchess-page-history`) | 9.2 s | 7.5 s |
| A string in the theme (`kchess-ui`) | 9.3 s | 11.0 s |
| A field added to `theme::Palette` | 26 s | 27.6 s |

What follows from it:

- **The app's floor fell with its size**: a third of the code out, a third off every edit in it
  (5.9 s from 9.2 s).
- **A page in a crate of its own costs about 1.6 s more an edit than one in the app**: its own
  crate's floor before the app's (7.5 s against 5.9 s). Still faster than any edit before the
  split, but slower than leaving the page in the smaller app.
- **An edit under every crate is no faster**: the theme or `Palette` rebuilds `kchess-ui`,
  `kchess-ui-app`, `kchess-ui-board` and `kchess-ui-nav` one after another before the pages, which are
  the only crates that build side by side.

So code that changes often is cheaper left in the app: moving it would make its own edits 1.6 s
slower to make every other edit in the app a little faster. Practice, Watch and Studies, which
rarely change, can only leave with what changes most (Online, `position_engine`, openings,
Players), so step 6 stops here until those settle.

Practice left after all (`crates/kchess-page-practice`), on request: the live Lichess game (`online`)
and `position_engine` moved to `kchess-ui-board`, beside the analysis board, so they joined no new
crate to the chain; what the live game asks of the app (its notifications, the Online page) the
app passes in as `online::Hooks`. Opening a game file moved to `kchess_ui_board::export`, the
opening a page drills (`OpeningChoice`) to `kchess_ui_board::game`. Studies followed (`crates/kchess-page-studies`), which
needed only Practice. Watch came last of the pages that rarely change
(`crates/kchess-page-watch`), once Lichess's pictures (`remote_image`) had moved to `kchess-ui-board` and a
player's name opened their profile there (`player_search::player_link`, answered by the Players
page through `OpenPlayer`).

The live Lichess game went back to the app (`apps/gpui/src/online/`, 2026-11-20). The pages
asked only two things of it, whether engine help may show and whether a game holds the
connection, so `kchess-ui-board` keeps just those (`live_game::LiveGame`), which the app's game
keeps up to date and the pages read or observe. Online changes as often as anything in the app
(below), and in the board each of its edits rebuilt every page crate. Back in the app it calls
the notifications and the Online page itself, and `online::Hooks` went. Lichess's pictures went
to Watch, the one page that shows them (#291).

### After Practice, Studies and Watch

2026-11-19, a different container from the measurements above (4 cores, about 1.4 times
slower), so both columns were measured on it, the same edits with the same script, each the mean
of four runs. Before: four pages out (08a0807). After: seven out, the live Lichess game and
`position_engine` in `kchess-ui-board` (#273–#276). The app is 55,100 lines (14,700 of them its
end-to-end tests).

| Edit | Four pages out | Seven pages out |
| --- | --- | --- |
| A string in a page still in the app (`pages/insights.rs`) | 8.6 s | 8.3 s |
| Only that page's modified time | 8.4 s | 8.0 s |
| A string in a page that moved (`kchess-page-history`) | 10.4 s | 11.7 s |
| A string in the theme (`kchess-ui`) | 14.9 s | 17.4 s |
| A field added to `theme::Palette` | 37.6 s | 40.5 s |

What follows from it:

- **The app's own edits hardly moved** (8.3 s from 8.6 s): what is left in it is mostly the pages
  that change most, and its floor no longer falls much with each page that leaves.
- **Edits under more crates got slower**: History now has dependents of its own (Practice, and
  Studies through it), so an edit there rebuilds them too, 1.3 s more; the theme and `Palette`
  rebuild every page crate, 2.5 s and 2.9 s more.

So the split stops here: every page that rarely changes is out, and moving the ones that change
most (analysis, Settings, Online, Tournaments, Players, Openings, the Computer page, the editor,
Friends, Insights) would make their own frequent edits slower for an app floor that no longer
falls.

### Checked again, 2026-12-02

How much each page changed from 2026-11-20 to 2026-12-02, as the lines `main` changed in it
(first parents only, so a rebased or merged change counts once) over its size:

| Moved | Lines | Changed | | Still in the app | Lines | Changed |
| --- | --- | --- | --- | --- | --- | --- |
| Practice | 13,767 | 1.21 | | Analysis | 8,322 | 0.58 |
| Watch | 8,945 | 1.24 | | Settings | 7,446 | 0.77 |
| Puzzles | 5,905 | 0.79 | | Tournaments | 5,054 | 0.63 |
| Database | 4,380 | 1.21 | | Players | 3,941 | 1.13 |
| History | 3,184 | 0.75 | | Online | 3,552 | 0.36 |
| Studies | 2,584 | 1.59 | | Computer | 2,560 | 1.20 |
| Over the board | 2,171 | 1.24 | | Books | 1,877 | 1.48 |
| Home | 1,937 | 0.80 | | Teams | 1,709 | 1.00 |
| | | | | Openings | 1,487 | 1.06 |
| | | | | Friends | 1,410 | 1.34 |
| | | | | Insights | 1,362 | 0.54 |
| | | | | The study bar | 1,367 | 0.27 |
| | | | | The editor | 1,345 | 0.25 |

The pages that moved change as much as the pages still in the app, so how often a page changes
no longer says which should move next: every page is under steady work. The split stays where it
is for the build times above (an edit in a page crate rebuilds it and the app after it, and the
app's floor no longer falls much with each page that leaves), not for how often pages change.
Measure those times again before moving another page.

### Beside the board, 2026-12-03

Every page waited for four crates built one after another: `kchess-ui`, `kchess-ui-app`,
`kchess-ui-board` (22,100 lines) and `kchess-ui-nav`, which depended on the board. Two moves made that
chain shorter and its fattest link thinner:

- **`kchess-ui-nav` no longer names the board**, so it builds beside it. What it used came out from
  under it: a game stepped through move by move (`replay`) went to `kchess-page-history`, its one
  user; the board's size the player chose to `kchess_ui_app::board_size` (the handle that drags it
  stays in the board); whether a page has the keys (`kchess_ui::keys::page_has_keys`) and the
  player lines' sizes to `kchess-ui`.
- **Sounds and voice left the board for `crates/kchess-ui-audio`** (4,000 lines with rodio, cpal and
  their macOS and Windows code), which depends on `kchess-ui` and `kchess-ui-app` alone and so
  builds beside the board too. The board re-exports `sound`, `voice` and `microphone`, so no
  page changed.

xtask's `the_shell_and_the_sounds_build_beside_the_board` holds both crates off the board.

The same Linux container (4 cores), `cargo build -p kchess-gpui`, the mean of eight runs (each
edit made and undone four times): before (`main` at 67a8586), the first move alone, and both:

| Edit | Before | `kchess-ui-nav` beside | Both |
| --- | --- | --- | --- |
| A string in a page still in the app (`pages/insights.rs`) | 6.1 s | 5.4 s | 5.3 s |
| A string in a page that moved (`kchess-page-history`) | 6.4 s | 6.5 s | 5.6 s |
| A string in the theme (`kchess-ui`) | 11.6 s | 11.0 s | 10.3 s |
| A field added to `theme::Palette` | 32.1 s | 32.1 s | 29.4 s |
| A string in the board (`kchess-ui-board`, `widgets/moves.rs`) | 9.8 s | 9.1 s | 8.4 s |
| A string in the shell (`kchess-ui-nav`, `page.rs`) | 8.2 s | 7.7 s | 7.7 s |

What follows from it:

- **Every edit got faster or stayed level, none slower.** The runs spread by about half a second,
  so the first move alone is level within it; with both, every edit under the pages is 0.5 to
  2.7 s faster.
- **The board was the long link, not the number of links.** `cargo build --timings` after the
  `Palette` field: before, `kchess-ui-board` took 10.5 s and `kchess-ui-nav` started only once the board's
  metadata was out; after, the board takes 7.2 s with `kchess-ui-nav` (0.7 s) and `kchess-ui-audio`
  (1.4 s) beside it, and the pages finish 1.1 s sooner.
- **The app crate is now most of an edit under every crate**: 15 to 18 s of the `Palette` field's
  29 to 32 s is `kchess-gpui` itself, which starts after the last page. Thinning the crates under
  the pages further buys at most what is left before it starts.

`kchess-ui-audio` keeps the board's `test-support` switch for what its tests pin (the microphone a
test sets, the sounds played): those replace the real microphone and output rather than add
helpers, so they cannot be always built; the board's `test-support` turns it on, so no build
configuration is added.

## The order

Moving code out of the app can make edits to it slower until the app is small (above): some
edits in a crate the app depends on cost 22.6 s where the same edit in the app cost 9.3 s. So
code leaves in the order it changes least, shrinking the app fastest for the least cost, and the
code that changes most stays in the app longest, where an edit rebuilds one crate.

How often each part changes, from the app's history since 2026-11-09 (31 commits, leaving out the
3 that touch more than 40 files; lines changed over the part's size). That is nine days of history,
so read it as a ranking, not a rate, and check it again before each step:

| Changes most (stays in the app longest) | Changes least (moves first) |
| --- | --- |
| Settings (0.07), Online (0.07), `core` (0.16), `ai` (0.24), `position_engine` (0.32), `puzzle_board` (0.13), `quick_pick` (0.29), cards (0.11), the end-to-end tests | the generic widgets (0.01–0.03), the log and assets (0.03–0.04), `dates`, the board (0.02), `game` (0.01), practice (0.01), watch (0.01), history (0.01), puzzles (0.01), local, home and studies (0.00–0.01) |

Each step is one pull request, each green on its own.

1. **`crates/kchess-ui`, the design system** (done, #254). The theme and its colors, motion and
   the line chart. What it needs from the app is passed in: where log lines go
   (`kchess_ui::Logger`, set by the app at start) and which themes Settings chose
   (`theme::ThemeChoice`); the app's `theme::apply` reads Settings and hands them over. It depends
   on GPUI Kit, `kchess-contracts` and `kchess-domain`, never on the app or the core.
2. **The generic widgets that rarely change** into `kchess-ui`: badges, dialogs, the panel, pills,
   status, the widgets' shared traits (`KeyboardFocus`, `Pressable`, `LiveRegion`), `dates` and
   the `icon` they draw with (the icons stay embedded in the app; `icon` only names a path). Cards,
   `highlight` and `quick_pick` change more and stay; so do the domain widgets (moves, players,
   setting rows) until a board crate exists.
3. **The app's services as a crate** (`crates/kchess-ui-app`): the core as the app holds it
   (`AppCore`, its calls, reads, profile changes, alerts), Settings, view preferences (`prefs`),
   the log, quitting, loading states, timers and the slow-call check. The app keeps opening the
   core and answering its host requests (`apps/gpui/src/core.rs`), the only code that names
   `kchess_core`; its test switches are an app global. Accounts, sound and navigation wait for the
   steps that need them: accounts reach the shell and the pages, sound the board's settings.
4. **The board** (`kchess-ui-board`): the board, its looks, pockets and previews, `game`, notation,
   and the domain widgets left from step 2.
5. **Feature crates for the pages that rarely change**, the largest first: practice (9,000 lines),
   puzzles (4,900), watch (4,300), history (3,000), studies, local and home. Where a page names
   another (`pages::analysis` from puzzles and watch), it opens it through step 3's navigation.
   Puzzles came first (`crates/kchess-page-puzzles`): all it used from the app but timed runs'
   scores (now `kchess_ui_app::runs`, shared with practice) had already left. The app names it as
   `pages::puzzles`, so its links and tests did not change.
   History followed (`crates/kchess-page-history`), once Settings' categories and opening Settings at
   one had moved to `kchess_ui_nav::sections` and `shell::open_settings`; then Home
   (`crates/kchess-page-home`), which needed only History; then Over the board (`crates/kchess-page-local`),
   once a page's keys (`PageKey`), the New action and whether a setup is playable had left the
   app.
6. **The rest, once the app is small enough that its crates pay off** (measured after step 5,
   above: not yet, for the code that changes most): analysis, Settings, Online,
   tournaments and the pieces they share (`position_engine`, `ai`, `puzzle_board`, cards and
   `quick_pick`). Measure first: by then an edit in the app should cost well under the 9 s it
   costs today, and a page that keeps changing may be cheaper left in it.
   Analysis is leaving, so that an edit to it rebuilds and retests only it: first what it used
   from the app (the live game's pause, the Lichess engines, the setting notice, what pasted text
   is), then the opening explorer, which Analysis, Openings and the Computer page share, as a
   crate of its own (`crates/kchess-ui-explorer`). It sits after `kchess-ui-nav`, whose layout it
   uses, and opens games through `kchess_ui_board::analysis::Open` and Guess the move through a
   `Link`, so it names no page.
   Then Analysis itself (`crates/kchess-page-analysis`), with its study bar, once its links into the
   editor, the Database page, the Computer page, Over the board and Play on Lichess were `Link`s,
   and asking a study's name had moved to `kchess_ui_app::studies`. The app names it as
   `pages::analysis`, so its links and end-to-end tests did not change; what those tests read
   of the page is behind its `test-support` feature.
   Reading a position from a picture of a board, and a chess book's pages, left `kchess-ui-board`
   for a crate of their own (`crates/kchess-ui-reader`): only the app uses them, and in the board
   crate they made every page crate wait for the picture recogniser and the PDF renderer to build.
7. **The app shell**: `apps/gpui` keeps `main`, the window, the menu, the updater, notifications
   and the end-to-end tests.

## What each new crate needs

- A line in the root `Cargo.toml`'s `[workspace.dependencies]` and `members`, and `kchess-hack`
  as every member has it (`cargo xtask hack`).
- Its role in xtask's member table (`tooling/xtask/src/members.rs`): a GPUI crate the app is
  built from is `Role::Ui`, outside the coverage totals as the app is (the app's end-to-end suite
  checks its views), its tests run with the headless members' (Linux in `check`, Windows and
  macOS in `headless`).
- Its sources in xtask's `boundaries.rs` `APP_SOURCES`, so the app's rules of look (spinners,
  named selects, corners, clocks) and the core's boundaries hold there too.
- No `#[cfg(test)]` outside its test modules: the app's tests build the crate without it, so code
  that only exists for them (`slow_calls`' record of a frame's slow calls) sits behind a
  `test-support` feature the app's `[dev-dependencies]` turns on, with a test in the app that it
  is on. The check went quiet without it, and nothing failed. xtask's `boundaries` test now refuses
  any other test-only item in these crates, `cfg(all(test, target_os = "macos"))` too: one
  failed only the macOS build.
- No `unwrap` or `expect` outside tests: a library is linted for them (`cargo xtask check`),
  where the app's binary is not.
- Tests that need a core, Settings, the theme and a window start `kchess_ui_board::testing::Started`,
  not the app's end-to-end harness, which a crate cannot reach. Prefer `Started::scripted`
  (`test-support`): the test says what each call answers (`kchess_ui_app::scripted::Script`) and when
  (`Script::hold`), events come when it sends them (`Script::emit`), and everything runs on GPUI's
  executor, so the test is the same every run and the crate's tests never build the core.
  `Started::new` (`real-core`) embeds a real core that answers on its own threads in real time;
  keep it for what only the core can show, since a crate that uses it builds the core for its
  tests and runs them again whenever the core changes.
  A test of how other pages open a page sets `kchess_ui_nav::testing::OnlyPage`, a shell holding only
  that page.
- A page opens another by following a `kchess_ui_nav::link::Link` (`kchess_ui_nav::link::follow`), which
  the page it names answers in `PageView::follow`, never by calling into the other page's crate.
  What two pages draw alike (a played game's row, the database picker) lives in `kchess-ui-board`.
  xtask's `no_page_crate_names_another` refuses a page crate depending on another, outside its
  short list with reasons: each such dependency rebuilt the page after every edit to the other.
- xtask's checks that name a file by its path (`boundaries.rs`) name its new one: a check that
  cannot find its file fails, as the clocks' did when Puzzle Rush moved.
