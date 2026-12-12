//! A custom theme file, checked as the core reads it from the profile's `themes` folder.

use serde::{Deserialize, Serialize};

use kchess_domain::js;
use kchess_domain::misc::patterns;

use super::*;
use crate::types::{AppTheme, ThemePalette};

const HEX: crate::said::Said = crate::said::CHECK_COLOURS_MUST_BE_HEX_LIKE_1A2B3C;
const NAME: crate::said::Said = crate::said::CHECK_A_THEME_NEEDS_A_NAME;

/// The file as read: every field checked for its own message.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentTheme {
    id: String,
    name: String,
    light: Option<SentPalette>,
    dark: Option<SentPalette>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object", rename_all = "camelCase")]
struct SentPalette {
    bg: String,
    text: String,
    primary: String,
    muted: Option<String>,
    elevated: Option<String>,
    accented: Option<String>,
    border: Option<String>,
    text_muted: Option<String>,
    success: Option<String>,
    warning: Option<String>,
    error: Option<String>,
    info: Option<String>,
}

impl SentPalette {
    /// The palette, every color hex.
    fn checked(self) -> Result<ThemePalette, Refusal> {
        let optional = [
            &self.muted,
            &self.elevated,
            &self.accented,
            &self.border,
            &self.text_muted,
            &self.success,
            &self.warning,
            &self.error,
            &self.info,
        ];
        [&self.bg, &self.text, &self.primary]
            .into_iter()
            .chain(optional.into_iter().flatten())
            .try_for_each(|color| matches(color, patterns::hex_color, Some(HEX), "", ""))?;
        Ok(ThemePalette {
            bg: self.bg,
            text: self.text,
            primary: self.primary,
            muted: self.muted,
            elevated: self.elevated,
            accented: self.accented,
            border: self.border,
            text_muted: self.text_muted,
            success: self.success,
            warning: self.warning,
            error: self.error,
            info: self.info,
        })
    }
}

/// A theme file: an id, a name (trimmed) and at least one palette of hex colors.
impl TryFrom<Value> for ThemeFile {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: SentTheme = decode(value, |keys| match keys {
            [] => Some(crate::said::CHECK_A_THEME_FILE_MUST_BE_A_JSON_OBJECT),
            ["id"] => Some(crate::said::CHECK_A_THEME_NEEDS_AN_ID),
            ["name"] => Some(NAME),
            ["light" | "dark", _] => Some(HEX),
            _ => None,
        })?;
        let id = Some(crate::said::CHECK_THE_ID_MUST_BE_1_32_CHARACTERS_A);
        matches(&sent.id, patterns::theme_id, id, "", "")?;
        let name = js::trim(&sent.name).to_owned();
        min_chars(&name, 1, Some(NAME), "")?;
        max_chars(&name, 40, Some(crate::said::CHECK_THE_NAME_IS_TOO_LONG), "")?;
        let light = sent.light.map(SentPalette::checked).transpose()?;
        let dark = sent.dark.map(SentPalette::checked).transpose()?;
        let palette = Some(crate::said::CHECK_ADD_A_DARK_OR_LIGHT_PALETTE);
        ensure(light.is_some() || dark.is_some(), palette, "", String::new)?;
        Ok(ThemeFile(AppTheme {
            id: sent.id,
            name,
            light,
            dark,
            custom: None,
        }))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct ThemeFile(AppTheme);

impl ThemeFile {
    pub fn into_theme(self) -> AppTheme {
        self.0
    }
}

parsed!(ThemeFile);
