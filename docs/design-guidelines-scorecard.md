# Design guidelines scorecard

How KChess measures up to the published design guidelines, scored 0–10 in each area. The target
is 9.5 in every row. As with the [architecture](architecture-scorecard.md) and
[quality-of-life](quality-of-life-scorecard.md) scorecards, each score rests on what the code does
(counted or measured, with the file it is in), and the work that raises it is listed under it.
Score it again after each change lands.

The guidelines held against it:

- **Apple Human Interface Guidelines** (macOS): foundations (accessibility, color, dark mode,
  layout, motion, privacy, right to left, typography, writing), patterns (loading, onboarding,
  feedback, settings, undo) and components (the menu bar, alerts, windows, keyboards).
- **WCAG 2.2** at AA, and AAA where it is cheap to keep (contrast, focus appearance).
- **Material 3**: color roles, the type and shape scales, the 4 dp grid, window size classes,
  motion durations and easing, bidirectionality.
- **Fluent 2 and the Windows app guidelines**: the type and spacing ramps, dialog button order,
  access keys, contrast themes, Narrator.
- **The GNOME HIG**: the primary menu, keyboard shortcuts, the high contrast style.
- **Nielsen Norman Group's ten usability heuristics**, the Laws of UX (Fitts, Hick, Doherty,
  Jakob) and the Microsoft Writing Style Guide.
- **RAIL** (respond in 100 ms, animate at 60 fps, load in 1 s) and **W3C Internationalization**.

The baseline was 2026-12-09, at d386e99. Five reviews ran independently: accessibility and
motion; platform conventions, input and layout; visual design and the design system; the
usability heuristics and writing; localization, performance and privacy. The network these
reviews ran in reaches Apple's guidelines only through its JSON pages and none of w3.org,
m3.material.io, fluent2.microsoft.design, nngroup.com or developer.gnome.org, so the clauses those
reviews hold are cited from the published texts as their reviewers know them.

| Area | Baseline | Now | Target |
| --- | --- | --- | --- |
| Accessibility | 6.5 | 9.5 | 9.5 |
| Motion and animation | 8.5 | 9.5 | 9.5 |
| Visual design | 6.5 | 9.5 | 9.5 |
| Consistency and design system | 7 | 8 | 9.5 |
| Platform conventions | 6 | 9 | 9.5 |
| Input and efficiency | 7.5 | 8.5 | 9.5 |
| Layout and adaptivity | 7.5 | 9 | 9.5 |
| Navigation and structure | 7.5 | 9 | 9.5 |
| Feedback and status | 8 | 9 | 9.5 |
| Error prevention and recovery | 7 | 9 | 9.5 |
| Onboarding and help | 6.5 | 8.5 | 9.5 |
| Writing | 7 | 9 | 9.5 |
| Perceived performance | 8 | 9 | 9.5 |
| Privacy and trust | 7.5 | 9.5 | 9.5 |
| Localization | 2 | 4 | 9.5 |

## What holds it up

- GPUI draws through AccessKit, so VoiceOver, Narrator and Orca read a real tree. The board is a
  labelled grid a screen reader can play on, with moves spoken through a live region; an end to
  end audit holds every control to a name and to 24 px (WCAG 2.5.8). Muted text is held to 7:1
  and the High contrast theme to AAA. Every animation honours Reduce motion, read from the
  system on every platform, and durations sit inside Material's ranges.
- Nineteen color roles, used 957 times, and the chess colours named in the theme; a light and a
  dark palette for every theme; two corner radii; one icon family (Fluent's) drawn per size.
- A native menu bar on macOS with the standard App, Edit and Window menus, the right modifier on
  every platform, native quit and close alerts, the window's place restored.
- Quick Pick (⌘K), ⌘1…⌘9, a live shortcut list, full keyboard play on the board, Undo on
  deletions and settings, retry on every failed load.
- A change reaches the screen in 1–6 ms at the median, the slowest first page in 49 ms, and every
  pull request fails a test whose frame waits on the disk, the network or the core.
- No telemetry; tokens sealed with a key in the system keychain; sign-in through the system
  browser with PKCE; signed updates; pinned checksums for every download.

## What holds each row below 9.5, and the work that raises it

Largest gain first in each row.

### Accessibility (9.5)

Headings, hints, clocks, the evaluation meter and the engine line are in the accessibility tree;
every notice, and the move box's refusal, goes through a live region; the board's cursor is a
double ring and GPUI Kit's controls a 3 px one; every preset reaches 4.5:1 for text and 3:1 for
accented borders; the review chart's judgments have shapes; notification rows take the keyboard,
and a notice with Undo stays until closed (ADR 0076). High contrast follows Increase Contrast,
Windows's contrast themes and GNOME's high contrast, and Auto interface size follows the text size
set in Windows and GNOME (ADR 0092). What remains is outside KChess's control or unverified here:

- macOS gives apps no system-wide text size to read; there Auto follows the display alone.
- The Windows text size is read from the registry by code compiled and run only in CI's Windows
  jobs, not yet tried on a Windows machine with Text size raised.

### Motion and animation (8.5)

- With Reduce motion on, the spinner stops on its first frame and reads as a hung app.
- Nothing stops a new animation from skipping the setting: a lint and a test.
- Durations and curves are scattered over four files: shared tokens.
- Notices close on a timer with no pause on hover or focus (WCAG 2.2.1).

### Visual design (9.5)

Text takes a step of one type scale (`theme::font`) and a title, heading or figure its role
(`text_title()` and the rest, one weight each); space a step of `kchess_ui::space`; every box one
radius; icons a step of `theme::icon_size`. Colours are `Palette`'s roles or named chess colours
in `theme::chess`, tints one of seven `Tint` steps, fades one of `theme::fade`'s, and shadows one of
two elevation levels matching GPUI Kit's own, with a border in their place in High contrast (ADR
0085). Lints (`raw_text_size`, `literal_spacing`, `raw_icon_size`, `raw_color`, `ad_hoc_shadow`,
`raw_opacity`, `raw_text_role`) keep each so; no colour, shadow or opacity is written outside the
theme. KChess's own 17 icons are filled outlines, as Fluent's are, and a 14 pt icon draws Fluent's
16 px drawing, which leaves it room. What remains:

- GPUI Kit's popovers, menus and dialogs keep their soft shadow and a hairline ring at 10% of the
  text colour in High contrast, where KChess's own surfaces draw a solid border.
- The chess colours (the board's marks, the eval bar, the explorer's bar) are Lichess's, the same
  in every theme; in dark mode the eval bar's and explorer's whites are the brightest things on
  the page.
- Not yet seen on macOS or Windows: the screenshots were taken on Linux with Mesa's software
  Vulkan.

### Consistency and design system (7)

- The 14 px medium heading is written out by hand in 39 places.
- Six variants of pills and tabs: `Tabs`, `Segmented` and `FilterChips`.
- The narrow breakpoint is defined five times with four values; card gaps are 10, 12 or 16.
- Try again is built by hand four times and is Retry once; spinners come in four sizes.
- Show more, Show all and View all name one action; the gallery lacks dialogs, inputs and the
  tokens themselves.

### Platform conventions (9)

Windows and Linux have the menus as a top-bar button opened by F10, with About, File, Exit or
Quit in their places; menus follow the window's state; dialog buttons take the platform's order
and Return never confirms a destructive one; key names are written the platform's way; F11 is
full screen and ⌘W closes Settings (ADR 0080). F1 opens KChess Help on Windows and Linux and ⌘?
on macOS, with Ctrl+? listing the shortcuts as GNOME does (ADR 0091). What remains:

- Alt alone does not open the menu on Windows, and the menu's items have no access keys
  (underlined letters), which Windows's guidelines ask for: GPUI Kit's popup menu has none.

### Input and efficiency (7.5)

- Shortcuts are not shown in tooltips on the controls that have them.
- Context menus only on move lists: History and Database rows, the sidebar, notifications;
  Shift+F10 and the Menu key.
- The sidebar's footer and Settings' categories are not in the Tab order; F6 between panes.
- Icon-only buttons at the 24 px minimum; no grab cursor while dragging a piece.

### Layout and adaptivity (9)

The smallest window is 640×620 of the app's pixels at every interface size, and the interface
size is held to the largest step whose smallest window fits the display; one size class, measured
from the page at Material's steps, lays out every page; History drops its secondary columns and
Settings shows its list or one category when compact (ADR 0081). Linux's X11 and Wayland windows
now take the new smallest size too, through a vendored backend (ADR 0089). What remains:

- The minimum-size patches are tested headless only: resize a real window at 200% on macOS and
  Windows; Linux has its smallest size from the patched backend but no real-window run either.

### Navigation and structure (9)

The top bar names the page and tab with Back and Forward beside it, and every page has a level-1
heading. What remains:

- Nineteen sidebar pages, seven under Lichess (Hick's law): group or merge them.

### Feedback and status (9)

One Activity item in the top bar names what runs and how far, on every page: imports, the puzzle
download, the endgame tablebases' download, reviews, syncing and Lichess waits; error notices stay
until closed and are kept in the notification list. What remains:

- The speech model's and Stockfish's downloads show their progress in Settings only.

### Error prevention and recovery (9)

File and download errors name their cause (`CoreError::caused_by`); a missing engine has one
message with Download; errors link to Settings sections by their names; "Cancel this game link?"
offers Keep link. What remains:

- Eight core messages are still a bare "Could not …" with no cause or next step ("Could not
  import the games.", "Could not reach Lichess"), and no test refuses a new one. How many of the
  other 400 name a next step has not been counted again since the baseline.

### Onboarding and help (6.5)

- No help content: the Help menu has Keyboard Shortcuts and What's New only. Help articles
  searched by Quick Pick, and Report a Problem.
- 26 of 40 empty states do not say what the space is for; nothing on a new profile says what
  works without an account.
- Storm, Streak, Rush, Arena, Swiss and centipawn are never explained.

### Writing (9)

British spelling, straight apostrophes, › between Settings' sections, "Could not", no "Avg." and
no Toggle in menus are held by `the_app_writes_one_way` (`tooling/xtask/src/wording.rs`). What
remains:

- The core's messages are outside that test, and still use an old name ("Game history is full")
  in places; the voice hints write "Didn't".

### Perceived performance (9)

The window now opens before the core, in its last place and theme, and fills in as the profile
loads; exports write off the main thread; Database and Friends draw only the rows in view; a
finished arena's results draw one page of 25 and a team's members one page of 20, each held by a
test; `local-move` times a move to its frame; and launch has budgets (ADR 0083). What remains:

- The budgets (500 ms to the window, 2 s to ready, 50 ms from a move to its frame) rest on the
  M5's figures: run `cargo xtask bench --budgets` on a low-end Windows laptop and a Linux desktop
  without a discrete GPU. CI times only the main thread's share, headless, on each platform
  (`docs/benchmarks/platforms.md`).

### Privacy and trust (9.5)

Lichess is asked for each permission when a feature first needs it, never for email, and an end to
end test holds it: a feature refused for a missing scope asks to reconnect, the browser is sent to
Lichess for that scope beside those already granted, and the feature then works
(`lichess_permissions.rs`). The privacy policy is built from the registry of hosts and opens
inside KChess from About; the ChatGPT row says what goes to OpenAI; Delete all data signs out,
removes the keychain key and erases the profile before it answers, so a crash before quitting
cannot leave it (ADR 0082, ADR 0090). What remains is outside KChess's control:

- A file another process holds open on Windows (an engine still running) is removed when KChess
  closes or next starts, not at once.

### Localization (4)

Dates, times, numbers and plural forms now follow the system's region, through ICU4X's CLDR
formatters (ADR 0084): the region is read on macOS (with its 24-hour switch), Windows (with its
short time) and Linux (`LC_ALL`, `LC_TIME`, `LANG`); the 58 fixed `strftime` pattern strings, Database's
and Insights' own month and weekday names, and the "," grouping in counts, percentages and sizes
go through one module (`kchess_ui::locale`), and a boundary test refuses a new fixed pattern.
What remains:

- No string catalog: about 4,000 user-visible strings and 1,100 formatted ones in the app,
  and 1,000 or more messages composed in the core. Estimated 30–45 engineer-days to externalize.
  Plurals keep English's two forms, chosen by `icu_plurals`, until the catalog brings the others.
- The formats are English's in the system's region (`en-DE` for `de-DE`), so month and weekday
  names stay English until real locales arrive; numbers written with `{:.1}` outside the shared
  helpers still use ".", and about five nouns still add "s" by hand.
- 167 physical edges and no logical ones, though GPUI Kit offers both.
- The stages left: a Fluent catalog with a pseudo-locale run of the layout audit (stage 2); every
  page through it (stage 3); logical edges and a right-to-left audit (stage 4); two real locales
  (stage 5).

## Progress

| Pull request | Rows it raises |
| --- | --- |
| #967 | Consistency (one spacing scale, with a lint) |
| #975 | Accessibility, Motion, Platform, Input, Navigation, Feedback, Errors, Onboarding, Writing |
| This pull request | Layout, Perceived performance, Privacy, Localization (the system's formats) |
| Visual design (`wt/visual2`) | Visual design (colour roles, tint and fade steps, two elevation levels, heading roles and outlined icons, each held by a lint) |
| `wt/nines` | Accessibility (the system's text size), Privacy (permissions end to end, erasing before quitting); Layout, Platform, Feedback and Perceived performance closer (Linux's smallest window, F1 for Help, tablebases in Activity, one page of results) |
