//! Settings' categories and the groups the sidebar lists them in, as any page names one to open
//! Settings at (`shell::open_settings`).

use gpui_kit::component::Icon;
use kchess_ui::icon;
use kchess_ui::text;

pub use kchess_contracts::types::SettingsSection as Section;

/// The groups of categories the sidebar lists while Settings is open, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionGroup {
    Interface,
    Play,
    Analysis,
    Lichess,
    System,
}

impl SectionGroup {
    pub const ALL: [SectionGroup; 5] = [
        SectionGroup::Interface,
        SectionGroup::Play,
        SectionGroup::Analysis,
        SectionGroup::Lichess,
        SectionGroup::System,
    ];

    pub fn heading(self) -> &'static str {
        match self {
            SectionGroup::Interface => text::nav::INTERFACE.as_str(),
            SectionGroup::Play => text::NAV_PLAY.as_str(),
            SectionGroup::Analysis => text::nav::ANALYSIS.as_str(),
            SectionGroup::Lichess => text::NAV_LICHESS.as_str(),
            SectionGroup::System => text::nav::SYSTEM.as_str(),
        }
    }

    /// Its categories, in the sidebar's order.
    pub fn sections(self) -> impl Iterator<Item = Section> {
        Section::ALL
            .iter()
            .copied()
            .filter(move |section| section.group() == self)
    }
}

pub trait SectionExt {
    fn label(self) -> &'static str;
    fn icon(self) -> Icon;
    fn group(self) -> SectionGroup;
}

impl SectionExt for Section {
    fn label(self) -> &'static str {
        match self {
            Section::Appearance => text::nav::APPEARANCE,
            Section::Themes => text::nav::THEMES,
            Section::Sound => text::nav::SOUND,
            Section::Notifications => text::nav::NOTIFICATIONS,
            Section::Gameplay => text::nav::GAMEPLAY,
            Section::Gestures => text::nav::GESTURES,
            Section::Voice => text::nav::VOICE_INPUT,
            Section::Engine => text::nav::CHESS_ENGINE,
            Section::Analysis => text::nav::CLOUD_EVALUATION,
            Section::Ai => text::nav::AI,
            Section::Accounts => text::nav::ACCOUNTS,
            Section::Online => text::nav::ONLINE_PLAY,
            Section::Storage => text::nav::STORAGE,
            Section::Updates => text::nav::UPDATES,
        }
        .as_str()
    }

    fn icon(self) -> Icon {
        icon(describe(self).0)
    }

    fn group(self) -> SectionGroup {
        describe(self).1
    }
}

/// Its icon and group, said once.
fn describe(section: Section) -> (&'static str, SectionGroup) {
    use SectionGroup as G;
    match section {
        Section::Appearance => ("palette", G::Interface),
        Section::Themes => ("swatch-book", G::Interface),
        Section::Sound => ("volume-2", G::Interface),
        Section::Notifications => ("bell", G::Interface),
        Section::Gameplay => ("chess-knight", G::Play),
        Section::Gestures => ("hand", G::Play),
        Section::Voice => ("mic", G::Play),
        Section::Engine => ("cpu", G::Analysis),
        Section::Analysis => ("cloud", G::Analysis),
        Section::Ai => ("lightbulb", G::Analysis),
        Section::Accounts => ("user", G::Lichess),
        Section::Online => ("globe", G::Lichess),
        Section::Storage => ("hard-drive", G::System),
        Section::Updates => ("refresh-cw", G::System),
    }
}
