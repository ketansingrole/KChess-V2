//! Lichess rating categories (perfs): a game speed, or a variant other than standard chess. The
//! one list every rule, check and label reads its keys from.

use crate::named::{Named, WireKey};
use crate::variant::Variant;

crate::wire_enum!(#[doc = "How fast a game is played, as Lichess groups ratings and explorer games; fastest first."] Speed, SPEEDS {
    UltraBullet = "ultraBullet",
    Bullet = "bullet",
    Blitz = "blitz",
    Rapid = "rapid",
    Classical = "classical",
    Correspondence = "correspondence",
});

impl Speed {
    pub const fn label(self) -> &'static str {
        match self {
            Speed::UltraBullet => "UltraBullet",
            Speed::Bullet => "Bullet",
            Speed::Blitz => "Blitz",
            Speed::Rapid => "Rapid",
            Speed::Classical => "Classical",
            Speed::Correspondence => "Correspondence",
        }
    }
}

impl Named<Speed> {
    /// Its label; a key KChess does not know reads as itself.
    pub fn label(&self) -> &str {
        match self.known() {
            Some(speed) => speed.label(),
            None => self.as_str(),
        }
    }
}

impl Named<Perf> {
    /// Its label; a key KChess does not know reads as itself.
    pub fn label(&self) -> &str {
        match self.known() {
            Some(perf) => perf.label(),
            None => self.as_str(),
        }
    }

    /// The speed it rates, when it is one.
    pub fn speed(&self) -> Option<Speed> {
        match self.known()? {
            Perf::Speed(speed) => Some(speed),
            Perf::Variant(_) => None,
        }
    }
}

/// A Lichess rating category, by its key on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Perf {
    Speed(Speed),
    /// A variant other than standard chess, rated on its own at every speed.
    Variant(Variant),
}

impl Perf {
    /// The speeds, then the variants in `Variant::ALL`'s order.
    pub const ALL: [Perf; 14] = [
        Perf::Speed(Speed::UltraBullet),
        Perf::Speed(Speed::Bullet),
        Perf::Speed(Speed::Blitz),
        Perf::Speed(Speed::Rapid),
        Perf::Speed(Speed::Classical),
        Perf::Speed(Speed::Correspondence),
        Perf::Variant(Variant::Chess960),
        Perf::Variant(Variant::KingOfTheHill),
        Perf::Variant(Variant::ThreeCheck),
        Perf::Variant(Variant::Antichess),
        Perf::Variant(Variant::Atomic),
        Perf::Variant(Variant::Horde),
        Perf::Variant(Variant::RacingKings),
        Perf::Variant(Variant::Crazyhouse),
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Perf::Speed(speed) => speed.as_str(),
            Perf::Variant(variant) => variant.as_str(),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Perf::Speed(speed) => speed.label(),
            Perf::Variant(variant) => variant.label(),
        }
    }

    /// The perf a key names; `None` for any other key (`standard` is not a perf).
    pub fn from_key(key: &str) -> Option<Perf> {
        Perf::ALL.into_iter().find(|perf| perf.key() == key)
    }
}

impl WireKey for Perf {
    fn from_key(key: &str) -> Option<Perf> {
        Perf::from_key(key)
    }

    fn as_str(self) -> &'static str {
        self.key()
    }
}

impl serde::Serialize for Perf {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.key())
    }
}

impl<'de> serde::Deserialize<'de> for Perf {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = std::borrow::Cow::<'de, str>::deserialize(deserializer)?;
        Perf::from_key(&key).ok_or_else(|| serde::de::Error::unknown_variant(&key, &PERF_KEYS))
    }
}

/// Its schema: one of `PERF_KEYS`.
impl schemars::JsonSchema for Perf {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Perf".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string", "enum": PERF_KEYS })
    }
}

/// Every perf's key, in `Perf::ALL`'s order.
pub(crate) const PERF_KEYS: [&str; 14] = {
    let mut keys = [""; 14];
    let mut i = 0;
    while i < keys.len() {
        keys[i] = Perf::ALL[i].key();
        i += 1;
    }
    keys
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variant but standard chess is a perf of its own, and no key is listed twice.
    #[test]
    fn the_perfs_are_the_speeds_and_the_other_variants() {
        let variants: Vec<Variant> = Variant::ALL
            .iter()
            .copied()
            .filter(|variant| *variant != Variant::Standard)
            .collect();
        let listed: Vec<Variant> = Perf::ALL
            .into_iter()
            .filter_map(|perf| match perf {
                Perf::Variant(variant) => Some(variant),
                Perf::Speed(_) => None,
            })
            .collect();
        assert_eq!(listed, variants);
        let mut keys = PERF_KEYS.to_vec();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), PERF_KEYS.len());
        assert_eq!(&PERF_KEYS[..6], SPEEDS);
        assert_eq!(Speed::from_key("chess960"), None);
    }

    #[test]
    fn a_speed_key_reads_as_its_label() {
        assert_eq!(Named::<Speed>::from("ultraBullet").label(), "UltraBullet");
        assert_eq!(Named::<Speed>::from("blitz").label(), "Blitz");
        assert_eq!(Named::<Speed>::from("hyper").label(), "hyper");
    }

    /// Every perf reads back from its key, as itself on the wire; no other key is one.
    #[test]
    fn a_perf_reads_from_its_key() {
        for perf in Perf::ALL {
            assert_eq!(Perf::from_key(perf.key()), Some(perf));
            let json = serde_json::to_string(&perf).unwrap();
            assert_eq!(json, format!("\"{}\"", perf.key()));
            assert_eq!(serde_json::from_str::<Perf>(&json).unwrap(), perf);
        }
        assert_eq!(Perf::from_key("standard"), None);
        assert!(serde_json::from_str::<Perf>("\"puzzle\"").is_err());
        assert_eq!(
            Named::<Perf>::from("kingOfTheHill").label(),
            "King of the Hill"
        );
        assert_eq!(Named::<Perf>::from("puzzle").label(), "puzzle");
        assert_eq!(Named::<Perf>::from("rapid").speed(), Some(Speed::Rapid));
        assert_eq!(Named::<Perf>::from("horde").speed(), None);
    }

    /// A perf is labelled as its speed or its variant is.
    #[test]
    fn a_perf_reads_as_its_speed_or_variant() {
        let labels: Vec<&str> = Perf::ALL.into_iter().map(Perf::label).collect();
        assert_eq!(
            labels,
            [
                "UltraBullet",
                "Bullet",
                "Blitz",
                "Rapid",
                "Classical",
                "Correspondence",
                "Chess960",
                "King of the Hill",
                "Three-check",
                "Antichess",
                "Atomic",
                "Horde",
                "Racing Kings",
                "Crazyhouse",
            ]
        );
    }
}
