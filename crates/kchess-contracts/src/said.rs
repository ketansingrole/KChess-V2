use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use serde::{Deserialize, Serialize};

mod words;

pub use words::*;

pub const ENGLISH: &str = include_str!("said/en-GB.ftl");
pub const GERMAN: &str = include_str!("said/de.ftl");
pub const ARABIC: &str = include_str!("said/ar.ftl");

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Said {
    pub id: Cow<'static, str>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<Cow<'static, str>, Arg>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Arg {
    Number(f64),
    Text(String),
    Said(Box<Said>),
}

impl Said {
    pub const fn of(id: &'static str) -> Said {
        Said {
            id: Cow::Borrowed(id),
            args: BTreeMap::new(),
        }
    }

    pub fn data(text: impl Into<String>) -> Said {
        Said::of(DATA_ID).with("text", Arg::Text(text.into()))
    }

    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<Arg>) -> Said {
        self.args.insert(Cow::Borrowed(name), value.into());
        self
    }

    pub fn is_data(&self) -> bool {
        self.id == DATA_ID
    }

    pub fn english(&self) -> String {
        let bundle = english_bundle();
        let Some(pattern) = bundle
            .get_message(&self.id)
            .and_then(|message| message.value())
        else {
            return self.data_text().unwrap_or(&self.id).to_string();
        };
        let args = self.fluent_args(&|said| said.english());
        let mut errors = Vec::new();
        bundle
            .format_pattern(pattern, Some(&args), &mut errors)
            .into_owned()
    }

    pub fn fluent_args(&self, nested: &dyn Fn(&Said) -> String) -> FluentArgs<'static> {
        let mut args = FluentArgs::with_capacity(self.args.len());
        for (name, value) in &self.args {
            let value = match value {
                Arg::Number(number) => FluentValue::from(*number),
                Arg::Text(text) => FluentValue::from(text.clone()),
                Arg::Said(said) => FluentValue::from(nested(said)),
            };
            args.set(name.clone(), value);
        }
        args
    }

    fn data_text(&self) -> Option<&str> {
        match self.args.get("text") {
            Some(Arg::Text(text)) if self.is_data() => Some(text),
            _ => None,
        }
    }
}

const DATA_ID: &str = "said-data";

fn english_bundle() -> &'static FluentBundle<FluentResource> {
    static BUNDLE: OnceLock<FluentBundle<FluentResource>> = OnceLock::new();
    BUNDLE.get_or_init(|| {
        let mut bundle = FluentBundle::new_concurrent(vec![
            "en-GB"
                .parse::<unic_langid::LanguageIdentifier>()
                .unwrap_or_default(),
        ]);
        bundle.set_use_isolating(false);
        let resource =
            FluentResource::try_new(ENGLISH.to_string()).unwrap_or_else(|(readable, _)| readable);
        bundle.add_resource_overriding(resource);
        bundle
    })
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.english())
    }
}

impl From<Said> for Arg {
    fn from(said: Said) -> Arg {
        Arg::Said(Box::new(said))
    }
}

impl From<&Said> for Arg {
    fn from(said: &Said) -> Arg {
        Arg::Said(Box::new(said.clone()))
    }
}

impl From<String> for Arg {
    fn from(text: String) -> Arg {
        Arg::Text(text)
    }
}

impl From<&String> for Arg {
    fn from(text: &String) -> Arg {
        Arg::Text(text.clone())
    }
}

impl From<&str> for Arg {
    fn from(text: &str) -> Arg {
        Arg::Text(text.to_string())
    }
}

impl From<Cow<'_, str>> for Arg {
    fn from(text: Cow<'_, str>) -> Arg {
        Arg::Text(text.into_owned())
    }
}

impl From<f64> for Arg {
    fn from(number: f64) -> Arg {
        Arg::Number(number)
    }
}

macro_rules! numbers {
    ($($number:ty),*) => {
        $(impl From<$number> for Arg {
            #[allow(clippy::cast_precision_loss, clippy::cast_lossless)]
            fn from(number: $number) -> Arg {
                Arg::Number(number as f64)
            }
        })*
    };
}

numbers!(u8, u16, u32, u64, usize, i8, i16, i32, i64, isize, f32);

macro_rules! said {
    ($(const $name:ident = $id:literal;)* $(fn $function:ident($($arg:ident),+) = $fid:literal;)*) => {
        $(pub const $name: crate::said::Said = crate::said::Said::of($id);)*
        $(pub fn $function($($arg: impl Into<crate::said::Arg>),+) -> crate::said::Said {
            crate::said::Said::of($fid)$(.with(stringify!($arg), $arg))+
        })*
        pub const MESSAGES: &[(&str, &[&str])] = &[("said-data", &["text"]), $(($id, &[]),)* $(($fid, &[$(stringify!($arg)),+])),*];
    };
}

pub(crate) use said;

pub fn listed(items: impl IntoIterator<Item = Said>) -> Said {
    let mut items: Vec<Said> = items.into_iter().collect();
    let Some(mut said) = items.pop() else {
        return Said::data(String::new());
    };
    while let Some(before) = items.pop() {
        said = both(before, said);
    }
    said
}
