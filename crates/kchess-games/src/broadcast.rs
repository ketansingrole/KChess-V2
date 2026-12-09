use kchess_contracts::types::{BroadcastRoundRef, BroadcastTourDetail};

pub fn opening_round(tour: &BroadcastTourDetail) -> Option<&BroadcastRoundRef> {
    let rounds = &tour.rounds;
    rounds
        .iter()
        .find(|round| tour.default_round_id.as_deref() == Some(round.id.as_str()))
        .or_else(|| rounds.iter().find(|round| round.ongoing))
        .or(rounds.last())
}

#[cfg(test)]
mod tests {
    use super::opening_round;
    use kchess_contracts::types::{BroadcastRoundRef, BroadcastTourDetail};

    fn round(id: &str, ongoing: bool) -> BroadcastRoundRef {
        BroadcastRoundRef {
            id: id.into(),
            name: id.into(),
            ongoing,
            finished: false,
            starts_at: None,
        }
    }

    fn tour(rounds: Vec<BroadcastRoundRef>, default_round_id: Option<&str>) -> BroadcastTourDetail {
        BroadcastTourDetail {
            id: "t".into(),
            name: "T".into(),
            description: None,
            rounds,
            default_round_id: default_round_id.map(String::from),
            info: Default::default(),
            team_table: false,
            group: None,
        }
    }

}
