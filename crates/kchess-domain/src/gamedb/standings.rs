use crate::result::GameResult;

pub(crate) const EDITION_GAP: u32 = 60;

pub fn day(date_key: u32) -> Option<u32> {
    let year = date_key / 10_000;
    if year == 0 {
        return None;
    }
    let month = (date_key / 100 % 100).max(1) - 1;
    let day = (date_key % 100).max(1) - 1;
    Some(year * 372 + month * 31 + day)
}

pub fn edition(days: &[Option<u32>], chosen: usize) -> Vec<usize> {
    let Some(at) = days[chosen] else {
        return (0..days.len()).filter(|&i| days[i].is_none()).collect();
    };
    let mut dated: Vec<(u32, usize)> = days
        .iter()
        .enumerate()
        .filter_map(|(i, day)| day.map(|day| (day, i)))
        .collect();
    dated.sort_unstable();
    let mut from = 0;
    for next in 1..=dated.len() {
        let ends = next == dated.len() || dated[next].0 - dated[next - 1].0 > EDITION_GAP;
        if !ends {
            continue;
        }
        let run = &dated[from..next];
        if run.first().is_some_and(|first| first.0 <= at)
            && run.last().is_some_and(|last| at <= last.0)
        {
            let mut games: Vec<usize> = run.iter().map(|(_, i)| *i).collect();
            games.sort_unstable();
            return games;
        }
        from = next;
    }
    vec![chosen]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Played {
    pub white: usize,
    pub black: usize,
    pub outcome: GameResult,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Standing {
    pub player: usize,
    pub half_points: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub tiebreak_quarters: u32,
    pub performance: Option<u32>,
}

pub fn half_points(outcome: GameResult) -> Option<(u32, u32)> {
    match outcome {
        GameResult::WhiteWins => Some((2, 0)),
        GameResult::Draw => Some((1, 1)),
        GameResult::BlackWins => Some((0, 2)),
        GameResult::Unknown => None,
    }
}

pub fn standings(players: usize, games: &[Played]) -> Vec<Standing> {
    let mut table: Vec<Standing> = (0..players)
        .map(|player| Standing {
            player,
            ..Standing::default()
        })
        .collect();
    let mut rated_opponents: Vec<(u64, u32, u32)> = vec![(0, 0, 0); players];
    let scored: Vec<(Played, u32, u32)> = games
        .iter()
        .filter_map(|game| half_points(game.outcome).map(|(w, b)| (*game, w, b)))
        .collect();
    for (game, white, black) in &scored {
        for (me, points, against) in [
            (game.white, *white, game.black_elo),
            (game.black, *black, game.white_elo),
        ] {
            let standing = &mut table[me];
            standing.half_points += points;
            match points {
                2 => standing.wins += 1,
                1 => standing.draws += 1,
                _ => standing.losses += 1,
            }
            if let Some(elo) = against {
                let (elo_sum, rated_games, half_points_earned) = &mut rated_opponents[me];
                *elo_sum += u64::from(elo);
                *rated_games += 1;
                *half_points_earned += points;
            }
        }
    }
    let points: Vec<u32> = table.iter().map(|standing| standing.half_points).collect();
    for (game, white, black) in &scored {
        table[game.white].tiebreak_quarters += white * points[game.black];
        table[game.black].tiebreak_quarters += black * points[game.white];
    }
    for (standing, (elo_sum, rated_games, half_points_earned)) in
        table.iter_mut().zip(rated_opponents)
    {
        if rated_games > 0 {
            let average = elo_sum as f64 / f64::from(rated_games);
            let fraction = f64::from(half_points_earned) / f64::from(2 * rated_games);
            standing.performance = u32::try_from(performance(average, fraction)).ok();
        }
    }
    table.sort_by(|a, b| {
        (b.half_points, b.tiebreak_quarters, b.wins, a.player).cmp(&(
            a.half_points,
            a.tiebreak_quarters,
            a.wins,
            b.player,
        ))
    });
    table
}

const FIDE_RATING_DIFFERENCES: [i32; 51] = [
    0, 7, 14, 21, 29, 36, 43, 50, 57, 65, 72, 80, 87, 95, 102, 110, 117, 125, 133, 141, 149, 158,
    166, 175, 184, 193, 202, 211, 220, 230, 240, 251, 262, 273, 284, 296, 309, 322, 336, 351, 366,
    383, 401, 422, 444, 470, 501, 538, 589, 677, 800,
];

pub(crate) fn performance(average: f64, fraction: f64) -> i32 {
    let percent = (fraction.clamp(0.0, 1.0) * 100.0).round() as i32;
    let difference = if percent >= 50 {
        FIDE_RATING_DIFFERENCES[(percent - 50) as usize]
    } else {
        -FIDE_RATING_DIFFERENCES[(50 - percent) as usize]
    };
    average.round() as i32 + difference
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(white: usize, black: usize, outcome: GameResult) -> Played {
        Played {
            white,
            black,
            outcome,
            white_elo: Some(2000),
            black_elo: Some(2000),
        }
    }

    #[test]
    fn standings_order_by_points_then_sonneborn_berger() {
        let games = [
            game(0, 1, GameResult::WhiteWins),
            game(1, 2, GameResult::WhiteWins),
            game(2, 0, GameResult::Draw),
            game(3, 0, GameResult::BlackWins),
            game(1, 3, GameResult::Draw),
            game(3, 2, GameResult::BlackWins),
            game(2, 3, GameResult::Unknown),
        ];
        let table = standings(4, &games);
        let order: Vec<usize> = table.iter().map(|s| s.player).collect();
        assert_eq!(order, vec![0, 1, 2, 3]);
        let first = &table[0];
        assert_eq!(
            (first.half_points, first.wins, first.draws, first.losses),
            (5, 2, 1, 0)
        );
        assert_eq!(first.tiebreak_quarters, 11);
        assert_eq!(table[1].tiebreak_quarters, 7);
        assert_eq!(table[2].tiebreak_quarters, 7);
        assert_eq!(table[3].half_points, 1);
    }
}
