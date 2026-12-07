//! Practice → Lessons: the courses on how the pieces move, the rules of the game and tactics,
//! each opened as a lesson (`lesson`). They are the shared data the Rust rules check
//! (`data/lessons.json`), listed as Endgames lists its courses (`courses`); finished chapters are
//! `lesson` runs the core keeps.

use gpui_kit::*;
use kchess_contracts::types::RunKind;
use kchess_domain::training::lessons::LESSON_GROUPS;
use kchess_ui_app::runs::Records;
use kchess_ui_nav::play_layout::Measured;

use super::courses::{self, Course, TrainerEvent};
use super::lesson::Lesson;
use crate::theme::Palette;

/// The view that lists the courses.
const COURSES: &str = "courses";

/// The course `id` of this tab.
fn course(id: &str) -> Option<&'static Course> {
    courses::in_groups(&LESSON_GROUPS)
        .into_iter()
        .find(|course| course.id == id)
}

pub(crate) struct Lessons {
    records: Records,
    lesson: Option<Entity<Lesson>>,
    area: Measured,
    child_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl Lessons {
    pub(crate) fn new(cx: &mut Context<Self>) -> Lessons {
        let mut lessons = Lessons {
            records: Records::default(),
            lesson: None,
            area: Measured::default(),
            child_subscription: None,
            // The course open is a view preference: chosen here, from Quick Pick or from
            // another window.
            _subscriptions: vec![cx.observe_global::<crate::prefs::Preferences>(|_, cx| {
                kchess_ui::with_window(cx, Self::make_view);
            })],
        };
        lessons.load(cx);
        kchess_ui::with_window(cx, Self::make_view);
        lessons
    }

    /// The finished chapters.
    fn load(&mut self, cx: &mut Context<Self>) {
        self.records.load(
            RunKind::Lesson,
            "lessons",
            |this: &mut Self| &mut this.records,
            cx,
        );
    }

    fn view(cx: &App) -> String {
        crate::prefs::get(cx)
            .lesson_view
            .clone()
            .unwrap_or_else(|| COURSES.into())
    }

    fn open(view: &str, cx: &mut App) {
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::LessonView(Some(view.to_string())),
        );
    }

    /// The lesson, while it is on screen.
    pub(crate) fn shown_lesson(&self, cx: &App) -> Option<Entity<Lesson>> {
        let view = Self::view(cx);
        self.lesson
            .clone()
            .filter(|lesson| lesson.read(cx).course_id() == view)
    }

    /// Make the lesson of the course chosen, as it is chosen.
    fn make_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(course) = course(&Self::view(cx)) else {
            return;
        };
        let current = self
            .lesson
            .as_ref()
            .is_some_and(|lesson| lesson.read(cx).course_id() == course.id);
        if !current {
            let summary = self.records.summary().cloned();
            let lesson = cx.new(|cx| Lesson::new(course.clone(), summary, window, cx));
            self.child_subscription = Some(cx.subscribe(&lesson, Self::on_event));
            self.lesson = Some(lesson);
        }
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        Self::open(COURSES, cx);
        self.lesson = None;
        self.child_subscription = None;
        self.load(cx);
        cx.notify();
    }

    fn on_event(&mut self, _: Entity<Lesson>, event: &TrainerEvent, cx: &mut Context<Self>) {
        match event {
            TrainerEvent::Back => self.back(cx),
            TrainerEvent::Saved(summary) => {
                self.records.adopt(summary.clone());
                cx.notify();
            }
        }
    }
}

impl Render for Lessons {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(lesson) = self.shown_lesson(cx) {
            return div().size_full().child(lesson).into_any_element();
        }
        let palette = *cx.global::<Palette>();
        courses::page("lesson-courses", &self.area, window, cx, |columns| {
            courses::course_groups(
                &LESSON_GROUPS,
                self.records.summary(),
                columns,
                Self::open,
                &palette,
            )
        })
    }
}
