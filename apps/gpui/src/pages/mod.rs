//! The app's pages, one per sidebar entry: each describes itself once as a `PageView`
//! (`kchess_ui_nav::page`), and the registry below lists them in the sidebar's order.

pub(crate) use kchess_page_analysis as analysis;
pub(crate) use kchess_page_books as books;
pub(crate) use kchess_page_computer as computer;
pub(crate) use kchess_page_database as database;
pub(crate) use kchess_page_editor as editor;
pub(crate) use kchess_page_friends as friends;
pub(crate) use kchess_page_history as history;
pub(crate) use kchess_page_home as home;
pub(crate) use kchess_page_insights as insights;
pub(crate) use kchess_page_local as local;
pub(crate) use kchess_page_online as online;
pub(crate) use kchess_page_openings as openings;
pub(crate) use kchess_page_players as players;
pub(crate) use kchess_page_practice as practice;
pub(crate) use kchess_page_puzzles as puzzles;
pub(crate) use kchess_page_settings as settings;
pub(crate) use kchess_page_studies as studies;
pub(crate) use kchess_page_teams as teams;
pub(crate) use kchess_page_tournaments as tournaments;
pub(crate) use kchess_page_watch as watch;

pub(crate) use kchess_ui_nav::page::*;

static REGISTRY: [Registered; 20] = PAGES;

const PAGES: [Registered; 20] = [
    register::<home::HomePage>(),
    register::<computer::ComputerPage>(),
    register::<local::LocalPage>(),
    register::<puzzles::PuzzlesPage>(),
    register::<practice::PracticePage>(),
    register::<openings::OpeningsPage>(),
    register::<books::BooksPage>(),
    register::<analysis::AnalysisPage>(),
    register::<history::HistoryPage>(),
    register::<studies::StudiesPage>(),
    register::<database::DatabasePage>(),
    register::<editor::EditorPage>(),
    register::<online::OnlinePage>(),
    register::<tournaments::TournamentsPage>(),
    register::<watch::WatchPage>(),
    register::<insights::InsightsPage>(),
    register::<friends::FriendsPage>(),
    register::<players::PlayersPage>(),
    register::<teams::TeamsPage>(),
    register::<settings::SettingsPage>(),
];

// The registry is indexed by `Page`: each page sits at its own place, or the build fails.
const _: () = {
    let mut index = 0;
    while index < PAGES.len() {
        assert!(
            PAGES[index].page() as usize == index,
            "a page out of its place"
        );
        index += 1;
    }
};

/// Register the app's pages with the shell's (`kchess_ui_nav::page::set_registry`): before anything
/// asks about a page, as the app starts and in tests.
pub(crate) fn register_pages() {
    set_registry(&REGISTRY);
}

#[cfg(test)]
mod tests {
    use super::Page;

    fn registered() {
        super::register_pages();
    }

}
