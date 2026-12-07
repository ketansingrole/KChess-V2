//! The page's state: the accounts and filters offered, and loading the report they ask for.

use super::*;

const SPEEDS: [(&str, &str); 6] = [
    ("all", "All speeds"),
    ("bullet", "Bullet"),
    ("blitz", "Blitz"),
    ("rapid", "Rapid"),
    ("classical", "Classical"),
    ("correspondence", "Correspondence"),
];
const PERIODS: [(&str, &str); 4] = [
    ("all", "All time"),
    ("30", "Last 30 days"),
    ("90", "Last 90 days"),
    ("365", "Last year"),
];
const RATED: [(&str, &str); 3] = [
    ("all", "Rated and casual"),
    ("rated", "Rated only"),
    ("casual", "Casual only"),
];
/// How the account choice names a downloaded player: before their database's id, which no
/// account name can start with.
const PLAYER: &str = "db:";

fn choices(items: &[(&str, &str)]) -> Vec<Choice> {
    items
        .iter()
        .map(|(value, label)| Choice::new(*value, *label))
        .collect()
}

impl InsightsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> InsightsPage {
        let mut select = |items: Vec<Choice>| {
            let state = cx.new(|cx| SelectState::new(items, None, window, cx));
            state.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::from("all"), window, cx)
            });
            state
        };
        let speed = select(choices(&SPEEDS));
        let period = select(choices(&PERIODS));
        let rated = select(choices(&RATED));
        let variant = cx.new(|cx| {
            let mut state =
                SelectState::new(vec![Choice::new("standard", "Standard")], None, window, cx);
            state.set_selected_value(&SharedString::from("standard"), window, cx);
            state
        });
        let account_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let accounts = accounts::handle(cx);
        let mut subscriptions: Vec<Subscription> = [&speed, &period, &rated, &variant]
            .into_iter()
            .map(|select| {
                cx.subscribe(select, |this, _, _: &SelectEvent<Vec<Choice>>, cx| {
                    this.load(cx)
                })
            })
            .collect();
        subscriptions.push(cx.subscribe(
            &account_select,
            |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(account)) = event {
                    this.account = account.to_string();
                    this.load(cx);
                }
            },
        ));
        subscriptions.push(
            cx.observe_in(&accounts, window, |this, accounts, window, cx| {
                // A sync's end brings the games a report read before it lacked: the page opened
                // while a new account's first sync ran showed no games until a filter changed.
                let syncing = accounts.read(cx).syncing();
                let ended = std::mem::replace(&mut this.syncing, syncing) && !syncing;
                this.sync_accounts(window, cx);
                if ended {
                    this.load(cx);
                }
            }),
        );
        // A player's games downloaded, or their database deleted, changes what can be chosen.
        let databases = cx.global::<GameDbHandle>().0.clone();
        subscriptions.push(cx.observe_in(&databases, window, |this, _, window, cx| {
            this.sync_accounts(window, cx)
        }));
        let mut page = InsightsPage {
            area: Measured::default(),
            account: String::new(),
            offered: Vec::new(),
            account_select,
            speed,
            period,
            rated,
            variant,
            variant_keys: vec!["standard".into()],
            report: None,
            loading: Loading::default(),
            syncing: accounts.read(cx).syncing(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        page.sync_accounts(window, cx);
        page
    }

    /// What a report can be of: the accounts with synced games, Lichess players, then Chess.com
    /// ones (`name@chess.com`), then the players whose games were downloaded (`db:` and their
    /// database's id), each with its label.
    fn sources(cx: &App) -> Vec<(String, String)> {
        let accounts = accounts::handle(cx).read(cx);
        let players = cx
            .global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .filter(|database| database.player.is_some())
            .map(|database| (format!("{PLAYER}{}", database.id), database.name.clone()))
            .collect::<Vec<_>>();
        accounts
            .with_chesscom()
            .into_iter()
            .map(|name| {
                let label = accounts::account_label(&name);
                (name, label)
            })
            .chain(players)
            .collect()
    }

    /// The player's database the report is of, when it is of a downloaded player's games.
    pub(crate) fn player_database(&self) -> Option<&str> {
        self.account.strip_prefix(PLAYER)
    }

    /// The accounts and players offered; the active account first time, or the first.
    fn sync_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sources = Self::sources(cx);
        // The databases change with every import's progress: the choice only when they add or
        // remove a player.
        if sources == self.offered {
            return;
        }
        let items: Vec<Choice> = sources
            .iter()
            .map(|(value, label)| Choice::new(value.clone(), label.clone()))
            .collect();
        self.account_select
            .update(cx, |select, cx| select.set_items(items, window, cx));
        let names: Vec<String> = sources.iter().map(|(value, _)| value.clone()).collect();
        self.offered = sources;
        if !names.contains(&self.account) {
            self.account = accounts::handle(cx)
                .read(cx)
                .active(cx)
                .or_else(|| names.first().cloned())
                .unwrap_or_default();
            let chosen = SharedString::from(self.account.clone());
            self.account_select.update(cx, |select, cx| {
                select.set_selected_value(&chosen, window, cx)
            });
            self.load(cx);
        }
        cx.notify();
    }

    fn chosen(select: &Choices, cx: &App) -> String {
        select
            .read(cx)
            .selected_value()
            .map_or("all".into(), |value| value.to_string())
    }

    /// `InsightsQuery`: unset filters are left out.
    #[doc(hidden)]
    pub fn query(&self, cx: &App) -> InsightsQuery {
        self.filters(cx).of(&self.account)
    }

    /// The filters chosen; unset ones are left out.
    fn filters(&self, cx: &App) -> InsightsFilters {
        let speed = Self::chosen(&self.speed, cx);
        InsightsFilters {
            speed: Speed::ALL
                .iter()
                .copied()
                .find(|choice| choice.as_str() == speed),
            rated: match Self::chosen(&self.rated, cx).as_str() {
                "rated" => Some(true),
                "casual" => Some(false),
                _ => None,
            },
            days: Self::chosen(&self.period, cx).parse().ok(),
            variant: Variant::from_key(&Self::chosen(&self.variant, cx))
                .filter(|variant| !variant.is_standard()),
        }
    }

    pub(crate) fn load(&mut self, cx: &mut Context<Self>) {
        // A variant chosen from elsewhere joins the select now; the report's, once it comes.
        kchess_ui::with_window(cx, Self::sync_variants);
        if self.account.is_empty() {
            // A report still on its way for the previous account must not land once there is none.
            self.loading.stop();
            self.report = None;
            cx.notify();
            return;
        }
        let core = cx.global::<AppCore>();
        let call = match self.player_database() {
            Some(database) => core
                .request(calls::GameDbInsights {
                    database: DatabaseId(database.to_string()),
                    filters: self.filters(cx),
                })
                .boxed_local(),
            None => core
                .request(calls::Insights {
                    query: self.query(cx),
                })
                .boxed_local(),
        };
        self.loading.load(
            cx,
            "insights",
            |this: &mut Self| &mut this.loading,
            call,
            |this, answer, cx| {
                if let Ok(report) = answer {
                    this.report = Some(report);
                    kchess_ui::with_window(cx, Self::sync_variants);
                }
            },
        );
        cx.notify();
    }

    /// Standard, the variants the report names and the one chosen, refilled into the select when
    /// they changed: when a report comes or another is asked for.
    fn sync_variants(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = Self::chosen(&self.variant, cx);
        let mut keys = vec!["standard".to_string()];
        for key in self
            .report
            .iter()
            .flat_map(|report| &report.variants)
            .map(|variant| variant.as_str().to_string())
            .chain((chosen != "standard" && chosen != "all").then_some(chosen.clone()))
        {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        if keys == self.variant_keys {
            return;
        }
        let items: Vec<Choice> = keys
            .iter()
            .map(|key| Choice::new(key.clone(), variant_label(key)))
            .collect();
        self.variant.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&SharedString::from(chosen), window, cx);
        });
        self.variant_keys = keys;
    }

    /// A report has come in and none is loading.
    #[cfg(any(test, feature = "test-support"))]
    pub fn loaded(&self) -> bool {
        self.report.is_some() && !self.loading.busy()
    }

    /// A report is in and nothing will replace it on its own: none is loading, and no sync is
    /// running whose end reads it again. A test changes the report shown only then.
    #[cfg(any(test, feature = "test-support"))]
    pub fn settled(&self) -> bool {
        self.loaded() && !self.syncing
    }

    /// How many reports the page has asked for.
    #[cfg(any(test, feature = "test-support"))]
    pub fn requests(&self) -> kchess_ui_app::loading::Turn {
        self.loading.current()
    }

    /// Why the last report failed, if it did.
    #[cfg(any(test, feature = "test-support"))]
    pub fn error(&self) -> Option<&str> {
        self.loading.error().map(|error| error.as_ref())
    }

    /// How many games the last report counted.
    #[cfg(any(test, feature = "test-support"))]
    pub fn report_total(&self) -> Option<f64> {
        self.report.as_ref().map(|report| report.total as f64)
    }

    /// The last report.
    #[cfg(any(test, feature = "test-support"))]
    pub fn report(&self) -> Option<&InsightsReport> {
        self.report.as_ref()
    }

    /// As if the last report had named `variants` as played.
    #[cfg(any(test, feature = "test-support"))]
    pub fn show_report_variants(&mut self, variants: &[&str], cx: &mut Context<Self>) {
        assert!(
            self.settled(),
            "a report on its way, or a sync's end, would replace these variants"
        );
        if let Some(report) = &mut self.report {
            report.variants = variants
                .iter()
                .filter_map(|key| Variant::from_key(key))
                .collect();
        }
        kchess_ui::with_window(cx, Self::sync_variants);
        cx.notify();
    }

    /// As if the last report had had `time` as its time use.
    #[cfg(any(test, feature = "test-support"))]
    pub fn show_time_use(&mut self, time: TimeUseReport, cx: &mut Context<Self>) {
        assert!(
            self.settled(),
            "a report on its way, or a sync's end, would replace this time use"
        );
        if let Some(report) = &mut self.report {
            report.time_use = Some(time);
        }
        cx.notify();
    }

    /// Choose a variant as the select does.
    #[cfg(any(test, feature = "test-support"))]
    pub fn choose_variant(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let key = SharedString::from(key.to_string());
        self.variant
            .update(cx, |select, cx| select.set_selected_value(&key, window, cx));
    }

    /// The page was shown: games may have been synced since.
    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        if self.report.is_some() {
            self.load(cx);
        }
    }
}
