use kchess_testkit::random::{self, Rng};
use tokio::time::Instant;

use super::{assert_help_returns, check_live, open, paused, play_live, resume, tracing};
use crate::lichess_sim::{SimLichess, Speed};

const GAME: &str = "Sim12345";
const LEGALS_MATE: [&str; 13] = [
    "e2e4", "e7e5", "g1f3", "d7d6", "f1c4", "c8g4", "b1c3", "g7g6", "f3e5", "g4d1", "c4f7", "e8e7",
    "c3d5",
];

fn simulate(seed: u64, rng: &mut Rng) {
    paused(async {
        let started = Instant::now();
        let sim = SimLichess::new(seed).with_game(GAME, Speed::Rapid, LEGALS_MATE.to_vec());
        let profile = open(&sim);
        assert!(
            resume(&profile, &sim, GAME, started).await,
            "the game was on"
        );
        let run = play_live(&profile, &sim, GAME, &LEGALS_MATE, rng).await;
        if tracing() {
            eprintln!(
                "{} requests, {:?} at {:?}, unanswered {:?}, faults {:?}, run {run:?}",
                sim.seen().len(),
                sim.moves(),
                Instant::now() - started,
                sim.unknown(),
                sim.faults(),
            );
        }
        check_live(&profile, &sim, GAME, &LEGALS_MATE, &run).await;
        assert_help_returns(&profile.core, &|| format!("{run:?}")).await;
        profile.core.close().await;
    });
}

#[test]
fn random_live_games_converge_and_never_resend_a_move() {
    random::check(10, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng);
    });
}
