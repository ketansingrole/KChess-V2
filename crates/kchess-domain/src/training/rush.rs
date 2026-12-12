use serde::{Deserialize, Serialize};

use super::pad2;
use crate::js;

const COMBO_BONUS_MS: [(u32, f64); 4] = [(5, 3000.0), (12, 5000.0), (20, 7000.0), (30, 10_000.0)];

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ladder {
    pub from: f64,
    pub to: f64,
    pub count: f64,
}

crate::union!(
    RushChoice {
        Storm = "storm",
        Streak = "streak",
        ThreeMinutes = "3min",
        FiveMinutes = "5min",
        Survival = "survival",
    }
);

crate::union!(
    RushMode {
        Storm = "storm",
        Streak = "streak",
        Rush = "rush",
    }
);

crate::union!(
    RushVariant {
        Standard = "standard",
        ThreeMinutes = "3min",
        FiveMinutes = "5min",
        Survival = "survival",
    }
);

crate::union!(
    RushEnd {
        Time = "time",
        Strikes = "strikes",
        Complete = "complete",
        Ended = "ended",
    }
);

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RushConfig {
    pub mode: RushMode,
    pub variant: RushVariant,
    pub title: String,
    pub rules: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strikes: Option<f64>,
    pub skips: f64,
    pub penalty_ms: f64,
    pub combo: bool,
    pub ladder: Ladder,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RushState {
    pub score: f64,
    pub moves: f64,
    pub mistakes: f64,
    pub combo: f64,
    pub max_combo: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_left_ms: Option<f64>,
    pub skips_left: f64,
    pub highest: f64,
    pub bonus_ms: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<RushEnd>,
}

fn js_truthy(n: f64) -> bool {
    n != 0.0 && !n.is_nan()
}

pub fn combo_bonus_ms(combo: f64) -> f64 {
    if let Some(&(_, ms)) = COMBO_BONUS_MS
        .iter()
        .find(|(at, _)| f64::from(*at) == combo)
    {
        return ms;
    }
    if combo > 30.0 && combo % 10.0 == 0.0 {
        10_000.0
    } else {
        0.0
    }
}

pub fn combo_progress(combo: f64) -> f64 {
    let previous = COMBO_BONUS_MS
        .iter()
        .rev()
        .map(|(at, _)| f64::from(*at))
        .find(|at| *at <= combo);
    let next = COMBO_BONUS_MS
        .iter()
        .map(|(at, _)| f64::from(*at))
        .find(|at| *at > combo)
        .unwrap_or(if combo < 30.0 {
            30.0
        } else {
            (combo / 10.0).floor() * 10.0 + 10.0
        });
    let base = if combo >= 30.0 {
        (combo / 10.0).floor() * 10.0
    } else {
        previous.unwrap_or(0.0)
    };
    js::min(1.0, (combo - base) / (next - base))
}

pub fn format_run_clock(ms: f64) -> String {
    let clamped = js::max(0.0, ms);
    let total_seconds = (clamped / 1000.0).floor();
    let minutes = (total_seconds / 60.0).floor();
    let seconds = pad2(total_seconds % 60.0);
    if clamped < 10_000.0 && clamped > 0.0 {
        format!("0:{seconds}.{}", ((clamped % 1000.0) / 100.0).floor())
    } else {
        format!("{}:{seconds}", js::number_to_string(minutes))
    }
}

impl RushState {
    pub fn new(config: &RushConfig) -> Self {
        Self {
            score: 0.0,
            moves: 0.0,
            mistakes: 0.0,
            combo: 0.0,
            max_combo: 0.0,
            time_left_ms: config.duration_ms,
            skips_left: config.skips,
            highest: 0.0,
            bonus_ms: 0.0,
            over: None,
        }
    }

    fn is_over(&self) -> bool {
        self.over.is_some()
    }

    pub fn correct_move(&mut self, config: &RushConfig) -> f64 {
        if self.is_over() {
            return 0.0;
        }
        self.moves += 1.0;
        self.combo += 1.0;
        self.max_combo = js::max(self.max_combo, self.combo);
        let bonus = if config.combo {
            combo_bonus_ms(self.combo)
        } else {
            0.0
        };
        if let Some(left) = self.time_left_ms.as_mut()
            && js_truthy(bonus)
        {
            *left += bonus;
            self.bonus_ms += bonus;
        }
        bonus
    }

    pub fn puzzle_solved(&mut self, rating: f64) {
        if self.is_over() {
            return;
        }
        self.score += 1.0;
        self.highest = js::max(self.highest, rating);
    }

    pub fn mistake(&mut self, config: &RushConfig) {
        if self.is_over() {
            return;
        }
        self.mistakes += 1.0;
        self.combo = 0.0;
        if js_truthy(config.penalty_ms)
            && let Some(left) = self.time_left_ms
        {
            let left = left - config.penalty_ms;
            self.time_left_ms = Some(left);
            if left <= 0.0 {
                self.finish(RushEnd::Time);
            }
        }
        if let Some(strikes) = config.strikes.filter(|s| js_truthy(*s))
            && self.mistakes >= strikes
        {
            self.finish(RushEnd::Strikes);
        }
    }

    pub fn skip(&mut self) -> bool {
        if self.is_over() || self.skips_left <= 0.0 {
            return false;
        }
        self.skips_left -= 1.0;
        true
    }

    pub fn tick(&mut self, elapsed_ms: f64) {
        if self.is_over() {
            return;
        }
        if let Some(left) = self.time_left_ms {
            let left = left - elapsed_ms;
            self.time_left_ms = Some(left);
            if left <= 0.0 {
                self.finish(RushEnd::Time);
            }
        }
    }

    pub fn finish(&mut self, reason: RushEnd) {
        if self.is_over() {
            return;
        }
        self.over = Some(reason);
        if let Some(left) = self.time_left_ms {
            self.time_left_ms = Some(js::max(0.0, left));
        }
    }

    pub fn accuracy(&self) -> f64 {
        let total = self.moves + self.mistakes;
        if js_truthy(total) {
            js::round(self.moves / total * 100.0)
        } else {
            0.0
        }
    }
}
