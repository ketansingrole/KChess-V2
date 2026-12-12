use std::borrow::Cow;

#[derive(rust_embed::RustEmbed)]
#[folder = "../../apps/gpui/assets"]
#[include = "boards/*"]
#[include = "pieces/**/*.svg"]
struct Files;

pub fn shared(path: &str) -> Option<Cow<'static, [u8]>> {
    Files::get(path).map(|file| file.data)
}

pub fn paths() -> impl Iterator<Item = Cow<'static, str>> {
    Files::iter()
}
