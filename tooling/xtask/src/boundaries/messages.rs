use super::*;

const CORE_SIDE: [&str; 12] = [
    "crates/kchess-client/src",
    "crates/kchess-contracts/src",
    "crates/kchess-core/src",
    "crates/kchess-core-base/src",
    "crates/kchess-core-chesscom/src",
    "crates/kchess-core-engine/src",
    "crates/kchess-core-gamedb/src",
    "crates/kchess-core-lichess/src",
    "crates/kchess-core-store/src",
    "crates/kchess-core-voice/src",
    "crates/kchess-readers/src",
    "crates/kchess-service/src",
];

const WORDING_FIELDS: [&str; 18] = [
    "message",
    "messages",
    "error",
    "errors",
    "problem",
    "problems",
    "reason",
    "reasons",
    "text",
    "detail",
    "status",
    "hint",
    "explanation",
    "body",
    "warning",
    "notice",
    "why",
    "summary",
];

const DATA_FIELDS: [(&str, &str, &str); 18] = [
    ("types/teams.rs", "TeamJoinRequest", "message"),
    ("types/teams.rs", "TeamUpdate", "text"),
    ("types/lookups.rs", "DescriptionBlock", "text"),
    ("types/players.rs", "PlayerNote", "text"),
    ("types/notifications.rs", "NotificationInput", "body"),
    ("types/notifications.rs", "NotificationEntry", "body"),
    ("types/broadcasts.rs", "BroadcastPushed", "errors"),
    ("types/tournaments.rs", "NewBulkPairing", "message"),
    ("types/settings.rs", "ThemePalette", "text"),
    ("types/settings.rs", "ThemePalette", "text_muted"),
    ("types/settings.rs", "ThemePalette", "warning"),
    ("types/settings.rs", "ThemePalette", "error"),
    ("types/online.rs", "ChatLine", "text"),
    ("types/watch.rs", "LiveStreamer", "status"),
    ("voice.rs", "Utterance", "text"),
    ("error.rs", "CoreError", "message"),
    ("error.rs", "CoreError", "detail"),
    ("check/decoder.rs", "Error", "message"),
];

fn data_written_here(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| !is_test_file(path)) {
        let text = shipped(text);
        for (at, _) in text.match_indices("Said::data(") {
            let given = text[at + "Said::data(".len()..].trim_start();
            let written = [
                "\"",
                "r\"",
                "r#\"",
                "format!(",
                "&format!(",
                "String::from(\"",
            ]
            .iter()
            .any(|start| given.starts_with(start));
            if written {
                let line = text[..at].matches('\n').count() + 1;
                found.push(format!("{path}:{line}"));
            }
        }
    }
    found
}

fn declared(line: &str) -> Option<&str> {
    let (_, name) = line
        .split_once("struct ")
        .or_else(|| line.split_once("enum "))?;
    let visible = line.starts_with("pub") || line.starts_with("struct") || line.starts_with("enum");
    visible.then(|| {
        name.split(|c: char| !c.is_alphanumeric() && c != '_')
            .next()
            .unwrap_or_default()
    })
}

fn wording_fields(path: &str, text: &str) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    let mut owner = String::new();
    for line in shipped(text).lines() {
        let line = line.trim();
        if let Some(name) = declared(line) {
            owner = name.to_string();
            continue;
        }
        let Some((name, kind)) = line
            .strip_prefix("pub ")
            .and_then(|field| field.split_once(':'))
        else {
            continue;
        };
        let worded = WORDING_FIELDS
            .iter()
            .any(|wording| name == *wording || name.starts_with(&format!("{wording}_")));
        if worded && kind.contains("String") && !kind.contains("Said") {
            fields.push((format!("{path}: {owner}.{name}"), owner.clone()));
        }
    }
    fields
}

fn player_text_fields(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| !is_test_file(path)) {
        let Some(within) = path.strip_prefix("crates/kchess-contracts/src/") else {
            continue;
        };
        for (field, owner) in wording_fields(within, text) {
            let name = field.rsplit('.').next().unwrap_or_default();
            let data = DATA_FIELDS.iter().any(|(file, data_owner, data_name)| {
                *file == within && *data_owner == owner && *data_name == name
            });
            if !data {
                found.push(format!("crates/kchess-contracts/src/{field}"));
            }
        }
    }
    found
}

fn core_side_sources() -> Vec<(String, String)> {
    let repo = root();
    let mut files = Vec::new();
    for dir in CORE_SIDE {
        sources_under(&repo, dir, &mut files).unwrap();
    }
    files
}

#[test]
fn the_core_writes_no_player_text_as_data() {
    let found = data_written_here(&core_side_sources());
    assert!(
        found.is_empty(),
        "the core writes words a player reads as data; give them a message id in \
         crates/kchess-domain/src/said (en-GB, de and ar) and send the Said: {found:?}"
    );
}

#[test]
fn every_data_field_is_still_a_contract_string() {
    let files = core_side_sources();
    let fields: Vec<(String, String)> = files
        .iter()
        .filter_map(|(path, text)| {
            let within = path.strip_prefix("crates/kchess-contracts/src/")?;
            Some(wording_fields(within, text))
        })
        .flatten()
        .collect();
    let stale: Vec<_> = DATA_FIELDS
        .iter()
        .filter(|(file, owner, name)| {
            !fields
                .iter()
                .any(|(field, _)| *field == format!("{file}: {owner}.{name}"))
        })
        .collect();
    assert!(
        stale.is_empty(),
        "DATA_FIELDS names fields that are gone or no longer Strings; remove them: {stale:?}"
    );
}

#[test]
fn the_contracts_carry_player_words_as_message_ids() {
    let found = player_text_fields(&core_side_sources());
    assert!(
        found.is_empty(),
        "a contract field carries words for players as a String; make it a Said, or, when it \
         holds data (Lichess's own text, a player's words), add it to DATA_FIELDS in \
         tooling/xtask/src/boundaries/messages.rs: {found:?}"
    );
}

#[test]
fn data_is_told_apart_from_words_written_in_the_core() {
    let files = [(
        "crates/kchess-core/src/x.rs".to_string(),
        [
            "fn a() { Said::data(\"Could not save.\") }",
            "fn b() { Said::data(format!(\"{name} failed\")) }",
            "fn c() { Said::data(cause.to_string()) }",
            "fn d() { Said::data(lichess_reason) }",
        ]
        .join("\n"),
    )];
    assert_eq!(
        data_written_here(&files),
        [
            "crates/kchess-core/src/x.rs:1",
            "crates/kchess-core/src/x.rs:2"
        ]
    );
    let fields = wording_fields(
        "types/x.rs",
        "pub(crate) struct Lobby {\n    pub message: Option<String>,\n    pub said: Said,\n    \
         pub error_text: Option<Said>,\n    pub name: String,\n}",
    );
    assert_eq!(
        fields,
        [("types/x.rs: Lobby.message".to_string(), "Lobby".to_string())]
    );
}
