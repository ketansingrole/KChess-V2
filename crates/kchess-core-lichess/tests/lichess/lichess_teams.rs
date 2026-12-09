//! Teams over local fixtures: a player's teams, finding teams (a search and the most popular),
//! one team as the account, its events and members, joining and leaving, the messages from the
//! account's teams, the leaders' tools, and the reconnect answer of every call made as the
//! account.

use crate::fixtures;

use std::sync::Arc;
use std::time::Duration;

use fixtures::{MemoryStore, MemoryTokens, Recording, Reply, capabilities_for, http_client, serve};
use kchess_contracts::types::UsageKind;
use kchess_core_base::host::Host;
use kchess_core_lichess::lichess::accounts::{Lichess, LichessStore};
use kchess_core_lichess::lichess::client::{LichessClient, TokenSource};
use kchess_core_lichess::lichess::policy::Policy;
use kchess_core_lichess::lichess::teams::teams_of;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

fn lichess(base: &str, host: &Arc<Recording>, tokens: Arc<MemoryTokens>) -> Lichess {
    let policy = Policy::with_timeout(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http_client(),
        CancellationToken::new(),
        Duration::from_secs(5),
    );
    let client = LichessClient::with_base(base, policy);
    Lichess::new(
        client,
        capabilities_for(host),
        MemoryStore::with_accounts(&[]) as Arc<dyn LichessStore>,
        tokens as Arc<dyn TokenSource>,
        Arc::clone(host) as Arc<dyn Host>,
    )
}

/// A team as Lichess sends it (`Team.yaml`).
fn club() -> Value {
    json!({
        "id": "club",
        "name": "The Club",
        "description": "Thursday blitz and a monthly Swiss.",
        "open": false,
        "leader": { "name": "Founder", "id": "founder" },
        "leaders": [
            { "name": "Alice", "id": "alice", "patron": true },
            { "name": "Founder", "id": "founder" },
        ],
        "nbMembers": 42,
        "flair": "activity.trophy",
        "joined": true,
        "requested": false,
    })
}

/// A player's teams are read with their own login, each with its leaders; an entry that is not a
/// team is left out.
#[tokio::test]
async fn reads_a_players_teams_with_their_login() {
    let fixture = serve(|seen| match seen.path() {
        "/api/team/of/Alice" => Reply::Json(200, json!([club(), { "name": "no id" }]).to_string()),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let lichess = lichess(
        &fixture.base,
        &host,
        MemoryTokens::with(&[("Alice", "Alice-token")]),
    );
    let teams = teams_of(&lichess, "Alice", UsageKind::Profile)
        .await
        .unwrap();
    crate::support::wire::assert_wire("teamsOf", &teams);
    assert_eq!(teams.len(), 1);
    assert_eq!(teams[0].leaders, ["Alice", "Founder"]);
    assert_eq!(teams[0].nb_members, 42);
    let asked = &fixture.to("/api/team/of/Alice")[0];
    assert_eq!(asked.header("Authorization"), Some("Bearer Alice-token"));
}
