//! The Friends page's import: the players the connected accounts follow on Lichess, to add.

use super::*;

/// The players the connected accounts follow on Lichess, to add.
pub(crate) struct ImportDialog {
    /// The scroll of the list inside it, kept to the list (`widgets::nested_scroll`).
    list_scroll: widgets::NestedScroll,
    report: Option<FollowingReport>,
    loading: Loading,
    selected: HashSet<String>,
    show_removed: bool,
    filter: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl ImportDialog {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> ImportDialog {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter by name"));
        let subscriptions = vec![cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })];
        let mut dialog = ImportDialog {
            list_scroll: widgets::NestedScroll::new(),
            report: None,
            loading: Loading::default(),
            selected: HashSet::new(),
            show_removed: false,
            filter,
            _subscriptions: subscriptions,
        };
        dialog.load(cx);
        dialog
    }

    /// Ask Lichess afresh each time.
    fn load(&mut self, cx: &mut Context<Self>) {
        let following = cx.global::<AppCore>().request(calls::Following {});
        self.loading.load(
            cx,
            "friends",
            |this: &mut Self| &mut this.loading,
            following,
            |this, answer, _| {
                if let Ok(report) = answer {
                    this.report = Some(report);
                }
            },
        );
        cx.notify();
    }

    /// Why Lichess could not say who the accounts follow, as the dialog shows it.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn error(&self) -> Option<String> {
        self.loading.error().map(ToString::to_string)
    }

    /// The accounts that could not read who they follow, as the dialog names them.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn problems(&self) -> Vec<String> {
        self.report
            .iter()
            .flat_map(|report| &report.problems)
            .map(|problem| problem.account.clone())
            .collect()
    }

    fn candidates(&self, cx: &App) -> Vec<FollowedUser> {
        let needle = self.filter.read(cx).value().trim().to_lowercase();
        self.report
            .iter()
            .flat_map(|report| &report.users)
            .filter(|user| !user.already_added)
            .filter(|user| self.show_removed || !user.dismissed)
            .filter(|user| needle.is_empty() || user.username.to_lowercase().contains(&needle))
            .cloned()
            .collect()
    }
}

impl ImportDialog {
    /// The followed players to pick from, with the counts of those left out.
    fn render_report(
        &self,
        users: &[FollowedUser],
        candidates: &[FollowedUser],
        palette: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let already = users.iter().filter(|user| user.already_added).count();
        let removed = users
            .iter()
            .filter(|user| user.dismissed && !user.already_added)
            .count();
        let all_selected = !candidates.is_empty()
            && candidates
                .iter()
                .all(|user| self.selected.contains(&user.username));
        let several = accounts::handle(cx).read(cx).connected().len() > 1;
        v_flex()
            .gap(px(8.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.filter).aria_label("Filter followed players")),
                    )
                    .child(
                        Button::new("import-all")
                            .outline()
                            .label(if all_selected { "Clear" } else { "Select all" })
                            .disabled(candidates.is_empty())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let names: Vec<String> = this
                                    .candidates(cx)
                                    .into_iter()
                                    .map(|user| user.username)
                                    .collect();
                                if all_selected {
                                    this.selected.clear();
                                } else {
                                    this.selected.extend(names);
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(if candidates.is_empty() {
                widgets::empty_state(
                    icon("users"),
                    if users.is_empty() {
                        "No followed players found"
                    } else {
                        "Nobody new to add"
                    },
                    Some(
                        if users.is_empty() {
                            "Follow players on lichess.org and they will show up here"
                        } else {
                            "Everyone they follow is already in Following"
                        }
                        .into(),
                    ),
                    palette,
                )
                .into_any_element()
            } else {
                widgets::nested_scroll(
                    v_flex().id("import-list").max_h(px(320.)),
                    &self.list_scroll,
                )
                .children(
                    candidates.iter().enumerate().map(|(index, user)| {
                        self.render_candidate(index, user, several, palette, cx)
                    }),
                )
                .into_any_element()
            })
            .child(
                h_flex()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(palette.text_muted)
                    .child(format!("{already} already added"))
                    .when(removed > 0, |row| {
                        row.child(self.render_removed_toggle(removed, palette, cx))
                    }),
            )
            .into_any_element()
    }

    /// A followed player to tick, with their title, ratings and who follows them.
    fn render_candidate(
        &self,
        index: usize,
        user: &FollowedUser,
        several: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let name = user.username.clone();
        let checked = self.selected.contains(&name);
        let mut ratings = Vec::new();
        if let Some(blitz) = user.ratings.blitz {
            ratings.push(format!("Blitz {blitz}"));
        }
        if let Some(rapid) = user.ratings.rapid {
            ratings.push(format!("Rapid {rapid}"));
        }
        let via: Vec<String> = user
            .followed_by
            .iter()
            .map(|name| format!("@{name}"))
            .collect();
        let toggled = name.clone();
        h_flex()
            .gap(px(8.))
            .py(px(6.))
            .child(
                Checkbox::new(("import-user", index))
                    .checked(checked)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.selected.remove(&toggled) {
                            this.selected.insert(toggled.clone());
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("@{name}")),
            )
            .children(
                user.title
                    .clone()
                    .map(|title| widgets::badge(title, Look::Primary, palette)),
            )
            .when(user.dismissed, |row| {
                row.child(widgets::badge("Removed before", Look::NeutralSoft, palette))
            })
            .child(div().flex_1())
            .child(widgets::caption(ratings.join(" · "), palette))
            .when(several, |row| {
                row.child(widgets::caption(format!("via {}", via.join(", ")), palette))
            })
    }

    /// Showing or hiding the players removed before.
    fn render_removed_toggle(
        &self,
        removed: usize,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        div()
            .id("import-removed")
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(format!(
                "{} {removed} you removed earlier",
                if self.show_removed { "Hide" } else { "Show" }
            ))
            .underline()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_removed = !this.show_removed;
                cx.notify();
            }))
            .child(format!(
                "{} {removed} you removed earlier",
                if self.show_removed { "Hide" } else { "Show" }
            ))
            .test_support()
    }
}

impl Render for ImportDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let users: Vec<FollowedUser> = self
            .report
            .as_ref()
            .map(|report| report.users.clone())
            .unwrap_or_default();
        let candidates = self.candidates(cx);
        let problems: Vec<FollowingProblem> = self
            .report
            .as_ref()
            .map(|report| report.problems.clone())
            .unwrap_or_default();
        let count = self.selected.len();
        let body: AnyElement = if self.loading.busy() {
            h_flex()
                .gap(px(8.))
                .text_color(palette.text_muted)
                .child(widgets::spinner(px(14.)))
                .child("Asking Lichess…")
                .into_any_element()
        } else if self.report.is_some() {
            self.render_report(&users, &candidates, &palette, cx)
        } else {
            div().into_any_element()
        };
        v_flex()
            .gap(px(12.))
            .child(widgets::hint(
                "Players your connected accounts follow on Lichess",
                &palette,
            ))
            .children(problems.iter().map(|problem| {
                h_flex()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(radii::BOX)
                    .bg(kchess_ui::theme::tint(palette.warning, 12.))
                    .text_size(px(13.))
                    .child(icon("triangle-alert").size(px(14.)))
                    .child(format!(
                        "@{}: couldn't read who it follows. {}",
                        problem.account, problem.message
                    ))
            }))
            .children(self.loading.error().map(|error| {
                div()
                    .text_size(px(13.))
                    .text_color(palette.error)
                    .child(format!("Couldn't reach Lichess: {error}"))
            }))
            .child(body)
            .child(
                h_flex()
                    .justify_between()
                    .pt(px(8.))
                    .child(widgets::caption(format!("{count} selected"), &palette))
                    .child(
                        Button::new("import-add")
                            .primary()
                            .icon(icon("user-plus"))
                            .label(format!(
                                "Add {} {}",
                                if count > 0 {
                                    count.to_string()
                                } else {
                                    String::new()
                                },
                                if count == 1 { "player" } else { "players" }
                            ))
                            .disabled(count == 0)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let names: Vec<String> = this.selected.iter().cloned().collect();
                                accounts::handle(cx)
                                    .update(cx, |accounts, cx| accounts.import(names, window, cx));
                                window.close_dialog(cx);
                            })),
                    ),
            )
    }
}
