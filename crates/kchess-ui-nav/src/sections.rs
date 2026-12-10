//! Settings' categories and the groups the sidebar lists them in, as any page names one to open
//! Settings at (`shell::open_settings`).

use gpui_kit::component::Icon;
use kchess_ui::icon;
use kchess_ui::text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Appearance,
    Themes,
    Gameplay,
    Gestures,
    Online,
    Analysis,
    Ai,
    Sound,
    Notifications,
    Voice,
    Engine,
    Accounts,
    /// Everything KChess keeps on this computer and downloads, with the disk's free space.
    Storage,
    Updates,
}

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
            .into_iter()
            .filter(move |section| section.group() == self)
    }
}

impl Section {
    /// Every category, in the sidebar's order.
    pub const ALL: [Section; 14] = [
        Section::Appearance,
        Section::Themes,
        Section::Sound,
        Section::Notifications,
        Section::Gameplay,
        Section::Gestures,
        Section::Voice,
        Section::Engine,
        Section::Analysis,
        Section::Ai,
        Section::Accounts,
        Section::Online,
        Section::Storage,
        Section::Updates,
    ];

    pub fn label(self) -> &'static str {
        self.describe().0
    }

    pub fn icon(self) -> Icon {
        icon(self.describe().1)
    }

    pub fn group(self) -> SectionGroup {
        self.describe().2
    }

    /// Its name, icon and group, said once.
    fn describe(self) -> (&'static str, &'static str, SectionGroup) {
        use SectionGroup as G;
        match self {
            Section::Appearance => (text::nav::APPEARANCE.as_str(), "palette", G::Interface),
            Section::Themes => (text::nav::THEMES.as_str(), "swatch-book", G::Interface),
            Section::Sound => (text::nav::SOUND.as_str(), "volume-2", G::Interface),
            Section::Notifications => (text::nav::NOTIFICATIONS.as_str(), "bell", G::Interface),
            Section::Gameplay => (text::nav::GAMEPLAY.as_str(), "chess-knight", G::Play),
            Section::Gestures => (text::nav::GESTURES.as_str(), "hand", G::Play),
            Section::Voice => (text::nav::VOICE_INPUT.as_str(), "mic", G::Play),
            Section::Engine => (text::nav::CHESS_ENGINE.as_str(), "cpu", G::Analysis),
            Section::Analysis => (text::nav::CLOUD_EVALUATION.as_str(), "cloud", G::Analysis),
            Section::Ai => (text::nav::AI.as_str(), "lightbulb", G::Analysis),
            Section::Accounts => (text::nav::ACCOUNTS.as_str(), "user", G::Lichess),
            Section::Online => (text::nav::ONLINE_PLAY.as_str(), "globe", G::Lichess),
            Section::Storage => (text::nav::STORAGE.as_str(), "hard-drive", G::System),
            Section::Updates => (text::nav::UPDATES.as_str(), "refresh-cw", G::System),
        }
    }
}
