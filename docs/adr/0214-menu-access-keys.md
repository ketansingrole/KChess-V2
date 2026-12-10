# 0214. Menus have access keys on Windows and Linux

Status: Accepted, 2026-12-10. Adds to 0080.

## Context
Windows's guidelines give every menu and menu item an access key, an underlined letter that Alt
and the letter reach, and Alt pressed alone opens the menu bar. GNOME's menus take Alt and a
letter too. KChess's menus on Windows and Linux are one button in the top bar, opened by F10
(0080), whose items had no letters.

GPUI Kit's popup menu draws an item's label as plain text and has no access keys. It does draw an
item from an element of the app's own, so an item can underline its letter. A submenu's row is
only a label, so the menu names in the F10 list cannot be underlined. Its buttons have no access
keys either, and KChess's dialogs give their buttons Return and Escape (0080).

## Decision
- Each menu and item takes the first free letter of its words' initials, then of any letter
  (`primary_menu::access_keys`). The items of a menu are drawn with that letter underlined.
- Alt with a menu's letter (Alt+F, E, V, G, W, H) opens that menu on its own under the menu
  button. Its items' letters choose them, as does a menu's letter in the F10 list.
- On Windows, Alt pressed and released alone opens and closes the menu, as it does a menu bar.
- Not on macOS, whose menu bar is the system's and takes ⌥ for typing.

## Consequences
The menu names in the F10 list keep working by their letters but are not underlined, until
GPUI Kit lets a submenu's row be drawn by the app. Dialog buttons have no access keys.

## Where
- `apps/gpui/src/primary_menu.rs`: `access_keys`, `AltAlone`, `PrimaryMenu::pressed`
- `apps/gpui/src/menu.rs`: `bind_keys`, `OpenFileMenu` and the other menus' actions
- `apps/gpui/src/shell.rs`: Alt alone, on the workspace
