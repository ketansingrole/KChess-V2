use syn::spanned::Spanned as _;
use syn::visit::{self, Visit};

use super::*;
use crate::comments;

const SHOWS_THE_PANIC: &str = "crates/kchess-host/tests/tls_provider.rs";

const CLIENT_TYPES: [&str; 2] = ["Client", "ClientBuilder"];

const WHY: &str = "a reqwest client made by `Default` takes no TLS provider: reqwest finds rustls's \
    only when `kchess_host::http::client` has installed it, and panics on its first request when \
    nothing in the process did that first; start it from `kchess_host::http::client()` \
    (docs/adr/0308-a-reqwest-client-is-never-made-by-default.md)";

struct Names {
    crates: Vec<String>,
    clients: Vec<String>,
}

impl Names {
    fn of(file: &syn::File) -> Names {
        let mut names = Names {
            crates: vec!["reqwest".into()],
            clients: Vec::new(),
        };
        names.visit_file(file);
        names
    }

    fn take(&mut self, prefix: &[String], tree: &syn::UseTree) {
        let from_reqwest = prefix.len() == 1 && self.crates.contains(&prefix[0]);
        match tree {
            syn::UseTree::Path(path) => {
                let mut longer = prefix.to_vec();
                longer.push(path.ident.to_string());
                self.take(&longer, &path.tree);
            }
            syn::UseTree::Name(name) => {
                let name = name.ident.to_string();
                if from_reqwest && CLIENT_TYPES.contains(&name.as_str()) {
                    self.clients.push(name);
                }
            }
            syn::UseTree::Rename(rename) => {
                let name = rename.ident.to_string();
                let alias = rename.rename.to_string();
                if prefix.is_empty() && self.crates.contains(&name) {
                    self.crates.push(alias);
                } else if from_reqwest && CLIENT_TYPES.contains(&name.as_str()) {
                    self.clients.push(alias);
                }
            }
            syn::UseTree::Glob(_) => {
                if from_reqwest {
                    self.clients
                        .extend(CLIENT_TYPES.iter().map(|name| (*name).to_string()));
                }
            }
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.take(prefix, tree);
                }
            }
        }
    }

    fn is_client(&self, segments: &[String]) -> bool {
        match segments {
            [only] => self.clients.contains(only),
            [krate, name] => self.crates.contains(krate) && CLIENT_TYPES.contains(&name.as_str()),
            _ => false,
        }
    }

    fn path_is_client(&self, path: &syn::Path) -> bool {
        self.is_client(&idents(path))
    }

    fn names_client(&self, ty: &syn::Type) -> bool {
        let mut seen = SeesClient {
            names: self,
            seen: false,
        };
        seen.visit_type(ty);
        seen.seen
    }
}

impl<'ast> Visit<'ast> for Names {
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.take(&[], &item.tree);
    }
}

struct SeesClient<'a> {
    names: &'a Names,
    seen: bool,
}

impl<'ast> Visit<'ast> for SeesClient<'_> {
    fn visit_type_path(&mut self, ty: &'ast syn::TypePath) {
        self.seen |= ty.qself.is_none() && self.names.path_is_client(&ty.path);
        visit::visit_type_path(self, ty);
    }
}

fn idents(path: &syn::Path) -> Vec<String> {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect()
}

struct Defaults<'a> {
    names: &'a Names,
    lines: Vec<usize>,
}

impl Defaults<'_> {
    fn made_by_default(&self, path: &syn::ExprPath) -> bool {
        let segments = idents(&path.path);
        let Some((last, before)) = segments.split_last() else {
            return false;
        };
        if last != "default" {
            return false;
        }
        match &path.qself {
            None => self.names.is_client(before),
            Some(qself) => match &*qself.ty {
                syn::Type::Path(ty) => ty.qself.is_none() && self.names.path_is_client(&ty.path),
                _ => false,
            },
        }
    }

    fn derives_default(&mut self, attrs: &[syn::Attribute], fields: &[&syn::Field], at: usize) {
        let derived = attrs.iter().any(|attr| {
            let mut default = false;
            if attr.path().is_ident("derive") {
                attr.parse_nested_meta(|meta| {
                    default |= meta.path.is_ident("Default");
                    Ok(())
                })
                .ok();
            }
            default
        });
        if derived
            && fields
                .iter()
                .any(|field| self.names.names_client(&field.ty))
        {
            self.lines.push(at);
        }
    }
}

impl<'ast> Visit<'ast> for Defaults<'_> {
    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if self.made_by_default(path) {
            self.lines.push(path.span().start().line);
        }
        visit::visit_expr_path(self, path);
    }

    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        let fields: Vec<&syn::Field> = item.fields.iter().collect();
        self.derives_default(&item.attrs, &fields, item.ident.span().start().line);
        visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        let fields: Vec<&syn::Field> = item
            .variants
            .iter()
            .flat_map(|variant| variant.fields.iter())
            .collect();
        self.derives_default(&item.attrs, &fields, item.ident.span().start().line);
        visit::visit_item_enum(self, item);
    }
}

fn clients_made_by_default(files: &[(String, String)]) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for (path, text) in files
        .iter()
        .filter(|(path, text)| path != SHOWS_THE_PANIC && text.contains("reqwest"))
    {
        let file = syn::parse_file(text).map_err(|cause| format!("{path}: {cause}"))?;
        let names = Names::of(&file);
        let mut defaults = Defaults {
            names: &names,
            lines: Vec::new(),
        };
        defaults.visit_file(&file);
        found.extend(
            defaults
                .lines
                .into_iter()
                .map(|line| format!("{path}:{line}: {WHY}")),
        );
    }
    Ok(found)
}

#[test]
fn no_reqwest_client_is_made_by_default() {
    let files = comments::sources(&root()).unwrap();
    let found = clients_made_by_default(&files).unwrap();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn every_way_of_naming_a_default_reqwest_client_is_refused() {
    let made = [
        "fn f() { let c = reqwest::Client::default(); }",
        "fn f() { let c = ::reqwest::ClientBuilder::default().build(); }",
        "use reqwest::Client;\nfn f() { let c = Client::default(); }",
        "use reqwest::{Client as Http, Url};\nfn f() { let c = Http::default(); }",
        "use reqwest::*;\nfn f() { let c = ClientBuilder::default(); }",
        "use reqwest as net;\nfn f() { let c = net::Client::default(); }",
        "fn f() { let c = <reqwest::Client as Default>::default(); }",
        "fn f() { let c = <reqwest::Client>::default(); }",
        "fn f() { let c: Option<reqwest::Client> = None; c.unwrap_or_else(reqwest::Client::default); }",
        "#[derive(Debug, Default)]\nstruct S { client: reqwest::Client }",
        "use reqwest::Client;\n#[derive(Default)]\nstruct S(Option<Vec<Client>>);",
        "#[derive(Default)]\nenum E { #[default] A, B(reqwest::Client) }",
    ];
    for text in made {
        let files = [file("crates/kchess-x/src/lib.rs", text)];
        let found = clients_made_by_default(&files).unwrap();
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert!(
            found[0].starts_with("crates/kchess-x/src/lib.rs:"),
            "{found:?}"
        );
    }
}

#[test]
fn a_client_from_kchess_host_or_another_crate_is_not_refused() {
    let kept = [
        "fn f() { let c = kchess_host::http::client().build(); }",
        "use kchess_client::Client;\nfn f() { let c = Client::default(); let r = reqwest::Url::parse(\"\"); }",
        "#[derive(Default)]\nstruct S { url: Option<reqwest::Url> }",
        "#[derive(Clone)]\nstruct S { client: reqwest::Client }",
    ];
    for text in kept {
        let files = [file("crates/kchess-x/src/lib.rs", text)];
        assert_eq!(
            clients_made_by_default(&files).unwrap(),
            Vec::<String>::new(),
            "{text}"
        );
    }
}
