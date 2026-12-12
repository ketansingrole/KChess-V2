use serde::de::DeserializeOwned;

pub(crate) fn parse<T: DeserializeOwned>(what: &str, text: &str) -> T {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("the built-in {what}: {error}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_built_in_data_reads() {
        assert!(
            crate::theme::presets()
                .as_array()
                .is_some_and(|themes| !themes.is_empty())
        );
        assert!(!crate::training::lessons::data().courses.is_empty());
        assert!(!crate::training::data::data().engine_ladder.is_empty());
        assert!(!crate::puzzle::theme_groups().is_empty());
    }
}
