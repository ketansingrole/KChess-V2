use std::rc::Rc;

use gpui_kit::component::button::Button;
use gpui_kit::component::notification::{Notification, NotificationType};
use gpui_kit::{App, Global, SharedString, Window};

pub struct Notice {
    note: Notification,
    title: Option<SharedString>,
    message: Option<SharedString>,
}

impl Notice {
    pub fn new() -> Notice {
        Notice {
            note: Notification::new(),
            title: None,
            message: None,
        }
    }

    fn typed(kind: NotificationType, message: impl Into<SharedString>) -> Notice {
        let message = message.into();
        Notice {
            note: Notification::new().message(message.clone()).with_type(kind),
            title: None,
            message: Some(message),
        }
    }

    pub fn info(message: impl Into<SharedString>) -> Notice {
        Notice::typed(NotificationType::Info, message)
    }

    pub fn success(message: impl Into<SharedString>) -> Notice {
        Notice::typed(NotificationType::Success, message)
    }

    pub fn warning(message: impl Into<SharedString>) -> Notice {
        Notice::typed(NotificationType::Warning, message)
    }

    pub fn error(message: impl Into<SharedString>) -> Notice {
        Notice::typed(NotificationType::Error, message)
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Notice {
        let title = title.into();
        self.note = self.note.title(title.clone());
        self.title = Some(title);
        self
    }

    pub fn message(mut self, message: impl Into<SharedString>) -> Notice {
        let message = message.into();
        self.note = self.note.message(message.clone());
        self.message = Some(message);
        self
    }

    pub fn autohide(mut self, autohide: bool) -> Notice {
        self.note = self.note.autohide(autohide);
        self
    }

    pub fn id<T: Sized + 'static>(mut self) -> Notice {
        self.note = self.note.id::<T>();
        self
    }

    pub fn map(mut self, build: impl FnOnce(Notification) -> Notification) -> Notice {
        self.note = build(self.note);
        self
    }

    pub fn action(
        self,
        id: &'static str,
        label: &'static str,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Notice {
        let run = Rc::new(run);
        self.map(|note| {
            note.action(move |_, _, cx| {
                let (run, note) = (run.clone(), cx.entity().downgrade());
                Button::new(id).label(label).on_click(move |_, window, cx| {
                    run(window, cx);
                    note.update(cx, |note, cx| note.dismiss(window, cx)).ok();
                })
            })
        })
    }

    pub fn said(&self) -> SharedString {
        match (&self.title, &self.message) {
            (Some(title), Some(message)) => format!("{title}. {message}").into(),
            (Some(only), None) | (None, Some(only)) => only.clone(),
            (None, None) => SharedString::default(),
        }
    }
}

impl Default for Notice {
    fn default() -> Notice {
        Notice::new()
    }
}

impl From<&str> for Notice {
    fn from(message: &str) -> Notice {
        Notice::new().message(SharedString::from(message.to_string()))
    }
}

impl From<String> for Notice {
    fn from(message: String) -> Notice {
        Notice::new().message(message)
    }
}

impl From<crate::text::Message> for Notice {
    fn from(message: crate::text::Message) -> Notice {
        Notice::new().message(message.text())
    }
}

impl From<SharedString> for Notice {
    fn from(message: SharedString) -> Notice {
        Notice::new().message(message)
    }
}

impl<T: Into<SharedString>> From<(NotificationType, T)> for Notice {
    fn from((kind, message): (NotificationType, T)) -> Notice {
        Notice::typed(kind, message)
    }
}

#[derive(Default)]
struct Spoken {
    text: SharedString,
    count: u64,
}

impl Global for Spoken {}

pub fn spoken(cx: &App) -> SharedString {
    cx.try_global::<Spoken>()
        .map(|spoken| {
            if spoken.count % 2 == 0 {
                spoken.text.clone()
            } else {
                format!("{}\u{200b}", spoken.text).into()
            }
        })
        .unwrap_or_default()
}

pub trait PushNotice {
    fn push_notice(&mut self, notice: impl Into<Notice>, cx: &mut App);
}

impl PushNotice for Window {
    fn push_notice(&mut self, notice: impl Into<Notice>, cx: &mut App) {
        use gpui_kit::component::WindowExt as _;
        let notice = notice.into();
        let said = notice.said();
        if !said.is_empty() {
            let spoken = cx.default_global::<Spoken>();
            spoken.text = said;
            spoken.count += 1;
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "the one place a toast is shown, which speaks it too"
        )]
        self.push_notification(notice.note, cx);
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_says_its_title_then_its_message() {
        assert_eq!(Notice::from("FEN copied").said(), "FEN copied");
        assert_eq!(
            Notice::error("That game could not be read")
                .title("Could not open the game")
                .said(),
            "Could not open the game. That game could not be read"
        );
        assert_eq!(Notice::new().title("Moves deleted").said(), "Moves deleted");
        assert_eq!(
            Notice::from((NotificationType::Success, "Saved")).said(),
            "Saved"
        );
    }

    struct Blank;

    impl gpui_kit::Render for Blank {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    #[gpui_kit::test]
    fn every_notice_changes_the_spoken_text(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.update(gpui_kit::init);
        let window = cx
            .add_window(|window, cx| gpui_kit::component::Root::new(cx.new(|_| Blank), window, cx));
        let mut heard = Vec::new();
        for _ in 0..2 {
            cx.update_window(window.into(), |_, window, cx| {
                window.push_notice("FEN copied", cx);
                heard.push(spoken(cx));
            })
            .unwrap();
        }
        assert!(
            heard
                .iter()
                .all(|text| text.trim_end_matches('\u{200b}') == "FEN copied")
        );
        assert_ne!(heard[0], heard[1]);
    }
}
