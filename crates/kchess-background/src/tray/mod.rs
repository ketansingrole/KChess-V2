use std::sync::Arc;

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(
    not(any(target_os = "macos", windows, target_os = "linux")),
    path = "none.rs"
)]
mod platform;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Action {
        id: u32,
        label: String,
        enabled: bool,
        checked: Option<bool>,
    },
    Submenu {
        label: String,
        items: Vec<Item>,
    },
    Separator,
}

impl Item {
    pub fn action(id: u32, label: impl Into<String>) -> Item {
        Item::Action {
            id,
            label: label.into(),
            enabled: true,
            checked: None,
        }
    }

    pub fn check(id: u32, label: impl Into<String>, on: bool) -> Item {
        Item::Action {
            id,
            label: label.into(),
            enabled: true,
            checked: Some(on),
        }
    }

    pub fn note(label: impl Into<String>) -> Item {
        Item::Action {
            id: 0,
            label: label.into(),
            enabled: false,
            checked: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Open,
    Chose(u32),
}

pub type Events = Arc<dyn Fn(Event) + Send + Sync>;

pub struct Icon {
    pub template_png: &'static [u8],
    pub color_png: &'static [u8],
}

pub struct Tray(platform::Tray);

impl Tray {
    pub fn new(
        tooltip: &str,
        icon: &Icon,
        menu: Vec<Item>,
        events: Events,
    ) -> Result<Tray, String> {
        platform::Tray::new(tooltip, icon, menu, events).map(Tray)
    }

    pub fn set_menu(&mut self, menu: Vec<Item>) {
        self.0.set_menu(menu);
    }
}

pub const SUPPORTED: bool = cfg!(any(target_os = "macos", windows, target_os = "linux"));

pub fn ids(menu: &[Item]) -> Vec<u32> {
    let mut found = Vec::new();
    for item in menu {
        match item {
            Item::Action {
                id, enabled: true, ..
            } => found.push(*id),
            Item::Submenu { items, .. } => found.extend(ids(items)),
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_entries_that_can_be_picked_report_an_id() {
        let menu = vec![
            Item::action(1, "Open KChess"),
            Item::Separator,
            Item::note("Nothing waiting"),
            Item::Submenu {
                label: "Challenge".into(),
                items: vec![Item::action(7, "Accept"), Item::action(8, "Decline")],
            },
            Item::check(3, "Do not disturb", true),
        ];
        assert_eq!(ids(&menu), [1, 7, 8, 3]);
    }
}
