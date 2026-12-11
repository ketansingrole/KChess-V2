use crate::perf::Speed;

const STARTS: [(Speed, f64); 4] = [
    (Speed::Bullet, 30.0),
    (Speed::Blitz, 180.0),
    (Speed::Rapid, 480.0),
    (Speed::Classical, 1500.0),
];

pub fn estimated_seconds(base: f64, increment: f64) -> f64 {
    base + 40.0 * increment
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeControl {
    Untimed,
    Clock {
        base: u64,
        increment: u64,
    },
    Periods {
        moves: Option<u64>,
        base: u64,
        increment: u64,
    },
}

impl TimeControl {
    pub fn speed(self) -> Speed {
        match self {
            TimeControl::Untimed | TimeControl::Periods { moves: Some(1), .. } => {
                Speed::Correspondence
            }
            TimeControl::Clock { base, increment }
            | TimeControl::Periods {
                base, increment, ..
            } => speed(base as f64, increment as f64),
        }
    }

    pub fn clock(self) -> Option<(u64, u64)> {
        match self {
            TimeControl::Clock { base, increment } => Some((base, increment)),
            _ => None,
        }
    }
}

pub fn parse(text: &str) -> Option<TimeControl> {
    let text = text.trim();
    if text == "-" {
        return Some(TimeControl::Untimed);
    }
    let mut fields = text.split(':').map(period);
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

pub fn speed_of(text: &str) -> Option<Speed> {
    parse(text).map(TimeControl::speed)
}

fn period(text: &str) -> Option<(Option<u64>, u64, u64)> {
    let (moves, clock) = match text.split_once('/') {
        Some((moves, clock)) => (Some(whole_number(moves)?), clock),
        None => (None, text),
    };
    let (base, increment) = match clock.split_once('+') {
        Some((base, increment)) => (whole_number(base)?, whole_number(increment)?),
        None => (whole_number(clock)?, 0),
    };
    Some((moves, base, increment))
}

fn whole_number(text: &str) -> Option<u64> {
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
        assert_eq!(speed(0.0, 1.0), Speed::Bullet);
        assert_eq!(speed(140.0, 1.0), Speed::Blitz);
        assert_eq!(speed(300.0, 3.0), Speed::Blitz);
        assert_eq!(speed(300.0, 5.0), Speed::Rapid);
        assert_eq!(speed(1200.0, 7.0), Speed::Rapid);
        assert_eq!(speed(1200.0, 8.0), Speed::Classical);
        assert_eq!(speed(1499.0, 0.025), Speed::Classical);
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
            ("1/86400", Speed::Correspondence),
            ("1/259200", Speed::Correspondence),
        ] {
            assert_eq!(speed_of(text), Some(speed), "{text}");
        }
        assert_eq!(speed_of("?"), None);
    }

    #[test]
    fn a_huge_time_control_is_classical_not_an_overflow() {
        assert_eq!(speed_of("18446744073709551615+1"), Some(Speed::Classical));
        assert_eq!(speed_of("1+461168601842738791"), Some(Speed::Classical));
    }
}
