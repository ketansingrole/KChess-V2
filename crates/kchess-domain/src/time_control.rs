//! Time controls: the one reader of a PGN `TimeControl` and the one rule for a clock's speed.
//!
//! Every speed KChess gives a game comes from `speed`: Lichess's estimate of a game's length, the
//! base time and forty increments, against Lichess's bounds. Callers with more to go on (a
//! Chess.com daily game, the Board API's limits) build on it rather than keep bounds of their own.

use crate::perf::Speed;

/// Where each speed after UltraBullet starts, in estimated seconds; below Bullet's start is
/// UltraBullet. Each bound starts the next speed, as on Lichess (179 s is Bullet, 180 s Blitz).
const STARTS: [(Speed, f64); 4] = [
    (Speed::Bullet, 30.0),
    (Speed::Blitz, 180.0),
    (Speed::Rapid, 480.0),
    (Speed::Classical, 1500.0),
];

/// Lichess's estimate of a game's length, in seconds: `base` seconds on the clock and forty moves'
/// worth of `increment` (seconds added each move).
pub fn estimated_seconds(base: f64, increment: f64) -> f64 {
    base + 40.0 * increment
}

/// The speed Lichess gives a clock of `base` seconds and `increment` seconds a move. A clock is
/// never correspondence; an estimate that is not a number reads as classical.
pub fn speed(base: f64, increment: f64) -> Speed {
    let estimate = estimated_seconds(base, increment);
    if estimate.is_nan() {
        return Speed::Classical;
    }
    STARTS
        .iter()
        .rev()
        .find(|(_, start)| estimate >= *start)
        .map_or(Speed::UltraBullet, |(speed, _)| *speed)
}

/// Whether a clock of `base` seconds and `increment` a move is `slowest` or slower: Blitz is
/// Blitz, Rapid and Classical. Every clock is UltraBullet or slower; none is correspondence.
pub fn at_least(base: f64, increment: f64, slowest: Speed) -> bool {
    match slowest {
        Speed::UltraBullet => true,
        Speed::Correspondence => false,
        _ => STARTS
            .iter()
            .find(|(speed, _)| *speed == slowest)
            .is_some_and(|(_, start)| estimated_seconds(base, increment) >= *start),
    }
}

/// A PGN `TimeControl`, as Lichess, Chess.com and FIDE write it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeControl {
    /// `-`: no clock.
    Untimed,
    /// `180+2` or `600`: seconds on the clock and seconds added each move, for the whole game.
    Clock { base: u64, increment: u64 },
    /// Periods of moves, by the first one: FIDE's `40/5400+30:1800+30`, or Chess.com's daily
    /// `1/86400` (a move in each period: a day a move).
    Periods {
        moves: Option<u64>,
        base: u64,
        increment: u64,
    },
}

impl TimeControl {
    /// Its speed as Lichess counts it: no clock, or a move in each period, is correspondence;
    /// anything else is the speed of its (first period's) clock.
    pub fn speed(self) -> Speed {
        match self {
            TimeControl::Untimed | TimeControl::Periods { moves: Some(1), .. } => {
                Speed::Correspondence
            }
            TimeControl::Clock { base, increment }
            | TimeControl::Periods {
                base, increment, ..
            } => {
                // Seconds as written: far under f64's exact range in any real control.
                speed(base as f64, increment as f64)
            }
        }
    }

    /// The whole game's clock, base and increment in seconds; None for no clock or periods.
    pub fn clock(self) -> Option<(u64, u64)> {
        match self {
            TimeControl::Clock { base, increment } => Some((base, increment)),
            _ => None,
        }
    }
}

/// A PGN `TimeControl` (`180+2`, `600`, `-`, `1/86400`, `40/7200:1800+30`). None for one it
/// cannot read: unknown (`?`), a sandglass (`*180`), or anything that is not whole seconds.
pub fn parse(text: &str) -> Option<TimeControl> {
    let text = text.trim();
    if text == "-" {
        return Some(TimeControl::Untimed);
    }
    let mut fields = text.split(':').map(field);
    let (moves, base, increment) = fields.next()??;
    let periods = text.contains(':');
    for rest in fields {
        rest?;
    }
    Some(if moves.is_none() && !periods {
        TimeControl::Clock { base, increment }
    } else {
        TimeControl::Periods {
            moves,
            base,
            increment,
        }
    })
}

/// The speed of a PGN `TimeControl`, as `parse` reads it.
pub fn speed_of(text: &str) -> Option<Speed> {
    parse(text).map(TimeControl::speed)
}

/// One period: `[moves/]seconds[+increment]`, each a whole number.
fn field(text: &str) -> Option<(Option<u64>, u64, u64)> {
    let (moves, clock) = match text.split_once('/') {
        Some((moves, clock)) => (Some(number(moves)?), clock),
        None => (None, text),
    };
    let (base, increment) = match clock.split_once('+') {
        Some((base, increment)) => (number(base)?, number(increment)?),
        None => (number(clock)?, 0),
    };
    Some((moves, base, increment))
}

/// A whole number written in digits alone: no sign, space, point or exponent.
fn number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_bound_starts_the_next_speed() {
        for (base, speed_at) in [
            (0.0, Speed::UltraBullet),
            (29.0, Speed::UltraBullet),
            (29.5, Speed::UltraBullet),
            (30.0, Speed::Bullet),
            (179.0, Speed::Bullet),
            (180.0, Speed::Blitz),
            (479.0, Speed::Blitz),
            (480.0, Speed::Rapid),
            (1499.0, Speed::Rapid),
            (1500.0, Speed::Classical),
            (10_800.0, Speed::Classical),
        ] {
            assert_eq!(speed(base, 0.0), speed_at, "{base} seconds");
        }
        assert_eq!(speed(f64::NAN, 0.0), Speed::Classical);
    }

    #[test]
    fn forty_increments_count_toward_the_estimate() {
        assert_eq!(estimated_seconds(120.0, 1.0), 160.0);
        assert_eq!(speed(120.0, 1.0), Speed::Bullet);
        // 0+1 is forty seconds: bullet, not ultrabullet.
        assert_eq!(speed(0.0, 1.0), Speed::Bullet);
        // 140+1 is 180 s, 5+3 is 420 s, 5+5 is 500 s, 20+7 is 1480 s and 20+8 is 1520 s.
        assert_eq!(speed(140.0, 1.0), Speed::Blitz);
        assert_eq!(speed(300.0, 3.0), Speed::Blitz);
        assert_eq!(speed(300.0, 5.0), Speed::Rapid);
        assert_eq!(speed(1200.0, 7.0), Speed::Rapid);
        assert_eq!(speed(1200.0, 8.0), Speed::Classical);
        assert_eq!(speed(1499.0, 0.025), Speed::Classical);
    }

    #[test]
    fn at_least_is_a_speed_or_slower() {
        assert!(at_least(180.0, 0.0, Speed::Blitz));
        assert!(!at_least(179.0, 0.0, Speed::Blitz));
        assert!(at_least(600.0, 0.0, Speed::Blitz));
        assert!(at_least(480.0, 0.0, Speed::Rapid));
        assert!(!at_least(440.0, 0.9, Speed::Rapid));
        assert!(at_least(0.0, 0.0, Speed::UltraBullet));
        assert!(!at_least(f64::INFINITY, 0.0, Speed::Correspondence));
        assert!(!at_least(f64::NAN, 0.0, Speed::Blitz));
        // `at_least` agrees with `speed` at every bound.
        for base in [0.0, 29.0, 30.0, 179.0, 180.0, 479.0, 480.0, 1499.0, 1500.0] {
            for slowest in [Speed::Bullet, Speed::Blitz, Speed::Rapid, Speed::Classical] {
                // Speeds order fastest first.
                assert_eq!(
                    at_least(base, 0.0, slowest),
                    speed(base, 0.0) >= slowest,
                    "{base} s, {slowest:?}"
                );
            }
        }
    }

    #[test]
    fn a_pgn_time_control_reads_as_written() {
        assert_eq!(
            parse("180+2"),
            Some(TimeControl::Clock {
                base: 180,
                increment: 2
            })
        );
        assert_eq!(
            parse(" 600 "),
            Some(TimeControl::Clock {
                base: 600,
                increment: 0
            })
        );
        assert_eq!(parse("-"), Some(TimeControl::Untimed));
        assert_eq!(
            parse("1/86400"),
            Some(TimeControl::Periods {
                moves: Some(1),
                base: 86_400,
                increment: 0
            })
        );
        assert_eq!(
            parse("40/5400+30:1800+30"),
            Some(TimeControl::Periods {
                moves: Some(40),
                base: 5400,
                increment: 30
            })
        );
        for unreadable in [
            "",
            "?",
            "*180",
            "1e3",
            "60+1.5",
            "inf",
            "nan",
            "+",
            "60+",
            "+2",
            "60++2",
            "6 0",
            "-5",
            "1/abc",
            "40/7200:junk",
            "99999999999999999999999",
        ] {
            assert_eq!(parse(unreadable), None, "{unreadable:?}");
        }
    }

    #[test]
    fn a_pgn_time_control_has_lichess_s_speed() {
        for (text, speed) in [
            ("15", Speed::UltraBullet),
            ("15+0", Speed::UltraBullet),
            ("60+0", Speed::Bullet),
            ("120+1", Speed::Bullet),
            ("180+2", Speed::Blitz),
            ("300+5", Speed::Rapid),
            ("600+5", Speed::Rapid),
            ("1500", Speed::Classical),
            ("5400+30", Speed::Classical),
            ("40/7200:1800+30", Speed::Classical),
            ("-", Speed::Correspondence),
            // Chess.com's daily games: a day a move, not one 24-hour classical game.
            ("1/86400", Speed::Correspondence),
            ("1/259200", Speed::Correspondence),
        ] {
            assert_eq!(speed_of(text), Some(speed), "{text}");
        }
        assert_eq!(speed_of("?"), None);
    }

    /// A base or increment near `u64::MAX` overflowed `base + 40 * increment` in whole seconds
    /// (a panic in a debug build) in the database's reader.
    #[test]
    fn a_huge_time_control_is_classical_not_an_overflow() {
        assert_eq!(speed_of("18446744073709551615+1"), Some(Speed::Classical));
        assert_eq!(speed_of("1+461168601842738791"), Some(Speed::Classical));
    }
}
