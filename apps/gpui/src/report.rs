use std::path::PathBuf;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_ui::space;
use kchess_ui::theme::font;

use crate::theme::Palette;

pub(crate) use kchess_ui_nav::page::ReportProblem;

pub(crate) fn init(cx: &mut App) {
    cx.on_action(|_: &ReportProblem, cx| {
        cx.defer(|cx| {
            if let Some(window) = cx.active_window() {
                window.update(cx, |_, window, cx| open(window, cx)).ok();
            }
        })
    });
}

pub(crate) struct Report {
    problem: Entity<TextareaState>,
    saving: bool,
    saved: Option<PathBuf>,
    error: Option<SharedString>,
}

pub(crate) fn open(window: &mut Window, cx: &mut App) {
    let problem = cx.new(|cx| {
        TextareaState::new(window, cx)
            .rows(6)
            .placeholder("What happened, and what did you expect?")
    });
    let focus = problem.read(cx).focus_handle(cx);
    let report = cx.new(|_| Report {
        problem,
        saving: false,
        saved: None,
        error: None,
    });
    crate::widgets::open_dialog(window, cx, move |dialog, _, cx| {
        let palette = *cx.global::<Palette>();
        let state = report.read(cx);
        let primary = match &state.saved {
            None => Button::new("report-save")
                .primary()
                .icon(crate::assets::icon("file-text"))
                .label("Save report…")
                .loading(state.saving)
                .on_click({
                    let report = report.clone();
                    move |_, _, cx| report.update(cx, |report, cx| report.save(cx))
                }),
            Some(_) => Button::new("report-open-issue")
                .primary()
                .icon(crate::assets::icon("external-link"))
                .label("Open the issue page")
                .on_click({
                    let report = report.clone();
                    move |_, _, cx| {
                        let address = issue_address(&report.read(cx).problem_text(cx));
                        cx.open_url(&address)
                    }
                }),
        };
        let error = state.error.clone().map(|error| ("report-error", error));
        dialog
            .title("Report a Problem")
            .w(px(520.))
            .child(report.clone())
            .footer(crate::widgets::dialog_footer(
                error,
                None,
                [
                    Button::new("report-cancel")
                        .label(if state.saved.is_some() {
                            "Done"
                        } else {
                            "Cancel"
                        })
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    primary.into_any_element(),
                ],
                &palette,
            ))
    });
    window.focus(&focus, cx);
}

impl Report {
    fn problem_text(&self, cx: &App) -> String {
        self.problem.read(cx).value().trim().to_string()
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.saving = true;
        self.error = None;
        let version = crate::updates::current_version();
        let problem = self.problem_text(cx);
        let composing =
            cx.background_spawn(async move { crate::log::diagnostics(&version, Some(&problem)) });
        let chosen = crate::export::choose_new_path(&crate::log::diagnostics_file_name(), cx);
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let saved = match chosen.await {
                Some(Ok(path)) => {
                    let text = composing.await;
                    Some(crate::export::write_file(&executor, path, text.into_bytes()).await)
                }
                other => other,
            };
            this.update(cx, |this, cx| {
                this.saving = false;
                match saved {
                    Some(Ok(path)) => this.saved = Some(path),
                    Some(Err(cause)) => {
                        crate::log::write(
                            Level::Warn,
                            "report",
                            &format!("Saving the report failed: {cause}"),
                        );
                        this.error = Some(cause.into());
                    }
                    None => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

impl Render for Report {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let attached = format!(
            "KChess {} on {} ({}), and its recent log. Tokens, passwords and email addresses are \
             removed.",
            crate::updates::current_version(),
            platform_name(),
            std::env::consts::ARCH
        );
        v_flex()
            .id("report")
            .test_support()
            .gap(space::M)
            .child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child("Say what you were doing when it went wrong. KChess saves this with what it knows about itself, for you to attach to your report."),
            )
            .child(Textarea::new(&self.problem).aria_label("What happened"))
            .child(
                v_flex()
                    .gap(space::XXS)
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .child(div().text_color(palette.text).child("Attached"))
                    .child(attached),
            )
            .children(self.saved.as_ref().map(|path| {
                div()
                    .id("report-saved")
                    .test_support()
                    .text_size(font::BODY)
                    .text_color(palette.success)
                    .child(format!(
                        "Saved {}. Attach it to a new issue on the issue page.",
                        path.file_name()
                            .map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
                    ))
            }))
    }
}

fn platform_name() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

fn issue_address(problem: &str) -> String {
    let title = problem
        .lines()
        .next()
        .map(|line| line.chars().take(80).collect::<String>())
        .filter(|line| !line.is_empty())
        .unwrap_or_else(|| "A problem in KChess".to_string());
    let body = format!(
        "{}\n\nKChess {} on {} ({})\n\nThe diagnostics file saved by Report a Problem is attached.",
        kchess_host::redact(problem),
        crate::updates::current_version(),
        platform_name(),
        std::env::consts::ARCH
    );
    format!(
        "{}/new?title={}&body={}",
        kchess_delta::ISSUES,
        percent_encoded(&kchess_host::redact(&title)),
        percent_encoded(&body)
    )
}

fn percent_encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{issue_address, percent_encoded};

    #[test]
    fn text_is_percent_encoded_for_an_address() {
        assert_eq!(percent_encoded("a b&c=d/é"), "a%20b%26c%3Dd%2F%C3%A9");
        assert_eq!(percent_encoded("Fine-text_1.0~"), "Fine-text_1.0~");
    }

    #[test]
    fn the_issue_page_is_prefilled_with_the_problem_and_the_version() {
        let address = issue_address("The board froze\nafter a premove");
        assert!(address.starts_with(kchess_delta::ISSUES), "{address}");
        assert!(
            address.contains("/new?title=The%20board%20froze&body="),
            "{address}"
        );
        assert!(address.contains("after%20a%20premove"), "{address}");
        assert!(address.contains("KChess%20"), "{address}");
        let empty = issue_address("");
        assert!(empty.contains("title=A%20problem%20in%20KChess"), "{empty}");
    }
}
