use crate::review::winning_chances;

pub const BANDS: [u32; 8] = [1000, 1200, 1400, 1600, 1800, 2000, 2200, 2500];
pub const OPENING_PLIES: usize = 40;
pub(crate) const MIN_GAMES: u64 = 10;
pub const LINES: u32 = 5;
pub(crate) const SEES_MATE_IN_ONE: u32 = 1800;
const TEMPERATURE_AT_1000: f64 = 0.12;
const TEMPERATURE_AT_2500: f64 = 0.008;
const LOWEST: u32 = 400;
const HIGHEST: u32 = 3000;

pub fn name(band: u32) -> String {
    format!("Players rated {band}")
}

pub(crate) fn is_band(band: u32) -> bool {
    BANDS.contains(&band)
}

pub fn from_games(moves: &[(String, u64)], roll: f64) -> Option<String> {
    let total: u64 = moves.iter().map(|(_, games)| games).sum();
    if total < MIN_GAMES {
        return None;
    }
    super::computer::pick_from_games(moves, roll)
}

pub fn movetime(rating: u32) -> u64 {
    200 + u64::from(rating.clamp(LOWEST, HIGHEST) - LOWEST) / 4
}

pub fn depth(rating: u32) -> u32 {
    6 + (rating.clamp(LOWEST, HIGHEST) - LOWEST) / 200
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub uci: String,
    pub cp: Option<f64>,
    pub mate: Option<f64>,
}

impl Candidate {
    pub(crate) fn expected_score(&self) -> f64 {
        (winning_chances(self.cp, self.mate) + 1.0) / 2.0
    }

    fn mates(&self) -> Option<f64> {
        self.mate.filter(|mate| *mate > 0.0)
    }

    fn hangs_mate_in_one(&self) -> bool {
        self.mate.is_some_and(|mate| (-1.0..0.0).contains(&mate))
    }
}

pub(crate) fn temperature(rating: u32) -> f64 {
    let rating = f64::from(rating.clamp(LOWEST, HIGHEST));
    let along = (rating - 1000.0) / 1500.0;
    TEMPERATURE_AT_1000 * (TEMPERATURE_AT_2500 / TEMPERATURE_AT_1000).powf(along)
}

pub(crate) fn chances(candidates: &[Candidate], rating: u32) -> Vec<f64> {
    let playable: Vec<bool> = candidates
        .iter()
        .enumerate()
        .map(|(at, candidate)| {
            !candidate.uci.is_empty()
                && candidates
                    .iter()
                    .take(at)
                    .all(|earlier| earlier.uci != candidate.uci)
        })
        .collect();
    if let Some(mate) = quickest_mate(candidates, &playable) {
        return (0..candidates.len())
            .map(|at| if at == mate { 1.0 } else { 0.0 })
            .collect();
    }
    let sees_mate = rating >= SEES_MATE_IN_ONE
        && candidates
            .iter()
            .zip(&playable)
            .any(|(candidate, playable)| *playable && !candidate.hangs_mate_in_one());
    let allowed: Vec<bool> = candidates
        .iter()
        .zip(&playable)
        .map(|(candidate, playable)| *playable && !(sees_mate && candidate.hangs_mate_in_one()))
        .collect();
    let scores: Vec<f64> = candidates.iter().map(Candidate::expected_score).collect();
    let best = scores
        .iter()
        .zip(&allowed)
        .filter(|(_, allowed)| **allowed)
        .map(|(score, _)| *score)
        .fold(f64::NEG_INFINITY, f64::max);
    let temperature = temperature(rating);
    let weights: Vec<f64> = scores
        .iter()
        .zip(&allowed)
        .map(|(score, allowed)| {
            if *allowed {
                (-(best - score) / temperature).exp()
            } else {
                0.0
            }
        })
        .collect();
    let total: f64 = weights.iter().sum();
    if total <= 0.0 || !total.is_finite() {
        return vec![0.0; candidates.len()];
    }
    weights.into_iter().map(|weight| weight / total).collect()
}

fn quickest_mate(candidates: &[Candidate], playable: &[bool]) -> Option<usize> {
    candidates
        .iter()
        .zip(playable)
        .enumerate()
        .filter(|(_, (_, playable))| **playable)
        .filter_map(|(at, (candidate, _))| Some((at, candidate.mates()?)))
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(at, _)| at)
}

pub fn pick(candidates: &[Candidate], rating: u32, roll: f64) -> Option<String> {
    let chances = chances(candidates, rating);
    let roll = roll.clamp(0.0, 1.0);
    let mut reached = 0.0;
    let mut last = None;
    for (candidate, chance) in candidates.iter().zip(chances) {
        if chance <= 0.0 {
            continue;
        }
        reached += chance;
        last = Some(candidate);
        if roll < reached {
            return Some(candidate.uci.clone());
        }
    }
    last.map(|candidate| candidate.uci.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(uci: &str, cp: f64) -> Candidate {
        Candidate {
            uci: uci.into(),
            cp: Some(cp),
            mate: None,
        }
    }

    fn mating(uci: &str, mate: f64) -> Candidate {
        Candidate {
            uci: uci.into(),
            cp: None,
            mate: Some(mate),
        }
    }

    fn quiet_lines_from_good_to_blunder() -> Vec<Candidate> {
        vec![
            line("e2e4", 40.0),
            line("d2d4", 25.0),
            line("g1f3", 0.0),
            line("a2a3", -60.0),
            line("f2f3", -180.0),
        ]
    }

    #[test]
    fn stronger_people_stray_less_and_search_deeper() {
        for pair in BANDS.windows(2) {
            let [weaker, stronger] = pair else {
                unreachable!("windows of two")
            };
            assert!(temperature(*weaker) > temperature(*stronger), "{pair:?}");
            assert!(movetime(*weaker) < movetime(*stronger), "{pair:?}");
            assert!(depth(*weaker) < depth(*stronger), "{pair:?}");
        }
        assert!((temperature(1000) - TEMPERATURE_AT_1000).abs() < 1e-12);
        assert!((temperature(2500) - TEMPERATURE_AT_2500).abs() < 1e-12);
        assert_eq!(temperature(100), temperature(LOWEST));
        assert_eq!(depth(4000), depth(HIGHEST));
    }

    #[test]
    fn the_lowest_roll_plays_the_best_line_and_the_highest_the_worst_allowed() {
        let lines = quiet_lines_from_good_to_blunder();
        for band in BANDS {
            assert_eq!(pick(&lines, band, 0.0).as_deref(), Some("e2e4"), "{band}");
        }
        assert_eq!(pick(&lines, 1000, 1.0).as_deref(), Some("f2f3"));
        let chances = chances(&lines, 1200);
        assert!((chances.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        assert!(
            chances.windows(2).all(|pair| pair[0] > pair[1]),
            "{chances:?}"
        );
        assert_eq!(pick(&[], 1500, 0.5), None);
    }

    #[test]
    fn a_mate_found_is_always_played_the_quickest_first() {
        let lines = vec![
            line("e2e4", 500.0),
            mating("d1h5", 3.0),
            mating("h5f7", 1.0),
            line("a2a3", 400.0),
        ];
        for band in BANDS {
            for roll in [0.0, 0.3, 0.7, 0.99, 1.0] {
                assert_eq!(pick(&lines, band, roll).as_deref(), Some("h5f7"), "{band}");
            }
        }
    }

    #[test]
    fn from_1800_a_move_that_hangs_mate_in_one_is_never_played() {
        let lines = vec![line("e2e4", 0.0), line("d2d4", -10.0), mating("g2g4", -1.0)];
        assert!(chances(&lines, 1600)[2] > 0.0);
        assert_eq!(pick(&lines, 1000, 1.0).as_deref(), Some("g2g4"));
        for band in [1800, 2000, 2200, 2500] {
            assert_eq!(chances(&lines, band)[2], 0.0, "{band}");
            assert_ne!(pick(&lines, band, 1.0).as_deref(), Some("g2g4"), "{band}");
        }
        let lost = vec![mating("h1g1", -1.0), mating("h1h2", -1.0)];
        assert_eq!(pick(&lost, 2200, 0.0).as_deref(), Some("h1g1"));
    }

    #[test]
    fn a_move_twice_is_played_by_its_first_line_only() {
        let lines = vec![line("e2e4", 30.0), line("e2e4", 30.0), line("d2d4", 30.0)];
        let chances = chances(&lines, 1500);
        assert_eq!(chances[1], 0.0);
        assert!((chances[0] - 0.5).abs() < 1e-9 && (chances[2] - 0.5).abs() < 1e-9);
    }
}
