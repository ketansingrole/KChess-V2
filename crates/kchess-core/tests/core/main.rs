//! The core's integration tests as one test binary: each file here was its own binary, and linking
//! some forty of them made every change to the core wait for the linker (2026-11-06: 45 s to
//! rebuild them after an edit). Tests that need the whole process (a panic hook, a counting
//! allocator) stay binaries of their own beside this directory.

#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; its tests write them so"
)]

#[path = "../support/lichess_http.rs"]
mod fixtures;
#[path = "../support/lichess_sim.rs"]
mod lichess_sim;
#[path = "../support/signed_in.rs"]
mod signed_in;
#[path = "../support/mod.rs"]
mod support;

mod ai_connection;
mod ai_effort;
mod broadcast_alerts;
mod chesscom_player;
mod chesscom_sync;
mod core_close;
mod core_close_lichess;
mod core_migration;
mod core_startup;
mod core_wiring;
mod engine_admission;
mod engine_analysis;
mod engine_options;
mod engine_review;
mod engine_review_stockfish;
mod engine_scheduler;
mod engine_search;
mod engine_services_stockfish;
mod engine_status_variant;
mod engine_stockfish;
mod engine_variant_fairy;
mod explorer_assistance;
mod explorer_shutdown;
mod facade_accounts;
mod facade_challenges;
mod facade_dispatch;
mod facade_effects;
mod facade_engine;
mod facade_gamedb;
mod facade_lichess;
mod facade_online;
mod facade_online_play;
mod facade_puzzles;
mod facade_studies;
mod facade_sync_play_time;
mod facade_tournaments;
mod following_alerts;
mod gamedb_edit;
mod gamedb_event;
mod gamedb_explore_scale;
mod gamedb_lichess;
mod gamedb_master;
mod gamedb_novelty;
mod gamedb_opening_report;
mod gamedb_player;
mod gamedb_repertoire;
mod gamedb_repertoire_games;
mod gamedb_report;
mod gamedb_scale;
mod gamedb_tcec;
mod gamedb_tidy;
mod gamedb_tournament;
mod lichess_account;
mod lichess_accounts;
mod lichess_broadcasts;
mod lichess_bulk_pairing;
mod lichess_client;
mod lichess_endpoints;
mod lichess_external_engine;
mod lichess_fide;
mod lichess_lookups;
mod lichess_oauth;
mod lichess_online;
mod lichess_play;
mod lichess_policy;
mod lichess_puzzles;
mod lichess_reviews;
mod lichess_social;
mod lichess_store_fake;
mod lichess_studies;
mod lichess_teams;
mod lichess_tournaments;
mod lichess_watch;
mod lichess_watch_games;
mod lichess_watch_tv;
mod profile_lock;
mod review_admission;
mod simulation;
mod store_accounts;
mod store_games;
mod store_import;
mod store_insights;
mod store_library_scale;
mod store_reviews;
mod support_waits;
mod tablebase;
mod uci_lifecycle;
mod voice_model;
mod voice_model_facade;
mod voice_ownership;
mod voice_recognizer;
mod wire_accounts;
mod wire_library;
mod wire_play;
