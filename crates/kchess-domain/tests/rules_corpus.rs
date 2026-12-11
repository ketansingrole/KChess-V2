//! Every rules method answers as it did when the TypeScript suites last ran against it.
//!
//! `kchess-testkit/fixtures/rules-corpus.jsonl.gz` holds 32k calls the TypeScript test suites made through the
//! Node module before they were removed (`tests/core`, the renderer's unit tests): up to 200 per
//! method, chosen by the hash of their arguments, with the first 16 hex digits of the SHA-256 of
//! each answer (keys sorted, fractions to 9 significant digits), or `e:` and the error. This pins the behaviour those suites checked, including
//! the Rust-only rules their golden digests covered. Regenerate it only for an intended change:
//! `KCHESS_WRITE_CORPUS=1 cargo test -p kchess-domain --test rules_corpus` rewrites each digest.
//!
//! The calls go through the corpus's own dispatcher (`corpus/`), which reads each method's JSON
//! arguments and calls the typed rules. Methods whose rules were deleted, since nothing but the
//! corpus called them, are `RETIRED`: their recorded cases are kept and skipped. Methods whose code
//! left the domain for the one service that uses it are `MOVED`: that crate checks their recorded
//! digests through the same reader (`kchess_testkit::rules_corpus`), and this test skips them. A game session
//! now refuses a setup that is not a legal position, where it used to play on from the standard
//! start: the cases recorded with one are `superseded`, counted and skipped. The core's checks
//! read arguments as JSON carries them, as every frontend now sends them: the 75 cases recorded
//! with an `undefined` property, NaN, an infinity or binary data, or a `null` handed straight to
//! a validator (which a call reads as an argument not given), answer as that JSON does.

#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]

mod corpus;

/// Methods whose rules are gone: nothing but the corpus called them.
const RETIRED: &[&str] = &[
    "EMPTY_BOARD",
    "EMPTY_FEN",
    "FILES",
    "RANKS",
    "START_SETUP",
    "computerDispose",
    "drawReason",
    "encodeSession",
    "gameResult",
    "hasScore",
    "isReconnect",
    "materialBalance",
    "mergeRatingHistories",
    "nearestEngineLevel",
    "oauthLook",
    "pgnFromMoves",
    "playMove",
    "puzzleFromDb",
    "puzzleSessionSyncs",
    "ratingHistoryFromGames",
];

/// Methods whose code is a service's, not a rule, with the test that checks their recorded cases.
const MOVED: &[(&str, &str)] = &[
    (
        "oauthLookDefault",
        "kchess-core-lichess: lichess::oauth::page::tests",
    ),
    (
        "oauthPage",
        "kchess-core-lichess: lichess::oauth::page::tests",
    ),
    (
        "validateOnlineEvent",
        "kchess-readers: tests/rules_corpus.rs",
    ),
    ("lichessError", "kchess-readers: tests/rules_corpus.rs"),
];

/// The cases recorded with a game session on an illegal setup.
const SUPERSEDED: usize = 190;

use kchess_testkit::rules_corpus;

#[test]
fn every_method_answers_as_recorded() {
    // Trees nest some 2,000 levels: parsing, walking and dropping them recurse.
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(check_the_corpus)
        .unwrap()
        .join()
        .unwrap();
}

fn check_the_corpus() {
    let mut cases = rules_corpus::cases().unwrap();
    let write = kchess_host::env::var("KCHESS_WRITE_CORPUS").as_deref() == Some("1");
    let mut differ = Vec::new();
    let mut checked = 0;
    let mut superseded = 0;
    for case in &mut cases {
        let method = case.method();
        if RETIRED.contains(&method) || MOVED.iter().any(|(moved, _)| *moved == method) {
            continue;
        }
        let actual = rules_corpus::digest(&corpus::call(method, case.args()));
        if actual == format!("e:{}", kchess_domain::refusal::Refusal::IllegalSetup)
            && actual != case.recorded()
        {
            superseded += 1;
            continue;
        }
        checked += 1;
        if let Some(report) = case.differs(&actual) {
            if differ.len() < 20 {
                differ.push(report);
            }
            case.record(&actual);
        }
    }
    if write {
        rules_corpus::write(&cases).unwrap();
        return;
    }
    assert_eq!(
        checked + superseded,
        29_158,
        "the corpus checks {checked} cases"
    );
    assert_eq!(
        superseded, SUPERSEDED,
        "cases recorded with an illegal setup"
    );
    assert!(differ.is_empty(), "answers changed:\n{}", differ.join("\n"));
}
