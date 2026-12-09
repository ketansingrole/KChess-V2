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
mod tests {}
