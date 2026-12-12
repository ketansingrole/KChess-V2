use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
#[include = "icons/*.svg"]
struct Icons;

pub(crate) use kchess_ui::icon;

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
#[include = "icon.png"]
#[include = "icon-splash.png"]
struct Own;

pub(crate) use kchess_ui_board::assets::shared;

pub(crate) struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(file) = Icons::get(path) {
            return Ok(Some(file.data));
        }
        if let Some(file) = Own::get(path) {
            return Ok(Some(file.data));
        }
        if let Some(bytes) = shared(path) {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut names: Vec<SharedString> = Icons::iter()
            .chain(Own::iter())
            .chain(kchess_ui_board::assets::paths())
            .filter(|name| name.starts_with(path))
            .map(|name| SharedString::from(name.to_string()))
            .collect();
        names.extend(gpui_kit::assets::Assets.list(path)?);
        names.sort();
        names.dedup();
        Ok(names)
    }
}
