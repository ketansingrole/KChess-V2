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

}
