//! Each stored setting's name and category, by its stored name (`soundVolume`): the Undo notice
//! names a changed setting by it, and a category's Restore defaults puts its settings back as a
//! new profile has them, with that notice's Undo instead of a question first. A row's reset
//! button (`Shown::reset`) does the same for its one setting.

use std::sync::LazyLock;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use kchess_contracts::types::Settings;
use kchess_ui::text;
use kchess_ui_app::settings::SettingKey;

use super::{Section, TOGGLES, Toggle};
use kchess_ui::icon;

/// The stored settings that are not yes/no toggles (`TOGGLES`), named as their Settings rows.
const OTHERS: [(SettingKey, kchess_ui::text::Message, Section); 15] = [
    (
        SettingKey::Appearance,
        text::settings::APPEARANCE,
        Section::Themes,
    ),
    (
        SettingKey::LightTheme,
        text::settings::LIGHT_MODE_THEME,
        Section::Themes,
    ),
    (
        SettingKey::DarkTheme,
        text::settings::DARK_MODE_THEME,
        Section::Themes,
    ),
    (
        SettingKey::BoardTheme,
        text::settings::BOARD_THEME,
        Section::Appearance,
    ),
    (
        SettingKey::PieceSet,
        text::settings::PIECE_SET,
        Section::Appearance,
    ),
    (
        SettingKey::PieceAnimation,
        text::settings::PIECE_ANIMATION,
        Section::Appearance,
    ),
    (
        SettingKey::Coordinates,
        text::settings::BOARD_COORDINATES,
        Section::Appearance,
    ),
    (
        SettingKey::FigurineNotation,
        text::settings::PIECE_NOTATION,
        Section::Appearance,
    ),
    (
        SettingKey::SoundVolume,
        text::settings::VOLUME,
        Section::Sound,
    ),
    (
        SettingKey::Promotion,
        text::settings::PAWN_PROMOTION,
        Section::Gameplay,
    ),
    (
        SettingKey::EngineLevels,
        text::settings::COMPUTER_LEVELS,
        Section::Gameplay,
    ),
    (
        SettingKey::CorrespondencePoll,
        text::settings::CHECK_CORRESPONDENCE_GAMES,
        Section::Online,
    ),
    (
        SettingKey::EnginePath,
        text::settings::ENGINE,
        Section::Engine,
    ),
    (
        SettingKey::CloseAction,
        text::settings::WHEN_YOU_CLOSE_THE_WINDOW,
        Section::Notifications,
    ),
    (
        SettingKey::ReviewAuto,
        text::settings::REVIEW_MY_GAMES_AUTOMATICALLY,
        Section::Engine,
    ),
];

/// Settings Restore defaults leaves: the engine is a file the person chose, not a preference.
const KEPT: [SettingKey; 1] = [SettingKey::EnginePath];

/// The settings a new profile starts with.
static DEFAULTS: LazyLock<Option<Settings>> = LazyLock::new(|| {
    kchess_contracts::defaults::default_settings()
        .map_err(|cause| {
            crate::log::write(
                kchess_contracts::Level::Warn,
                "settings",
                &format!("The default settings could not be read: {cause}"),
            )
        })
        .ok()
});

/// The stored setting each of `TOGGLES` turns on and off, in their order.
static TOGGLE_KEYS: LazyLock<Vec<Option<SettingKey>>> =
    LazyLock::new(|| TOGGLES.iter().map(flipped_key).collect());

/// The stored setting `toggle` turns on and off.
fn flipped_key(toggle: &Toggle) -> Option<SettingKey> {
    let defaults = DEFAULTS.as_ref()?;
    let mut flipped = defaults.clone();
    (toggle.set)(&mut flipped, !(toggle.on)(defaults));
    match crate::settings::changes(defaults, &flipped).as_slice() {
        [change] => Some(change.key),
        _ => None,
    }
}

/// The toggles, each with the stored setting it turns on and off.
fn toggles() -> impl Iterator<Item = (&'static Toggle, Option<SettingKey>)> {
    TOGGLES.iter().zip(TOGGLE_KEYS.iter().copied())
}

/// What a stored setting is called, as its row or Quick Pick names it: with whether it is a
/// yes/no toggle.
pub fn name(key: SettingKey) -> Option<(&'static str, bool)> {
    toggles()
        .find(|(_, of)| *of == Some(key))
        .map(|(toggle, _)| (toggle.label().as_str(), true))
        .or_else(|| {
            OTHERS
                .iter()
                .find(|(other, _, _)| *other == key)
                .map(|(_, name, _)| (name.as_str(), false))
        })
}

/// The stored settings of `section` that Restore defaults puts back.
fn section_keys(section: Section) -> Vec<SettingKey> {
    toggles()
        .filter(|(toggle, _)| toggle.section == section)
        .filter_map(|(_, key)| key)
        .chain(
            OTHERS
                .iter()
                .filter(|(_, _, of)| *of == section)
                .map(|(key, _, _)| *key),
        )
        .filter(|key| !KEPT.contains(key))
        .collect()
}

/// The stored setting the toggle `id` (`TOGGLES`) turns on and off.
pub(crate) fn toggle_key(id: &str) -> Option<SettingKey> {
    toggles()
        .find(|(toggle, _)| toggle.id == id)
        .and_then(|(_, key)| key)
}

/// What a setting row's reset puts back: its stored setting in `settings` (as shown now), and
/// how the row words a value of it (the default its tooltip names), read from a new profile's
/// settings.
pub(crate) struct Reset<'a> {
    pub settings: &'a Settings,
    key: SettingKey,
    describe: Box<dyn FnOnce(&Settings) -> SharedString>,
}

impl<'a> Reset<'a> {
    pub(crate) fn new(
        key: SettingKey,
        settings: &'a Settings,
        describe: impl FnOnce(&Settings) -> SharedString + 'static,
    ) -> Self {
        debug_assert!(name(key).is_some(), "no stored setting {key:?}");
        Reset {
            settings,
            key,
            describe: Box::new(describe),
        }
    }

    /// A yes/no setting, whose default is On or Off.
    pub(crate) fn toggle(toggle: &'static Toggle, settings: &'a Settings) -> Option<Self> {
        let on = toggle.on;
        let key = toggle_key(toggle.id)?;
        Some(Reset::new(key, settings, move |defaults| {
            SharedString::new_static(if on(defaults) {
                text::settings::ON.as_str()
            } else {
                text::settings::OFF.as_str()
            })
        }))
    }
}

/// The settings as shown, to tell which rows differ from a new profile.
pub(crate) struct Shown(Settings);

impl Shown {
    pub(crate) fn of(settings: &Settings) -> Self {
        Shown(settings.clone())
    }

    /// The reset button of the row titled `title`, while its setting differs from a new
    /// profile's: it puts the default back through the Undo notice, as Restore defaults does.
    pub(crate) fn reset(&self, title: &str, reset: Reset) -> Option<AnyElement> {
        let Reset { key, describe, .. } = reset;
        if KEPT.contains(&key) || is_default(key, &self.0) {
            return None;
        }
        let default = describe(DEFAULTS.as_ref()?);
        Some(
            crate::widgets::setting_reset_button(
                SharedString::from(format!("reset-{}", key.stored_name())),
                text::settings::reset_to_default(&default).into(),
                text::settings::reset_to_default_2(title, &default).into(),
                move |_, _, cx| {
                    let Some(defaults) = DEFAULTS.as_ref() else {
                        return;
                    };
                    let (defaults, keys) = (defaults.clone(), [key]);
                    crate::settings::change(cx, move |settings| {
                        *settings = crate::settings::reset(settings, &defaults, &keys);
                    });
                },
            )
            .into_any_element(),
        )
    }
}

/// Whether `settings` holds `key` as a new profile has it.
pub fn is_default(key: SettingKey, settings: &Settings) -> bool {
    DEFAULTS
        .as_ref()
        .is_some_and(|defaults| key.same(settings, defaults))
}

/// Restore defaults for `section` (Settings' header), while any of its settings differs from a
/// new profile's.
pub fn restore(section: Section, settings: &Settings) -> Option<impl IntoElement> {
    let keys = section_keys(section);
    if keys.iter().all(|key| is_default(*key, settings)) {
        return None;
    }
    let defaults = DEFAULTS.clone()?;
    Some(
        Button::new("restore-defaults")
            .ghost()
            .small()
            .icon(icon("rotate-ccw"))
            .label(text::settings::RESTORE_DEFAULTS)
            .accessibility_label(SharedString::from(text::settings::restore_defaults_2(
                section.label(),
            )))
            .on_click(move |_, _, cx| {
                let (defaults, keys) = (defaults.clone(), keys.clone());
                crate::settings::change(cx, move |settings| {
                    *settings = crate::settings::reset(settings, &defaults, &keys);
                });
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::{KEPT, OTHERS, Section, SettingKey, TOGGLES, flipped_key, name, section_keys};
    use std::collections::BTreeSet;

    /// Every stored setting has one name, from its toggle or `OTHERS`, and one category whose
    /// Restore defaults puts it back (but the engine chosen).
    #[test]
    fn every_setting_is_named_and_restored_with_one_category() {
        let toggled: Vec<SettingKey> = TOGGLES
            .iter()
            .map(|toggle| flipped_key(toggle).unwrap_or_else(|| panic!("{} sets one", toggle.id)))
            .collect();
        let others: Vec<SettingKey> = OTHERS.iter().map(|(key, _, _)| *key).collect();
        let all: BTreeSet<&str> = toggled
            .iter()
            .chain(&others)
            .map(|key| key.stored_name())
            .collect();
        assert_eq!(
            all.len(),
            toggled.len() + others.len(),
            "a setting named twice"
        );
        let stored: BTreeSet<&str> = SettingKey::ALL
            .iter()
            .map(|key| key.stored_name())
            .collect();
        assert_eq!(all, stored);
        for key in SettingKey::ALL {
            assert!(name(*key).is_some(), "{key:?} has no name");
        }
        let restored: Vec<SettingKey> = Section::ALL.into_iter().flat_map(section_keys).collect();
        let expected = SettingKey::ALL
            .iter()
            .filter(|key| !KEPT.contains(key))
            .count();
        assert_eq!(restored.len(), expected, "{restored:?}");
    }
}
