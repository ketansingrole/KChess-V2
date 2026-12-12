//! The palette entity: opening, closing, the keys and running the chosen entry.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use kchess_ui::text;

use super::command::{Command, Group};
use super::made::{Made, Pasted, make};
use crate::prefs::ViewPreference;
use crate::quick_pick::{self, Mode};
use crate::settings::SettingsHandle;

const RECENT_KEPT: usize = 8;

pub(crate) struct CommandPalette {
    pub(super) input: Entity<InputState>,
    pub(crate) hints: bool,
    pub(super) open: bool,
    pub(super) selected: usize,
    /// The results but the page's commands: made when the query or what they read changes, never
    /// while drawing, so choosing among them with the keys or the pointer makes nothing again.
    made: Made,
    pasted: Pasted,
    /// While open, what the results read: the settings, the accounts, the online game and the
    /// shell. The keys shown beside them and the recent entries change only away from the
    /// palette, which closes it; the page's commands are read as they are shown.
    watching: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

/// The palette, from the shortcuts.
pub(crate) struct PaletteHandle(pub Entity<CommandPalette>);

impl Global for PaletteHandle {}

fn placeholder(mode: Mode, open: bool) -> &'static str {
    if !open {
        return text::app::SEARCH_2.as_str();
    }
    match mode {
        Mode::All => text::app::SEARCH_PAGES_AND_COMMANDS_TYPE_FOR.as_str(),
        Mode::Commands => text::app::TYPE_A_COMMAND.as_str(),
        Mode::Players => text::app::SEARCH_PLAYERS_YOU_FOLLOW_OR_TYPE.as_str(),
        Mode::Settings => text::app::SEARCH_SETTINGS.as_str(),
        Mode::Help => text::app::SEARCH_HELP.as_str(),
    }
}

impl CommandPalette {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> CommandPalette {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(text::app::SEARCH_2));
        kchess_ui::relabel::on_change(window, cx, Self::refresh);
        let subscriptions = vec![cx.subscribe_in(
            &input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Focus => {
                    this.open = true;
                    this.refresh(window, cx);
                    cx.notify();
                }
                // Anything else taking the keys closes it, as VS Code's quick pick does.
                InputEvent::Blur => {
                    this.open = false;
                    this.refresh(window, cx);
                    cx.notify();
                }
                // Typing opens it; text cleared on closing does not.
                InputEvent::Change => {
                    this.selected = 0;
                    if input.read(cx).focus_handle(cx).is_focused(window) {
                        this.open = true;
                    }
                    this.refresh(window, cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.run_selected(window, cx),
            },
        )];
        CommandPalette {
            input,
            hints: false,
            open: false,
            selected: 0,
            made: Made::Plain(Vec::new()),
            pasted: None,
            watching: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    /// After the query or `open` changed: the placeholder and the results for them.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        let text = placeholder(quick_pick::parse(&query).0, self.open);
        self.input
            .update(cx, |input, cx| input.set_placeholder(text, window, cx));
        self.make_results(cx);
    }

    /// Make the results for the query and the app as they are now; closed, there are none, and
    /// nothing is watched.
    fn make_results(&mut self, cx: &mut Context<Self>) {
        if !self.open {
            self.made = Made::Plain(Vec::new());
            self.pasted = None;
            self.watching = Vec::new();
            return;
        }
        if self.watching.is_empty() {
            self.watch(cx);
        }
        let query = self.input.read(cx).value().to_string();
        self.made = make(&query, &mut self.pasted, cx);
    }

    /// Something the results read changed while open.
    fn inputs_changed(&mut self, cx: &mut Context<Self>) {
        self.make_results(cx);
        cx.notify();
    }

    /// Watch what the results read, for as long as the palette is open.
    fn watch(&mut self, cx: &mut Context<Self>) {
        let settings = cx.global::<SettingsHandle>().0.clone();
        let accounts = crate::accounts::handle(cx);
        let online = crate::online::handle(cx);
        self.watching = vec![
            cx.observe(&settings, |this, _, cx| this.inputs_changed(cx)),
            cx.observe(&accounts, |this, _, cx| this.inputs_changed(cx)),
            cx.observe(&online, |this, _, cx| this.inputs_changed(cx)),
        ];
        let palette = cx.weak_entity();
        self.watching.extend(crate::shell::observe_shell(
            move |cx| {
                palette.update(cx, Self::inputs_changed).ok();
            },
            cx,
        ));
    }

    /// ⌘K, or ⇧⌘P with `>`: open with `prefix` typed.
    pub(crate) fn show(&mut self, prefix: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        self.selected = 0;
        let prefix = prefix.to_string();
        self.input.update(cx, |input, cx| {
            input.set_value(prefix, window, cx);
            input.focus(window, cx);
        });
        self.refresh(window, cx);
        cx.notify();
    }

    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.selected = 0;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        window.blur(cx);
        self.refresh(window, cx);
        cx.notify();
    }

    /// The results shown now, closed none.
    pub(super) fn shown(&self, cx: &App) -> Vec<Group> {
        if self.open {
            self.made.shown(cx)
        } else {
            Vec::new()
        }
    }

    /// The results, in the order they are shown.
    fn entries(&self, cx: &App) -> Vec<Command> {
        self.shown(cx)
            .into_iter()
            .flat_map(|group| group.items.into_iter().map(|(command, _)| command))
            .collect()
    }

    fn run_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.entries(cx);
        let command = entries
            .get(self.selected.min(entries.len().saturating_sub(1)))
            .cloned();
        if let Some(command) = command {
            self.run(command, window, cx);
        }
    }

    pub(super) fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(prefix) = command.prefix {
            self.show(prefix, window, cx);
            return;
        }
        let recent = crate::prefs::get(cx)
            .palette_recent
            .clone()
            .unwrap_or_default();
        crate::prefs::set(
            cx,
            ViewPreference::PaletteRecent(Some(quick_pick::push_recent(
                &recent,
                &command.id,
                RECENT_KEPT,
            ))),
        );
        self.close(window, cx);
        let run = command.run.clone();
        window.defer(cx, move |window, cx| run(window, cx));
    }

    pub(super) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "escape" if self.open => {
                self.close(window, cx);
                cx.stop_propagation();
            }
            "down" => {
                let count = self.entries(cx).len();
                if count > 0 {
                    self.selected = (self.selected + 1) % count;
                }
                cx.stop_propagation();
                cx.notify();
            }
            "up" => {
                let count = self.entries(cx).len();
                if count > 0 {
                    self.selected = (self.selected + count - 1) % count;
                }
                cx.stop_propagation();
                cx.notify();
            }
            // Backspace on an empty mode drops back to plain search.
            "backspace" => {
                let query = self.input.read(cx).value().to_string();
                if query.chars().count() == 1 && quick_pick::parse(&query).0 != Mode::All {
                    self.input
                        .update(cx, |input, cx| input.set_value("", window, cx));
                    self.refresh(window, cx);
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn init(window: &mut Window, cx: &mut App) -> Entity<CommandPalette> {
    let palette = cx.new(|cx| CommandPalette::new(window, cx));
    cx.set_global(PaletteHandle(palette.clone()));
    palette
}
