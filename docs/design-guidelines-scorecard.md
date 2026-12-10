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
| Accessibility | 6.5 | 9 | 9.5 |
| Motion and animation | 8.5 | 9.5 | 9.5 |
| Visual design | 6.5 | 9.5 | 9.5 |
| Consistency and design system | 7 | 9.5 | 9.5 |
| Platform conventions | 6 | 9 | 9.5 |
| Input and efficiency | 7.5 | 9.5 | 9.5 |
| Layout and adaptivity | 7.5 | 9 | 9.5 |
| Navigation and structure | 7.5 | 9 | 9.5 |
| Feedback and status | 8 | 9 | 9.5 |
| Error prevention and recovery | 7 | 9 | 9.5 |
| Onboarding and help | 6.5 | 9.5 | 9.5 |
| Writing | 7 | 9 | 9.5 |
| Perceived performance | 8 | 9 | 9.5 |
| Privacy and trust | 7.5 | 9 | 9.5 |
| Localization | 2 | 9.5 | 9.5 |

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

### Accessibility (6.5)

- Page text is invisible to a screen reader: GPUI exposes only elements with an id and a role,
  so headings, clocks, player names, the eval bar and the engine line are not read (WCAG 1.3.1,
  4.1.2). Give headings `Role::Heading`, the clock a timer's role, the eval bar a meter's, and
  hold page text to the audit.
- Notices are never announced (WCAG 4.1.3), nor the illegal-move message.
- The board's keyboard cursor reaches 1.08–2.2:1 against the squares and the kit's controls get a
  1 px focus line (WCAG 2.4.7, 2.4.13): a two-tone ring on the board and a 2 px ring on controls.
- Text field and switch borders are 1.5:1 (light) and 1.8:1 (dark), and the selected tab differs
  from its neighbours by 1.08:1 (WCAG 1.4.11): lift the accented border to 3:1.
- Five presets put body text under 4.5:1 (ayu light 2.61, monokai 2.64, aura 2.84, onedarkpro
  2.99, nord 3.50) and warning text drops to 1.68 (WCAG 1.4.3): hold every preset to AA.
- Increase Contrast, Windows contrast themes and the system's text size are not read (HIG
  Accessibility).
- The review chart's judgments differ by color alone (WCAG 1.4.1); notification rows cannot be
  reached by keyboard; notices with Undo close on a timer (WCAG 2.2.1).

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

### Consistency and design system (9.5)

One component per role (ADR 0200). A control's label is `text_label()`, never 14 px medium by
hand; a spinner is `spinner(SpinnerSize::…)`, one of three sizes beside a caption, beside text or
filling a page; Try again is `try_again`, `try_again_inline` or `try_again_beside`; cards and
tiles stand `space::CARD_GAP` apart; the top bar has one breakpoint (`top_bar_roomy`) and pages
take theirs from `SizeClass`. Pills draw two looks, filter pills and segments, from one widget.
One action has one name: Show all, Show more and Show less, never View all, See more, Load more,
Show fewer, More, Less or Retry. Lints keep each so (`raw_text_role` now takes the label size,
`hand_built_try_again`, `raw_breakpoint`, and the wording check's one name per action). The
gallery shows the tokens themselves (type scale, text roles, spacing, radii, elevation, icon sizes,
colour roles), inputs and dialogs beside the widgets, and a test draws every sample in a light and
a dark theme. What remains:

- The moves panel's narrow layout is a container query on the panel's own width (400 px), not a
  size class; by design, but a second kind of breakpoint.
- GPUI Kit's own components (menus, popovers, dialogs) keep their own metrics where KChess's
  widgets wrap them.

### Platform conventions (6)

- No menu at all on Windows and Linux: View, Go, Window and Help (Quit too) are unreachable
  but by key. A primary menu in the top bar, opened by F10 and Alt (Windows, GNOME HIG).
- Cancel comes first on Windows, where the primary button leads (Windows dialog guidelines).
- Menu items never change: Toggle Sidebar and Toggle Full Screen never read Show or Hide, nothing
  is checked or disabled (HIG The menu bar).
- No About item, no File menu, Find in View rather than Edit, no ⌘? for Help.
- ⌘W with Settings open closes the window behind it.
- No F11, F1 or Ctrl+? outside macOS; Windows shows ⇧ P rather than Ctrl+Shift+P.
- Return confirms a destructive dialog, where the HIG makes Cancel the default.

### Input and efficiency (9.5)

A control with a shortcut shows it in its tooltip as GPUI Kit's key chip (Flip board, Zen mode,
Copy FEN, Notifications and the top bar's), and menu items show theirs (the analysis menu's Undo,
Redo and Copy PGN). History and Database rows have context menus, opened by right-click,
Shift+F10 or, outside macOS, the Menu key; so do sidebar rows (Open, the page's help article,
Show or Hide Sidebar), and Shift+F10 or the Menu key opens the same menu on the row the arrows
chose, through a patch to the vendored GPUI Kit (ADR 0200). Each notification has a More actions
button, a Tab stop, offering Open, Mark as read and Dismiss. The sidebar's footer and Settings'
categories are in the Tab order (one stop each, arrows within, as the HIG's sidebars); F6 moves
between panes. Icon-only buttons are 28 px, the HIG's macOS default, not the 24 px minimum, and
the `small_icon_button` lint refuses a small icon-only button without its target; a dragged
piece shows the grabbing cursor. Tests tab to Settings, open a sidebar row's menu by Shift+F10
after the arrows, and tab to a notification's More actions to mark it read and dismiss it. What
remains:

- A notification still has no right-click menu: GPUI Kit's popover closes on a press outside it,
  and a context menu is drawn outside it. The More actions button offers the same actions.

### Layout and adaptivity (9)

The smallest window is 640×620 of the app's pixels at every interface size, and the interface
size is held to the largest step whose smallest window fits the display; one size class, measured
from the page at Material's steps, lays out every page; History drops its secondary columns and
Settings shows its list or one category when compact (ADR 0081). What remains:

- Linux's GPUI backend has no minimum size of its own: the window grows to it on each zoom change
  but can be dragged below it. Patch the X11 and Wayland windows as macOS and Windows are.
- The minimum-size patch is tested headless only: resize a real window at 200% on macOS and
  Windows.

### Navigation and structure (7.5)

- No page title on screen, and back and forward only by key, gesture or menu (NN/g 1, 6).
- Nineteen sidebar pages, seven under Lichess; "Play" is a group and a row; your own games go by
  four names.

### Feedback and status (8)

- The top bar says Working… and nothing else; imports, downloads and reviews show no progress
  away from their page. One Activity item with what runs and its progress.
- Error notices close after five seconds and are not kept in the notification list.

### Error prevention and recovery (7)

- About 15% of 313 core messages name a remedy; 72 are a bare "Could not …"; a full disk reads
  "Could not save the games." Name the cause and the next step.
- Errors send people to Settings sections by names they no longer have, as text, not as a button.
- Four different missing-engine messages: one, with Download.
- "Cancel this game link?" offers Cancel link beside Cancel; buttons disabled offline do not say
  why.

### Onboarding and help (9.5)

Every page has a help article (a test holds it), searched by Quick Pick and opened at the shown
page's article by the Help menu's KChess Help and from a sidebar row's menu. Help explains Storm,
Streak, Rush, Arena, Swiss and centipawn loss where they are used, and every empty state says what
its space is for. Report a Problem, in the Help menu, the account menu and About, takes what
happened, saves it with the diagnostics (version, platform, recent log, private details removed)
in one file, then opens a new issue with the description filled in. There is no tour: KChess
teaches in context and in its help, which the HIG's onboarding asks to be fast and optional
(ADR 0200). What remains:

- Help has no key of its own: F1 and ⌘? open Keyboard Shortcuts.
- The issue page is on GitHub: filing the report itself needs a browser and an account there.

### Writing (7)

- British and American spelling mixed; 138 straight apostrophes against 34 curly; › and → both
  separate a path; Could not and Couldn't both used; Toggle in menu titles; sentence case in a
  title-case menu bar; Puzzles' Solution cut to Sol…; Avg.; "white" for the side.

### Perceived performance (9)

The window now opens before the core, in its last place and theme, and fills in as the profile
loads; exports write off the main thread; Database and Friends draw only the rows in view; `local-move` times
a move to its frame; and launch has budgets (ADR 0083). What remains:

- The budgets (500 ms to the window, 2 s to ready, 50 ms from a move to its frame) rest on the
  M5's figures: run `cargo xtask bench --budgets` on a low-end Windows laptop and a Linux desktop
  without a discrete GPU. CI times only the main thread's share, headless, on each platform
  (`docs/benchmarks/platforms.md`).
- A tournament's results (up to 1,000) and a team's members still draw every row: give them
  the list Database and Friends use (`widgets::fit_long_list`).

### Privacy and trust (9)

Lichess is asked for each permission when a feature first needs it, never for email; the privacy
policy is built from the registry of hosts and opens inside KChess from About; the ChatGPT row
says what goes to OpenAI; Delete all data signs out, removes the keychain key and erases the
profile (ADR 0082). What remains:

- An end-to-end test of a feature's permission asked after sign-in, through the browser.
- Delete all data erases the profile when KChess quits: erase it before quitting, so a crash in
  between cannot leave it.

### Localization (9.5)

Dates, times, numbers and plural forms follow the system's region, through ICU4X's CLDR
formatters (ADR 0084): the region is read on macOS (with its 24-hour switch), Windows (with its
short time) and Linux (`LC_ALL`, `LC_TIME`, `LANG`); the 58 fixed `strftime` pattern strings, Database's
and Insights' own month and weekday names, and the "," grouping in counts, percentages and sizes
go through one module (`kchess_ui::locale`), and a boundary test refuses a new fixed pattern.

The app's words live in a Fluent catalog (ADR 0201): 3,478 messages in 28 files under
`crates/kchess-ui/src/text/`, one per page, the shell and each shared crate, compiled in and read
through typed lookups (`kchess_ui::text`). Every page, the shared UI crates and all of
`apps/gpui/src` (the shell, menus, Quick Pick, dialogs, notifications, updates) read from it. 47
messages put a count beside a noun and take CLDR's plural forms through Fluent (`text::Count`), so
no code adds "s" by hand; numbers in messages take the region's grouping and decimal mark. A test
fails when the code names a message the catalog lacks, gives it other arguments, or the catalog
holds one nothing names. A lint (`literal_text`, `cargo xtask lints`) refuses literal words in
every one of those files, and the wording checks (British spelling, straight apostrophes, no
boilerplate) read the catalog as well as the code. A pseudo-locale (accented, 40 per cent longer,
bracketed; `KCHESS_PSEUDO_LOCALE=1` in development builds) runs the layout audit over every page
at every audit size, and nothing is cut off or overlaps; it found six layouts that broke when
words grew (Tournaments' toolbar, Analysis's tool tabs, Settings' rows, Board editor's castling
boxes, Puzzles' empty-board buttons, a one-symbol segment), which now wrap or shorten.

The layout reads right to left (ADR 0202). Every row is `kchess_ui::direction::h_flex`, which
follows the language's direction, and the 123 edges outside the board and the charts are logical
(`pad_start`, `inset_end`, `border_start_1`, `text_align_end`…); GPUI Kit's components follow the
same direction, set from the language. Direction-bearing icons (chevrons, arrows, the sidebar's
panel) mirror; the board, the charts and Tournaments' timeline do not, by design. Fluent's
isolation marks are on in right-to-left languages. A right-to-left pseudo-locale
(`KCHESS_PSEUDO_LOCALE=rtl`) runs the layout audit over every page at every size and checks that
the sidebar and the page title sit on the right; a lint (`physical_edge`) refuses a new physical
edge or a left-to-right-only row.

German and Arabic ship (ADR 0203): every one of the 3,503 en-GB messages has a German and an Arabic
entry, drafted by machine and marked in every file as awaiting review by native speakers. A test
fails when an entry is missing, names other variables or cannot be read; a message missing at run
time reads in English. The language follows the system's, and Settings › Appearance › Language
overrides it (System, English (UK), Deutsch, العربية), redrawing every window and relabelling the
menus at once; dates and numbers take the chosen language in the system's region. Variant, speed,
piece and side names come from the catalog, not from `kchess-domain`'s English labels. The layout
audit runs every page at every size in German and in Arabic as well as under both pseudo-locales.
The core's messages carry ids (ADR 0205): its errors, notices, status lines, the activity feed,
insight bands and the service's start and refusal reasons are entries of one more catalog
(`crates/kchess-domain/src/said/`), sent as an id with typed arguments beside the English text
the log and older clients read; plurals and case-dependent sentences are Fluent selectors, never
English joined in code. The app writes each in the language shown, and every entry has a German
and an Arabic draft. The sign-in page the core serves to the browser follows the browser's
language. Two boundary tests refuse a literal or `format!` written into `Said::data` in the
core-side crates and a contract field of words typed as a String; `CoreError` cannot be made from
a string. Pages kept open relabel when the language changes (ADR 0204): inputs' placeholders and
fixed selects rebuild through the notification the menus use, and a test opens every page,
switches to German, and fails on any English label left on a page that was not reopened.
`kchess-domain` writes no sentence of its own (ADR 0206): FEN problems, game-end reasons, the
computer game's verdicts, the online game's notifications, the coach's reasons and clues,
practice ratings, drills' statuses and fallback names ("Opponent", "Stockfish level 3") return
ids of the same catalog; game-end reasons are still stored in English, as earlier
releases read them, and mapped back to their ids when read. A boundary test reads every literal
in `kchess-domain` and fails on a new sentence a player would read. Failures a page keeps until
the next attempt hold the id and are written when drawn, so they too change with the language.
The contracts' argument checks refuse with ids too (ADR 0207): some 190 refusals such as
"Searches are limited to 100 characters." are entries of the same catalog, now 1,014 entries, and
the boundary test reads `kchess-contracts/src/check` as it reads `kchess-domain`.

What remains:

- **Outside KChess's control: a native review.** The German and Arabic catalogs, the app's 3,503
  entries and the core's 1,014, are machine drafts, marked as such in every file and still
  unreviewed. The score assumes a native reviewer signs them off; until then they may read
  stiffly or wrongly in places.
- Data stays as it is, by design, and the boundary test lists it (`DATA_FIELDS`): Lichess's own
  reasons, descriptions and chat, a player's notes and messages, file and folder names in a reason,
  a library's or the system's error text inside a message, notifications kept as they were shown,
  PGN tags and names. `kchess-domain` lists what it writes on purpose (`DOMAIN_DATA`): PGN names and
  events, variants' PGN names, the coach's prompts to a language model, log lines and the keys of
  lesson and endgame groups. Lesson and course content (titles, steps and hints in the bundled
  lesson data), engine levels' names, opening names and the bundled endgame drills stay English
  chess data. Voice input and its commands stay English.
- A failure shown once as a notice, or kept by a quit dialog, is written when it is shown and
  keeps that language.
- The right-to-left lint reads syntax: an edge written into a `StyleRefinement`, or a
  `div().flex()` row, passes it, and only the audit sees them. How macOS's traffic lights and
  Windows' caption buttons sit beside a right-to-left layout is not verified.

## Progress

| Pull request | Rows it raises |
| --- | --- |
| #967 | Consistency (one spacing scale, with a lint) |
| #975 | Accessibility, Motion, Platform, Input, Navigation, Feedback, Errors, Onboarding, Writing |
| This pull request | Layout, Perceived performance, Privacy, Localization (the system's formats) |
| Visual design (`wt/visual2`) | Visual design (colour roles, tint and fade steps, two elevation levels, heading roles and outlined icons, each held by a lint) |
| Localization (`wt/l10n2`) | Localization (a Fluent catalog every page reads, a lint over all of them and a pseudo-locale audit of every page; right to left; German and Arabic drafts with a Language setting; pages relabel live; the core's, the domain's and the argument checks' messages carry ids) |
| Input, onboarding, consistency (`wt/polish`) | Consistency (one component per role, one name per action, the tokens in the gallery, each held by a lint), Input (keys in tooltips and menus, sidebar rows' menus by mouse and Shift+F10, notifications' More actions, 28 px icon targets with a lint), Onboarding (help for every page, opened in place; Report a Problem in KChess) |
