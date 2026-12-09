//! App themes, shared by every frontend: the preset palettes (`data/themes.json`) and the colors
//! a palette resolves to. The presets come from OpenChamber's built-in themes (MIT,
//! <https://github.com/openchamber/openchamber>), reduced to the colors KChess uses, with alpha
//! colors flattened over the theme's own background; names and palettes belong to their
//! original authors (see `THIRD_PARTY_NOTICES.md`).
//!
//! `colors` is what the GPUI app paints with, so a theme looks the same in every frontend. Colors a palette leaves out are mixed from
//! `bg`, `text` and `primary` as CSS `color-mix(in srgb, a p%, b)` would mix them.

use serde::Deserialize;
use serde_json::{Map, Value};
use std::sync::LazyLock;

use crate::decode::{Loose, object};

const THEMES_JSON: &str = include_str!("../data/themes.json");

static PRESETS: LazyLock<Value> = LazyLock::new(|| crate::embedded::parse("themes", THEMES_JSON));

/// The preset themes, in the order the picker lists them.
pub fn presets() -> &'static Value {
    &PRESETS
}

/// An sRGB color, each channel 0..=255.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub f64, pub f64, pub f64);

impl Rgb {
    /// `#rgb` or `#rrggbb`.
    pub(crate) fn parse(text: &str) -> Option<Rgb> {
        let hex = text.trim().strip_prefix('#')?;
        let digit = |i: usize, width: usize| -> Option<f64> {
            let part = hex.get(i..i + width)?;
            let value = u8::from_str_radix(part, 16).ok()?;
            Some(f64::from(if width == 1 { value * 17 } else { value }))
        };
        match hex.len() {
            3 => Some(Rgb(digit(0, 1)?, digit(1, 1)?, digit(2, 1)?)),
            6 => Some(Rgb(digit(0, 2)?, digit(2, 2)?, digit(4, 2)?)),
            _ => None,
        }
    }

    /// `color-mix(in srgb, self share%, other)`.
    pub(crate) fn mix(self, share: f64, other: Rgb) -> Rgb {
        let p = share / 100.0;
        let blend = |a: f64, b: f64| a * p + b * (1.0 - p);
        Rgb(
            blend(self.0, other.0),
            blend(self.1, other.1),
            blend(self.2, other.2),
        )
    }

    /// WCAG relative luminance, of the color as `hex` writes it.
    fn luminance(self) -> f64 {
        let linear = |value: f64| {
            let value = value.round().clamp(0.0, 255.0) / 255.0;
            if value <= 0.039_28 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.0) + 0.7152 * linear(self.1) + 0.0722 * linear(self.2)
    }

    /// WCAG contrast ratio with `other`, 1 to 21.
    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// This color, or the least mix of it toward `toward` that reaches `ratio` against `against`
    /// (`toward` itself when nothing short of it does).
    pub(crate) fn at_least(self, ratio: f64, toward: Rgb, against: Rgb) -> Rgb {
        (0..=100)
            .map(|share| toward.mix(f64::from(share), self))
            .find(|mixed| mixed.contrast(against) >= ratio)
            .unwrap_or(toward)
    }

    /// `#rrggbb`, each channel rounded to the nearest step.
    pub(crate) fn hex(self) -> String {
        let channel = |value: f64| value.round().clamp(0.0, 255.0) as u8;
        format!(
            "#{:02x}{:02x}{:02x}",
            channel(self.0),
            channel(self.1),
            channel(self.2)
        )
    }
}

/// The least contrast with the background muted text (`--ui-text-muted`) has.
pub(crate) const MUTED_CONTRAST: f64 = 7.0;
/// The least contrast with the background dimmed text (`--ui-text-dimmed`) has: WCAG AA.
pub(crate) const DIMMED_CONTRAST: f64 = 4.5;

pub(crate) const CONTROL_CONTRAST: f64 = 3.0;
pub(crate) const COLOR_TEXT_CONTRAST: f64 = 4.5;

const COLOR_TEXT: &[&str] = &[
    "--ui-primary",
    "--ui-success",
    "--ui-warning",
    "--ui-error",
    "--ui-info",
    "--ui-win",
    "--ui-loss",
];

fn legible(mut colors: Map<String, Value>) -> Map<String, Value> {
    let read = |colors: &Map<String, Value>, name: &str| {
        colors
            .get(name)
            .and_then(Value::as_str)
            .and_then(Rgb::parse)
    };
    let (Some(bg), Some(text)) = (read(&colors, "--ui-bg"), read(&colors, "--ui-text")) else {
        return colors;
    };
    let floors = COLOR_TEXT
        .iter()
        .map(|name| (*name, COLOR_TEXT_CONTRAST))
        .chain([("--ui-border-accented", CONTROL_CONTRAST)]);
    for (name, floor) in floors {
        if let Some(color) = read(&colors, name) {
            let lifted = color.at_least(floor, text, bg).hex();
            colors.insert(name.to_string(), Value::String(lifted));
        }
    }
    colors
}

/// The color names `colors` resolves, as the CSS variables they set.
pub const NAMES: &[&str] = &[
    "--ui-bg",
    "--ui-bg-muted",
    "--ui-bg-elevated",
    "--ui-bg-accented",
    "--ui-bg-inverted",
    "--ui-border",
    "--ui-border-muted",
    "--ui-border-accented",
    "--ui-border-inverted",
    "--ui-text",
    "--ui-text-highlighted",
    "--ui-text-toned",
    "--ui-text-muted",
    "--ui-text-dimmed",
    "--ui-text-inverted",
    "--ui-primary",
    "--ui-success",
    "--ui-warning",
    "--ui-error",
    "--ui-info",
    "--ui-win",
    "--ui-loss",
];

/// A palette's colors as given: each one a text when it is one, and missing otherwise.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Palette {
    bg: Loose<String>,
    text: Loose<String>,
    primary: Loose<String>,
    muted: Loose<String>,
    elevated: Loose<String>,
    accented: Loose<String>,
    border: Loose<String>,
    text_muted: Loose<String>,
    success: Loose<String>,
    warning: Loose<String>,
    error: Loose<String>,
    info: Loose<String>,
}

/// Every color a palette resolves to, by CSS variable name; `None` when `bg`, `text` or
/// `primary` is missing or a color is not `#rgb`/`#rrggbb`.
pub fn colors(palette: &Value, dark: bool) -> Option<Map<String, Value>> {
    let palette: Palette = object(palette)?;
    let color = |text: &str| Rgb::parse(text).map(Rgb::hex);
    let bg = Rgb::parse(palette.bg.0.as_deref()?)?;
    let text = Rgb::parse(palette.text.0.as_deref()?)?;
    // A given color is kept (written as `#rrggbb`); a missing one is mixed.
    let or_mix = |given: &Loose<String>, derived: Rgb| -> Option<String> {
        match &given.0 {
            Some(value) => color(value),
            None => Some(derived.hex()),
        }
    };
    let or_default = |given: &Loose<String>, light: &str, night: &str| -> Option<String> {
        color(
            given
                .0
                .as_deref()
                .unwrap_or(if dark { night } else { light }),
        )
    };
    let muted = or_mix(&palette.muted, bg.mix(95.0, text))?;
    let elevated = or_mix(&palette.elevated, bg.mix(91.0, text))?;
    let accented = or_mix(&palette.accented, bg.mix(84.0, text))?;
    let border = or_mix(&palette.border, bg.mix(82.0, text))?;
    // Secondary text stays legible whatever a palette gives: thin grey labels under these
    // ratios read as blurred on a 1x display.
    let text_muted_rgb = Rgb::parse(&or_mix(&palette.text_muted, text.mix(62.0, bg))?)?.at_least(
        MUTED_CONTRAST,
        text,
        bg,
    );
    let text_muted = text_muted_rgb.hex();
    let border_rgb = Rgb::parse(&border)?;
    let success = or_default(&palette.success, "#246b37", "#62b57a")?;
    let error = or_default(&palette.error, "#b4232c", "#e07979")?;
    let values = [
        bg.hex(),
        muted,
        elevated,
        accented,
        text.hex(),
        border,
        border_rgb.mix(55.0, bg).hex(),
        border_rgb.mix(65.0, text).hex(),
        text.hex(),
        text.hex(),
        text.hex(),
        text.mix(80.0, text_muted_rgb).hex(),
        text_muted,
        text_muted_rgb
            .mix(60.0, bg)
            .at_least(DIMMED_CONTRAST, text, bg)
            .hex(),
        bg.hex(),
        color(palette.primary.0.as_deref()?)?,
        success.clone(),
        or_default(&palette.warning, "#b8862b", "#e0b25c")?,
        error.clone(),
        or_default(&palette.info, "#2f7fd0", "#6cb6ff")?,
        success,
        error,
    ];
    Some(legible(
        NAMES
            .iter()
            .zip(values)
            .map(|(name, value)| ((*name).to_string(), Value::String(value)))
            .collect(),
    ))
}

/// The colors KChess ships with (the default theme, which has no palette): a graphite ramp warmed
/// a touch toward the board's wood, and the moss accent, as `#rrggbb`. The GPUI app paints with
/// these.
pub fn default_colors(dark: bool) -> Map<String, Value> {
    let values: [&str; 22] = if dark {
        [
            "#171615", "#1c1b1a", "#201f1d", "#2c2a28", "#f5f4f1", "#33312e", "#282725", "#45433f",
            "#f5f4f1", "#ecebe8", "#f5f4f1", "#c4c1bb", "#b0ada6", "#918e88", "#171615", "#91af6a",
            "#62b57a", "#e0b25c", "#e07979", "#6cb6ff", "#62b57a", "#e07979",
        ]
    } else {
        [
            "#fcfcfb", "#f7f6f4", "#f4f3f0", "#e9e7e3", "#1c1b19", "#e4e2dd", "#ecebe7", "#d3d0ca",
            "#1c1b19", "#1c1b19", "#141312", "#48453f", "#514e47", "#6a665d", "#ffffff", "#4b6231",
            "#246b37", "#805500", "#b4232c", "#1d5b91", "#246b37", "#d05f5f",
        ]
    };
    legible(
        NAMES
            .iter()
            .zip(values)
            .map(|(name, value)| ((*name).to_string(), Value::String(value.to_string())))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn colored_text_and_control_edges_are_legible_in_every_theme() {
        let presets: Vec<Value> = serde_json::from_value(presets().clone()).unwrap();
        let mut themes: Vec<(String, Map<String, Value>)> = vec![
            ("kchess light".into(), default_colors(false)),
            ("kchess dark".into(), default_colors(true)),
        ];
        for preset in &presets {
            for (mode, dark) in [("light", false), ("dark", true)] {
                if let Some(resolved) = colors(&preset[mode], dark) {
                    themes.push((format!("{} {mode}", preset["id"]), resolved));
                }
            }
        }
        assert!(themes.len() > 40, "{}", themes.len());
        for (name, theme) in &themes {
            let color = |key: &str| Rgb::parse(theme[key].as_str().unwrap()).unwrap();
            let bg = color("--ui-bg");
            let text = color("--ui-text").contrast(bg);
            for key in COLOR_TEXT {
                let ratio = color(key).contrast(bg);
                assert!(
                    ratio >= COLOR_TEXT_CONTRAST.min(text),
                    "{name}: {key} is {ratio:.2}:1"
                );
                let label = color("--ui-text-inverted").contrast(color("--ui-primary"));
                assert!(
                    label >= COLOR_TEXT_CONTRAST.min(text),
                    "{name}: a primary button's label is {label:.2}:1"
                );
            }
            let edge = color("--ui-border-accented").contrast(bg);
            assert!(
                edge >= CONTROL_CONTRAST.min(text),
                "{name}: a control's edge is {edge:.2}:1"
            );
        }
        let mono_light = colors(
            &json!({ "bg": "#ffffff", "text": "#000000", "primary": "#ff8800", "warning": "#ffdd00" }),
            false,
        )
        .unwrap();
        assert_ne!(mono_light["--ui-primary"], "#ff8800");
        assert_ne!(mono_light["--ui-warning"], "#ffdd00");
    }

    /// The reader the record replaced, picking each color from the `Value`: the oracle that
    /// the record reads every palette as it did.
    mod by_value {}
}
