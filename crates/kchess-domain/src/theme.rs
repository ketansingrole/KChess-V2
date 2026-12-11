use serde::Deserialize;
use serde_json::{Map, Value};
use std::sync::LazyLock;

use crate::decode::{Loose, object};

const THEMES_JSON: &str = include_str!("../data/themes.json");

static PRESETS: LazyLock<Value> = LazyLock::new(|| crate::embedded::parse("themes", THEMES_JSON));

pub fn presets() -> &'static Value {
    &PRESETS
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(pub f64, pub f64, pub f64);

impl Rgb {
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

    pub(crate) fn mix(self, share: f64, other: Rgb) -> Rgb {
        let p = share / 100.0;
        let blend = |a: f64, b: f64| a * p + b * (1.0 - p);
        Rgb(
            blend(self.0, other.0),
            blend(self.1, other.1),
            blend(self.2, other.2),
        )
    }

    fn wcag_relative_luminance(self) -> f64 {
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

    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (
            self.wcag_relative_luminance(),
            other.wcag_relative_luminance(),
        );
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    pub(crate) fn at_least(self, ratio: f64, toward: Rgb, against: Rgb) -> Rgb {
        (0..=100)
            .map(|share| toward.mix(f64::from(share), self))
            .find(|mixed| mixed.contrast(against) >= ratio)
            .unwrap_or(toward)
    }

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

pub(crate) const MUTED_CONTRAST: f64 = 7.0;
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

pub fn colors(palette: &Value, dark: bool) -> Option<Map<String, Value>> {
    let palette: Palette = object(palette)?;
    let color = |text: &str| Rgb::parse(text).map(Rgb::hex);
    let bg = Rgb::parse(palette.bg.0.as_deref()?)?;
    let text = Rgb::parse(palette.text.0.as_deref()?)?;
    let given_or_mixed = |given: &Loose<String>, derived: Rgb| -> Option<String> {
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
    let muted = given_or_mixed(&palette.muted, bg.mix(95.0, text))?;
    let elevated = given_or_mixed(&palette.elevated, bg.mix(91.0, text))?;
    let accented = given_or_mixed(&palette.accented, bg.mix(84.0, text))?;
    let border = given_or_mixed(&palette.border, bg.mix(82.0, text))?;
    let text_muted_given = given_or_mixed(&palette.text_muted, text.mix(62.0, bg))?;
    let text_muted_rgb = Rgb::parse(&text_muted_given)?.at_least(MUTED_CONTRAST, text, bg);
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
}
