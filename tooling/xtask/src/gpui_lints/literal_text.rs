use std::collections::HashSet;

use syn::visit::{self, Visit};

use super::{Finding, line, macro_exprs};

pub(super) const LINT: &str = "literal_text";

pub(crate) const MIGRATED: [&str; 6] = [
    "crates/kchess-ui/src/widgets/",
    "crates/kchess-page-home/src/",
    "apps/gpui/src/shell.rs",
    "apps/gpui/src/shell/sidebar.rs",
    "apps/gpui/src/shell/activity.rs",
    "crates/kchess-ui-nav/src/page.rs",
];

const SINKS: [&str; 15] = [
    "child",
    "label",
    "accessibility_label",
    "aria_label",
    "aria_value",
    "tooltip",
    "tooltip_with_action",
    "heading",
    "hint",
    "caption",
    "badge",
    "spoken",
    "spoken_heading",
    "empty_state",
    "trailing_icon",
];

const QUIET_MACROS: [&str; 22] = [
    "panic",
    "unreachable",
    "todo",
    "unimplemented",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "include_str",
    "include_bytes",
    "env",
    "concat",
    "cfg",
    "matches",
    "stringify",
    "error",
    "warn",
    "info",
    "debug",
    "trace",
];

const QUIET_METHODS: [&str; 4] = ["expect", "context", "with_context", "warn_on_err"];

pub(crate) fn migrated(path: &str) -> bool {
    MIGRATED.iter().any(|prefix| path.starts_with(prefix))
}

pub(super) fn found(file: &syn::File) -> Vec<Finding> {
    let mut read = LiteralText::default();
    read.visit_file(file);
    read.found
}

pub(crate) fn is_text(value: &str, in_sink: bool) -> bool {
    let bare = without_placeholders(value);
    let words: Vec<&str> = bare
        .split(|letter: char| !letter.is_ascii_alphabetic())
        .filter(|word| word.len() >= 2)
        .collect();
    if words.is_empty() || is_constant_name(&bare) {
        return false;
    }
    in_sink
        || bare.contains(char::is_whitespace)
        || words
            .iter()
            .any(|word| word.chars().any(|letter| letter.is_ascii_uppercase()))
}

fn is_constant_name(text: &str) -> bool {
    text.chars()
        .all(|letter| letter.is_ascii_uppercase() || letter.is_ascii_digit() || letter == '_')
}

fn without_placeholders(value: &str) -> String {
    let mut bare = String::with_capacity(value.len());
    let mut letters = value.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '{' if letters.peek() == Some(&'{') => {
                letters.next();
                bare.push('{');
            }
            '{' => {
                for inside in letters.by_ref() {
                    if inside == '}' {
                        break;
                    }
                }
            }
            _ => bare.push(letter),
        }
    }
    bare
}

fn is_test_only(attrs: &[syn::Attribute]) -> bool {
    super::is_test(attrs)
        || attrs.iter().any(|attr| {
            attr.path().is_ident("cfg")
                && attr
                    .meta
                    .require_list()
                    .is_ok_and(|list| list.tokens.to_string().contains("test"))
        })
}

fn last_name(path: &syn::Path) -> String {
    path.segments
        .last()
        .map_or_else(String::new, |last| last.ident.to_string())
}

#[derive(Default)]
struct LiteralText {
    found: Vec<Finding>,
    seen: HashSet<(usize, usize)>,
}

impl LiteralText {
    fn judge(&mut self, literal: &syn::LitStr, in_sink: bool) {
        let at = literal.span().start();
        if self.seen.contains(&(at.line, at.column)) || !is_text(&literal.value(), in_sink) {
            return;
        }
        self.seen.insert((at.line, at.column));
        self.found.push(Finding {
            line: line(literal.span()),
            lint: LINT,
            message: format!(
                "{:?} is words a person reads, written in the code: add it to \
                 crates/kchess-ui/src/text/en-GB.ftl and name it in src/text/messages.rs, then \
                 use `kchess_ui::text`",
                literal.value()
            ),
        });
    }

    fn sink_arguments<'a>(&mut self, arguments: impl IntoIterator<Item = &'a syn::Expr>) {
        for argument in arguments {
            if let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(literal),
                ..
            }) = argument
            {
                self.judge(literal, true);
            }
        }
    }
}

impl<'ast> Visit<'ast> for LiteralText {
    fn visit_attribute(&mut self, _: &'ast syn::Attribute) {}

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !is_test_only(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !is_test_only(&item.attrs) {
            visit::visit_item_fn(self, item);
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !is_test_only(&item.attrs) {
            visit::visit_impl_item_fn(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if !is_test_only(&item.attrs) {
            visit::visit_item_impl(self, item);
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        let syn::Expr::Path(function) = &*call.func else {
            visit::visit_expr_call(self, call);
            return;
        };
        if function
            .path
            .segments
            .iter()
            .any(|segment| segment.ident == "log")
        {
            return;
        }
        let name = last_name(&function.path);
        if name == "trailing_icon" {
            self.sink_arguments(call.args.iter().nth(1));
        } else if SINKS.contains(&name.as_str()) {
            self.sink_arguments(&call.args);
        }
        let keywords = function
            .path
            .segments
            .iter()
            .any(|segment| segment.ident == "ActionInfo")
            && name == "new";
        for (index, argument) in call.args.iter().enumerate() {
            if !(keywords && index == 3) {
                self.visit_expr(argument);
            }
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let method = call.method.to_string();
        if QUIET_METHODS.contains(&method.as_str()) {
            self.visit_expr(&call.receiver);
            return;
        }
        if SINKS.contains(&method.as_str()) {
            self.sink_arguments(&call.args);
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        if !matches!(&field.member, syn::Member::Named(name) if name == "keywords") {
            visit::visit_field_value(self, field);
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if QUIET_MACROS.contains(&last_name(&mac.path).as_str()) {
            return;
        }
        for expr in macro_exprs(mac) {
            self.visit_expr(&expr);
        }
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        self.judge(literal, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_of(text: &str) -> Vec<usize> {
        let file = syn::parse_file(text).expect("the snippet parses");
        found(&file)
            .into_iter()
            .map(|finding| finding.line)
            .collect()
    }

    #[test]
    fn words_a_person_reads_are_refused_and_names_for_the_code_are_not() {
        let text = r#"
fn row(count: usize) -> Div {
    div()
        .id("home-row")
        .child(icon("arrow-right"))
        .child("Recent games")
        .child(caption("score", palette))
        .child(format!("{count} games"))
        .child(format!("{count}–{}", count + 1))
        .child(text::RECENT_GAMES)
        .aria_label(format!("{}-row", count))
        .child(var("KCHESS_PAGE_FILE"))
}
"#;
        assert_eq!(lines_of(text), [6, 7, 8]);
    }

    #[test]
    fn logs_tests_keywords_and_panics_may_keep_their_words() {
        let text = r#"
const INFO: PageInfo = PageInfo { label: text::PAGE_HOME, keywords: "start overview" };
fn act() {
    crate::log::write(Level::Warn, "home", &format!("Reading failed: {}", cause));
    ActionInfo::new("home:review", text::REVIEW_LAST_GAME, "microscope", "analyse recent");
    value.expect("The value is there");
    panic!("Never here");
}
#[cfg(any(test, feature = "test-support"))]
fn fixture() -> String {
    "A fixture".into()
}
#[cfg(test)]
mod tests {
    fn named() -> &'static str { "Any words" }
}
"#;
        assert_eq!(lines_of(text), Vec::<usize>::new());
    }

    #[test]
    fn a_word_is_text_by_its_capitals_its_spaces_or_where_it_goes() {
        assert!(is_text("Cancel", false));
        assert!(is_text("just now", false));
        assert!(is_text("{} game{}", false));
        assert!(is_text("score", true));
        assert!(!is_text("score", false));
        assert!(!is_text("{label}: {value}", false));
        assert!(!is_text("status-enter-{}", false));
        assert!(!is_text("KCHESS_DEBUG", false));
        assert!(!is_text("W", true));
    }
}
