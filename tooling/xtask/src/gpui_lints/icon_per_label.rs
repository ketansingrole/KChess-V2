//! `icon_per_label`: one label, one icon, across the app.

/// The string a literal expression writes (`"Reconnect"`).
pub(super) fn literal(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(text),
            ..
        }) => Some(text.value()),
        _ => None,
    }
}

/// Each label drawn with more than one icon, at every place it is: `icon_per_label`.
pub(super) fn mixed_icons(buttons: &[(String, Labelled)]) -> Vec<String> {
    let mut by_label: std::collections::BTreeMap<&str, Vec<&(String, Labelled)>> =
        std::collections::BTreeMap::new();
    for button in buttons {
        by_label.entry(&button.1.label).or_default().push(button);
    }
    let mut found = Vec::new();
    for (label, places) in by_label {
        let icons: std::collections::BTreeSet<&str> = places
            .iter()
            .map(|(_, button)| button.icon.as_str())
            .collect();
        if icons.len() < 2 {
            continue;
        }
        let all = icons.into_iter().collect::<Vec<_>>().join("`, `");
        for (path, button) in places {
            found.push(format!(
                "{path}:{}: icon_per_label: `{label}` is drawn with `{}` here, and across the app \
                 with `{all}`: one action, one icon (a different action says why on the line \
                 before, `// gpui-lints: allow(icon_per_label) <reason>`)",
                button.line, button.icon
            ));
        }
    }
    found
}

/// A kit button's label and its icon's name, where the label is.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Labelled {
    pub(super) label: String,
    pub(super) icon: String,
    pub(super) line: usize,
}

#[cfg(test)]
mod tests {
    use super::super::*;

    /// Follow player was a plus on Friends and a person-plus on Players.
    #[test]
    fn a_label_drawn_with_two_icons_is_found_in_every_place() {
        let friends = r#"
fn header() -> Div {
    div().child(Button::new("follow").icon(icon("plus")).label("Follow player"))
}
"#;
        let players = r#"
fn card() -> Div {
    div()
        .child(Button::new("follow").outline().icon(icon("user-plus")).label("Follow player"))
        .child(Button::new("save").icon(icon("save")).label(text))
        .child(Button::new("go").label("Go"))
        // gpui-lints: allow(icon_per_label) removes the list, not the history
        .child(Button::new("clear").icon(icon("x")).label(
            "Clear",
        ))
}
"#;
        let history = r#"
fn bar() -> Div {
    div().child(Button::new("clear").icon(icon("trash-2")).label("Clear"))
}
"#;
        let mut buttons = Vec::new();
        for (path, text) in [
            ("friends.rs", friends),
            ("players.rs", players),
            ("history.rs", history),
        ] {
            let file = syn::parse_file(text).expect("the snippet parses");
            let (_, found) = read(&file, text);
            buttons.extend(found.into_iter().map(|button| (path.to_string(), button)));
        }
        let found = mixed_icons(&buttons);
        let places: Vec<&str> = found
            .iter()
            .map(|finding| finding.split(": icon_per_label").next().unwrap_or_default())
            .collect();
        assert_eq!(places, ["friends.rs:3", "players.rs:4"], "{found:#?}");
    }
}
