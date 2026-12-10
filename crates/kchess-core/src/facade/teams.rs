//! Lichess teams.

use kchess_contracts::check::{
    MessageText, OptionalAccount, TeamId, TeamJoinMessage, TeamListPage, TeamPassword, TeamQuery,
    Username,
};
use kchess_contracts::core_api::TeamsApi;
use kchess_contracts::types::{
    LichessTeam, Reply, TeamJoinRequest, TeamList, TeamMember, TeamUpdatePage, TournamentSummary,
};

use crate::core::Core;
use crate::lichess::teams;
use kchess_contracts::error::Result;
use kchess_contracts::types::UsageKind;

/// A page argument as a number from 1.
fn page_of(page: Option<TeamListPage>) -> u32 {
    page.map_or(1, |page| page.get() as u32)
}

impl TeamsApi for Core {
    async fn teams_of(&self, username: Username) -> Result<Vec<LichessTeam>> {
        teams::teams_of(
            self.services.lichess(),
            username.as_str(),
            UsageKind::Profile,
        )
        .await
    }

    async fn search_teams(
        &self,
        text: Option<TeamQuery>,
        page: Option<TeamListPage>,
    ) -> Result<TeamList> {
        let text = text.map(|text| text.into_string()).unwrap_or_default();
        teams::search_teams(self.services.lichess(), &text, page_of(page)).await
    }

    async fn team(&self, id: TeamId, account: OptionalAccount) -> Result<LichessTeam> {
        teams::team(self.services.lichess(), id.as_str(), account.as_str()).await
    }

    async fn team_tournaments(&self, id: TeamId) -> Result<Vec<TournamentSummary>> {
        teams::team_tournaments(self.services.lichess(), id.as_str()).await
    }

    async fn team_members(&self, id: TeamId, account: OptionalAccount) -> Result<Vec<TeamMember>> {
        teams::team_members(self.services.lichess(), id.as_str(), account.as_str()).await
    }

    async fn join_team(
        &self,
        account: Username,
        id: TeamId,
        message: Option<TeamJoinMessage>,
        password: Option<TeamPassword>,
    ) -> Result<Reply<bool>> {
        teams::join_team(
            self.services.lichess(),
            account.as_str(),
            id.as_str(),
            message.as_ref().map(|message| message.as_str()),
            password.as_ref().map(|password| password.as_str()),
        )
        .await
    }

    async fn leave_team(&self, account: Username, id: TeamId) -> Result<Reply<bool>> {
        teams::leave_team(self.services.lichess(), account.as_str(), id.as_str()).await
    }

    async fn team_updates(
        &self,
        account: Username,
        team: Option<TeamId>,
        page: Option<TeamListPage>,
    ) -> Result<Reply<TeamUpdatePage>> {
        let team = team.as_ref().map(|team| team.as_str());
        teams::team_updates(
            self.services.lichess(),
            account.as_str(),
            team,
            page_of(page),
        )
        .await
    }

    async fn team_requests(
        &self,
        account: Username,
        id: TeamId,
    ) -> Result<Reply<Vec<TeamJoinRequest>>> {
        teams::team_requests(self.services.lichess(), account.as_str(), id.as_str()).await
    }

    async fn answer_team_request(
        &self,
        account: Username,
        id: TeamId,
        username: Username,
        accept: bool,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        teams::answer_team_request(
            lichess,
            account.as_str(),
            id.as_str(),
            username.as_str(),
            accept,
        )
        .await
    }

    async fn kick_team_member(
        &self,
        account: Username,
        id: TeamId,
        username: Username,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        teams::kick_team_member(lichess, account.as_str(), id.as_str(), username.as_str()).await
    }

    async fn message_team(
        &self,
        account: Username,
        id: TeamId,
        text: MessageText,
    ) -> Result<Reply<bool>> {
        teams::message_team(
            self.services.lichess(),
            account.as_str(),
            id.as_str(),
            text.as_str(),
        )
        .await
    }
}
