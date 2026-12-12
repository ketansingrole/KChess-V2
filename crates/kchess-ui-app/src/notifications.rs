use gpui_kit::{App, Context, Entity, Global, SharedString, Window};
use kchess_contracts::calls;
use kchess_contracts::check::NotificationId;
use kchess_contracts::types::{
    NotificationEntry, NotificationInput, NotificationInputFields, NotificationKind,
    NotificationLink,
};
use kchess_ui::notice::{Notice, PushNotice as _};

use crate::live::Live;

#[derive(Clone, Debug, PartialEq)]
pub struct Announcement {
    pub kind: NotificationKind,
    pub title: String,
    pub body: String,
    pub link: NotificationLink,
    pub key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    InApp,
    System,
    Disabled,
    CategoryOff,
    WindowState,
    Redundant,
}

type Announcer = fn(Announcement, &mut App) -> Outcome;

struct AnnouncerGlobal(Announcer);

impl Global for AnnouncerGlobal {}

pub fn set_announcer(announcer: Announcer, cx: &mut App) {
    cx.set_global(AnnouncerGlobal(announcer));
}

pub fn announce(announcement: Announcement, cx: &mut App) -> Outcome {
    match cx.try_global::<AnnouncerGlobal>() {
        Some(AnnouncerGlobal(announcer)) => announcer(announcement, cx),
        None => {
            record(input(announcement, false), cx);
            Outcome::Disabled
        }
    }
}

pub fn input(announcement: Announcement, read: bool) -> NotificationInputFields {
    NotificationInputFields {
        title: announcement.title,
        body: announcement.body,
        link: announcement.link,
        read,
        key: announcement.key,
    }
}

pub(crate) type NotificationCentre = Live<calls::Notifications>;

const LOG_AREA: &str = "notifications";

impl Live<calls::Notifications> {
    pub fn entries(&self) -> &[NotificationEntry] {
        self.value().map_or(&[], Vec::as_slice)
    }

    pub fn unread(&self) -> usize {
        self.entries().iter().filter(|entry| !entry.read).count()
    }

    pub(crate) fn record(&mut self, input: NotificationInputFields, cx: &mut Context<Self>) {
        let call = calls::build(|| {
            Ok(calls::RecordNotification {
                entry: NotificationInput::new(input)?,
            })
        });
        self.send(call, |_| {}, cx).detach();
    }

    pub(crate) fn mark_read(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let unread =
            |entry: &NotificationEntry| !entry.read && id.as_ref().is_none_or(|id| &entry.id == id);
        if !self.entries().iter().any(unread) {
            return;
        }
        let call = id
            .clone()
            .map(NotificationId::new)
            .transpose()
            .map(|id| calls::MarkNotificationsRead { id });
        self.send(
            call,
            |entries| {
                for entry in entries.iter_mut().filter(|entry| unread(entry)) {
                    entry.read = true;
                }
            },
            cx,
        )
        .detach();
    }

    pub(crate) fn clear(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let removed = |entry: &NotificationEntry| id.as_ref().is_none_or(|id| &entry.id == id);
        if !self.entries().iter().any(removed) {
            return;
        }
        let call = id
            .clone()
            .map(NotificationId::new)
            .transpose()
            .map(|id| calls::ClearNotifications { id });
        self.send(call, |entries| entries.retain(|entry| !removed(entry)), cx)
            .detach();
    }
}

#[derive(Clone)]
struct CentreHandle(Entity<NotificationCentre>);

impl Global for CentreHandle {}

pub fn init(cx: &mut App) {
    let centre = Live::new(calls::Notifications {}, LOG_AREA, cx);
    cx.set_global(CentreHandle(centre));
}

pub fn handle(cx: &mut App) -> Entity<NotificationCentre> {
    if let Some(CentreHandle(centre)) = cx.try_global::<CentreHandle>() {
        return centre.clone();
    }
    let centre = Live::with_source(
        calls::Notifications {},
        LOG_AREA,
        |_, _| Box::pin(std::future::ready(Ok(Vec::new()))),
        cx,
    );
    cx.set_global(CentreHandle(centre.clone()));
    centre
}

pub(crate) fn try_handle(cx: &App) -> Option<Entity<NotificationCentre>> {
    cx.try_global::<CentreHandle>()
        .map(|handle| handle.0.clone())
}

pub fn unread(cx: &App) -> usize {
    try_handle(cx).map_or(0, |centre| centre.read(cx).unread())
}

pub fn record(input: NotificationInputFields, cx: &mut App) {
    handle(cx).update(cx, |centre, cx| centre.record(input, cx));
}

pub fn error(
    title: Option<&str>,
    message: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let message: SharedString = message.into();
    let mut notice = Notice::error(message.clone()).autohide(false);
    if let Some(title) = title {
        notice = notice.title(title.to_string());
    }
    window.push_notice(notice, cx);
    record(error_input(title, &message), cx);
}

pub fn error_input(title: Option<&str>, message: &str) -> NotificationInputFields {
    let (title, body) = match title {
        Some(title) => (title.to_string(), message.to_string()),
        None => (message.to_string(), String::new()),
    };
    NotificationInputFields {
        title,
        body,
        link: NotificationLink::None,
        read: true,
        key: None,
    }
}

pub fn mark_read(id: Option<String>, cx: &mut App) {
    handle(cx).update(cx, |centre, cx| centre.mark_read(id, cx));
}

pub fn clear(id: Option<String>, cx: &mut App) {
    handle(cx).update(cx, |centre, cx| centre.clear(id, cx));
}

#[cfg(test)]
mod tests {
    use super::error_input;

    #[test]
    fn an_error_is_kept_with_its_title_and_cause() {
        let kept = error_input(Some("Could not export the game"), "The disk is full.");
        assert_eq!(
            (kept.title.as_str(), kept.body.as_str(), kept.read),
            ("Could not export the game", "The disk is full.", true)
        );
        let kept = error_input(None, "Could not copy the PGN");
        assert_eq!(
            (kept.title.as_str(), kept.body.as_str()),
            ("Could not copy the PGN", "")
        );
    }
}
