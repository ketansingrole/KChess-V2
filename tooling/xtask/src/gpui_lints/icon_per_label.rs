pub(super) fn literal(expr: &syn::Expr) -> Option<String> {
    match expr {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(text),
            ..
        }) => Some(text.value()),
        _ => None,
    }
}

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

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Labelled {
    pub(super) label: String,
    pub(super) icon: String,
    pub(super) line: usize,
}
