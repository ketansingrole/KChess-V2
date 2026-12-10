use std::collections::BTreeSet;
use std::sync::Mutex;

pub const SIGN_IN_SCOPES: [&str; 8] = [
    "board:play",
    "challenge:read",
    "challenge:write",
    "follow:read",
    "preference:read",
    "puzzle:read",
    "puzzle:write",
    "study:read",
];

#[derive(Clone, Debug, PartialEq)]
pub struct FeatureScope {
    pub name: &'static str,
    pub lets_kchess: kchess_contracts::said::Said,
}

pub const FEATURE_SCOPES: [FeatureScope; 11] = [
    FeatureScope {
        name: "challenge:bulk",
        lets_kchess: kchess_contracts::said::SCHEDULE_BULK_PAIRINGS,
    },
    FeatureScope {
        name: "engine:read",
        lets_kchess: kchess_contracts::said::USE_THE_ENGINES_REGISTERED_ON_YOUR_ACCOUNT,
    },
    FeatureScope {
        name: "engine:write",
        lets_kchess: kchess_contracts::said::SHARE_THIS_COMPUTERS_ENGINE_ON_LICHESS,
    },
    FeatureScope {
        name: "follow:write",
        lets_kchess: kchess_contracts::said::FOLLOW_AND_BLOCK_PLAYERS,
    },
    FeatureScope {
        name: "msg:write",
        lets_kchess: kchess_contracts::said::SEND_PRIVATE_MESSAGES,
    },
    FeatureScope {
        name: "preference:write",
        lets_kchess: kchess_contracts::said::CHANGE_YOUR_LICHESS_PREFERENCES_SUCH_AS_KID,
    },
    FeatureScope {
        name: "study:write",
        lets_kchess: kchess_contracts::said::CHANGE_YOUR_STUDIES_ON_LICHESS,
    },
    FeatureScope {
        name: "team:lead",
        lets_kchess: kchess_contracts::said::MANAGE_THE_TEAMS_YOU_LEAD,
    },
    FeatureScope {
        name: "team:read",
        lets_kchess: kchess_contracts::said::READ_YOUR_TEAMS_PRIVATE_DETAILS,
    },
    FeatureScope {
        name: "team:write",
        lets_kchess: kchess_contracts::said::JOIN_AND_LEAVE_TEAMS,
    },
    FeatureScope {
        name: "tournament:write",
        lets_kchess: kchess_contracts::said::CREATE_AND_JOIN_TOURNAMENTS,
    },
];

pub fn every_scope() -> Vec<&'static str> {
    let mut every: Vec<&'static str> = SIGN_IN_SCOPES
        .iter()
        .copied()
        .chain(FEATURE_SCOPES.iter().map(|scope| scope.name))
        .collect();
    every.sort_unstable();
    every
}

fn known(name: &str) -> Option<&'static str> {
    every_scope().into_iter().find(|scope| *scope == name)
}

pub fn feature_scopes_named_in(text: &str) -> Vec<FeatureScope> {
    let named: BTreeSet<&str> = text
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == ':'))
        .collect();
    FEATURE_SCOPES
        .iter()
        .filter(|scope| named.contains(scope.name))
        .cloned()
        .collect()
}

pub fn scopes_to_ask(granted: &[String], wanted: &BTreeSet<&'static str>) -> Vec<&'static str> {
    let mut asked: BTreeSet<&'static str> = SIGN_IN_SCOPES.into_iter().collect();
    asked.extend(granted.iter().filter_map(|scope| known(scope.trim())));
    asked.extend(wanted.iter().copied());
    asked.into_iter().collect()
}

pub fn missing_sign_in_scopes(granted: Option<&str>) -> Vec<String> {
    let granted: Vec<&str> = granted
        .map(|scopes| scopes.split(',').map(str::trim).collect())
        .unwrap_or_default();
    SIGN_IN_SCOPES
        .iter()
        .filter(|scope| !granted.contains(scope))
        .map(|scope| scope.to_string())
        .collect()
}

#[derive(Default)]
pub struct WantedScopes(Mutex<BTreeSet<&'static str>>);

impl WantedScopes {
    pub fn want(&self, scopes: &[FeatureScope]) {
        crate::tasks::lock(&self.0).extend(scopes.iter().map(|scope| scope.name));
    }

    pub fn wanted(&self) -> BTreeSet<&'static str> {
        crate::tasks::lock(&self.0).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_asks_for_neither_email_nor_messages() {
        assert!(!SIGN_IN_SCOPES.contains(&"email:read"));
        assert!(!SIGN_IN_SCOPES.contains(&"msg:write"));
        assert!(!every_scope().contains(&"email:read"));
        assert!(SIGN_IN_SCOPES.len() < every_scope().len() / 2 + 2);
    }

    #[test]
    fn no_scope_is_asked_both_at_sign_in_and_by_a_feature() {
        for scope in FEATURE_SCOPES {
            assert!(!SIGN_IN_SCOPES.contains(&scope.name), "{}", scope.name);
            assert!(
                !scope.lets_kchess.english().ends_with('.'),
                "{}",
                scope.name
            );
        }
        let every = every_scope();
        let unique: BTreeSet<&str> = every.iter().copied().collect();
        assert_eq!(unique.len(), every.len());
    }

    #[test]
    fn a_refusal_names_the_feature_scope_it_lacks() {
        let named = feature_scopes_named_in("Missing scope: msg:write");
        assert_eq!(named.len(), 1);
        assert_eq!(named[0].name, "msg:write");
        assert!(feature_scopes_named_in("Missing scope").is_empty());
        assert!(feature_scopes_named_in("Missing scope: board:play").is_empty());
        assert!(feature_scopes_named_in("Missing scope: team:leader").is_empty());
    }

    #[test]
    fn a_new_sign_in_keeps_what_was_granted_and_adds_what_a_feature_wanted() {
        let fresh = scopes_to_ask(&[], &BTreeSet::new());
        assert_eq!(fresh.len(), SIGN_IN_SCOPES.len());
        let granted = vec!["engine:write".to_string(), " email:read".to_string()];
        let wanted: BTreeSet<&'static str> = ["msg:write"].into_iter().collect();
        let asked = scopes_to_ask(&granted, &wanted);
        assert!(asked.contains(&"engine:write"));
        assert!(asked.contains(&"msg:write"));
        assert!(!asked.contains(&"email:read"));
        assert_eq!(asked.len(), SIGN_IN_SCOPES.len() + 2);
    }

    #[test]
    fn only_a_missing_sign_in_scope_asks_to_reconnect_up_front() {
        let every_feature: Vec<&str> = FEATURE_SCOPES.iter().map(|scope| scope.name).collect();
        assert_eq!(
            missing_sign_in_scopes(Some(&SIGN_IN_SCOPES.join(","))),
            Vec::<String>::new()
        );
        assert_eq!(
            missing_sign_in_scopes(Some(&every_feature.join(","))).len(),
            SIGN_IN_SCOPES.len()
        );
        assert_eq!(missing_sign_in_scopes(None).len(), SIGN_IN_SCOPES.len());
        let older = SIGN_IN_SCOPES
            .iter()
            .filter(|scope| **scope != "puzzle:write")
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        assert_eq!(
            missing_sign_in_scopes(Some(&older)),
            vec!["puzzle:write".to_string()]
        );
    }
}
