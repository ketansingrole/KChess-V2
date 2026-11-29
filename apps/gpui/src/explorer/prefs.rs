//! The explorer's settings, kept as the view preference `explorer`.

/// The explorer's settings, as the profile keeps them. A value no release writes reads as the
/// default, so an old or damaged preference still loads.
pub(super) use kchess_contracts::types::ExplorerPreferences as Prefs;

pub(super) fn toggled<T: PartialEq + Clone>(list: &[T], value: &T) -> Vec<T> {
    if list.contains(value) {
        list.iter()
            .filter(|entry| *entry != value)
            .cloned()
            .collect()
    } else {
        list.iter().cloned().chain([value.clone()]).collect()
    }
}
