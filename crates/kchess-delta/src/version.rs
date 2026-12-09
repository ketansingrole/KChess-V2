//! Release versions: `YEAR.MONTH.COUNTER` in the UTC release month (2026.10.0, 2026.10.1, …
//! 2026.11.0), without zero padding, so the version stays valid semver for Cargo and the update
//! manifests. Tags are the version after a `v`.

use std::fmt;

/// A release version, ordered as releases are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub year: u32,
    pub month: u32,
    pub counter: u64,
}

impl Version {
    /// `text` as a release version; none for anything else (`1.2`, `2026.10.1-beta`, `2026.01.0`).
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.split('.');
        let (year, month, counter) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        let plain = |part: &str| {
            !part.is_empty()
                && part.bytes().all(|b| b.is_ascii_digit())
                && (part == "0" || !part.starts_with('0'))
        };
        if !(plain(year) && plain(month) && plain(counter))
            || year.len() != 4
            || !year.starts_with("20")
        {
            return None;
        }
        let version = Version {
            year: year.parse().ok()?,
            month: month.parse().ok()?,
            counter: counter.parse().ok()?,
        };
        (1..=12).contains(&version.month).then_some(version)
    }

    /// A release tag (`v2026.10.12`) or version, surrounding space ignored.
    pub fn of_tag(tag: &str) -> Option<Version> {
        let text = tag.trim();
        Version::parse(text.strip_prefix('v').unwrap_or(text))
    }

    /// The version a release tag names: exactly `v` and the version (`v2026.10.12`).
    pub fn of_release_tag(tag: &str) -> Option<Version> {
        Version::parse(tag.strip_prefix('v')?)
    }

    /// The release after this one in the same month.
    pub fn next(self) -> Version {
        Version {
            counter: self.counter + 1,
            ..self
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.year, self.month, self.counter)
    }
}

#[cfg(test)]
mod tests {
    use super::Version;

}
