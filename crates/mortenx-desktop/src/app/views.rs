use super::*;

impl MortenxApp {
    pub(super) fn page_header(
        &self,
        title: &str,
        subtitle: &str,
        icon: IconName,
        action: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        h_flex()
            .h(px(56.))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_3()
            .px_6()
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .min_w_0()
                    .child(Icon::new(icon).small().text_color(theme.primary))
                    .child(
                        v_flex()
                            .gap_0()
                            .min_w_0()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(st(title.to_string())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .text_ellipsis()
                                    .child(st(subtitle.to_string())),
                            ),
                    ),
            )
            .child(action)
            .into_any_element()
    }

    pub(super) fn empty_state(
        &self,
        icon: IconName,
        title: &str,
        detail: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        v_flex()
            .items_center()
            .justify_center()
            .gap_2()
            .py_12()
            .child(Icon::new(icon).large().text_color(theme.muted_foreground))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.foreground)
                    .child(st(title.to_string())),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(detail.to_string())),
            )
            .into_any_element()
    }

    pub(super) fn render_infrastructure_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.infra_title,
            tr.infra_subtitle,
            IconName::HardDrive,
            div().into_any_element(),
            cx,
        );
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("infra-empty")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.empty_state(
                        IconName::HardDrive,
                        tr.infra_empty,
                        tr.infra_empty_detail,
                        cx,
                    )),
            )
            .into_any_element()
    }

    pub(super) fn settings_row(
        &self,
        label: &str,
        value: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        h_flex()
            .w_full()
            .items_start()
            .justify_between()
            .gap_4()
            .py_1p5()
            .child(
                div()
                    .w(px(220.))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(label.to_string())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.foreground)
                    .child(st(value)),
            )
            .into_any_element()
    }

    pub(super) fn settings_card(
        &self,
        title: &str,
        children: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        v_flex()
            .w_full()
            .gap_1()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .shadow_xs()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .pb_1()
                    .child(st(title.to_string())),
            )
            .children(children)
            .into_any_element()
    }

    pub(super) fn render_settings_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.settings_title,
            tr.settings_subtitle,
            IconName::Settings,
            div().into_any_element(),
            cx,
        );

        let mut body = v_flex().w_full().max_w(px(1040.)).gap_3().p_6();

        // Models
        let mut model_rows = Vec::new();
        for model in &self.config.models {
            let is_default = self.config.default_model.as_deref() == Some(model.name.as_str());
            let name = model.name.clone();
            let display = model.display_name.clone().unwrap_or_else(|| name.clone());
            let provider = model.provider.clone();
            let wire = model.model.clone();
            let base = model
                .base_url
                .clone()
                .unwrap_or_else(|| tr.provider_default.into());
            let cap_bool = |b: bool| if b { tr.yes } else { tr.no };
            let caps = tf(
                tr.model_caps,
                &[
                    cap_bool(model.supports_tools),
                    cap_bool(model.supports_vision),
                    cap_bool(model.thinking),
                    if model.api_key.as_deref().unwrap_or("").is_empty() {
                        tr.not_set
                    } else {
                        tr.configured
                    },
                ],
            );
            model_rows.push(
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded(theme.radius)
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(st(display)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(theme.muted)
                                    .text_color(theme.muted_foreground)
                                    .child(st(tf(tr.model_badge, &[&name]))),
                            )
                            .when(is_default, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.primary.opacity(0.15))
                                        .text_color(theme.primary)
                                        .child(st(tr.default_badge)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tf(tr.provider_upstream, &[&provider, &wire]))),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.muted_foreground)
                            .child(st(tf(tr.base_url, &[&base]))),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(caps),
                    )
                    .into_any_element(),
            );
        }
        if model_rows.is_empty() {
            model_rows.push(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.no_models))
                    .into_any_element(),
            );
        }
        body = body.child(self.settings_card(tr.models, model_rows, cx));
        body = body.child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(st(tr.models_note)),
        );

        let bool_str = |b: bool| if b { tr.yes } else { tr.no };
        let shell_value = if self.config.tools.shell_enabled {
            tf(
                tr.shell_enabled,
                &[&self.config.tools.shell_timeout_secs.to_string()],
            )
        } else {
            tr.disabled.to_string()
        };
        let sandbox_value = tf(
            tr.sandbox_value,
            &[
                &self.config.sandbox.root,
                bool_str(self.config.sandbox.allow_symlinks),
            ],
        );
        let memory_value = if self.config.memory.enabled {
            tf(
                tr.memory_value,
                &[
                    &self.config.memory.path,
                    &self.config.memory.max_entries.to_string(),
                ],
            )
        } else {
            tr.disabled.to_string()
        };
        let subagents_value = if self.config.subagents.enabled {
            tf(
                tr.subagents_value,
                &[&self.config.subagents.max_concurrent.to_string()],
            )
        } else {
            tr.disabled.to_string()
        };
        let summarization_value = if self.config.summarization.enabled {
            tf(
                tr.summarization_value,
                &[&self.config.summarization.max_context_tokens.to_string()],
            )
        } else {
            tr.disabled.to_string()
        };
        let token_budget_value = if self.config.token_budget.enabled {
            tf(
                tr.token_budget_value,
                &[&self.config.token_budget.max_tokens.to_string()],
            )
        } else {
            tr.disabled.to_string()
        };
        let rows = vec![
            self.settings_row(tr.project_root, self.root_display.clone(), cx),
            self.settings_row(tr.database, self.db_path.clone(), cx),
            self.settings_row(tr.storage_backend, self.config.storage.backend.clone(), cx),
            self.settings_row(
                tr.default_model,
                self.config.default_model_name().unwrap_or("-").to_string(),
                cx,
            ),
            self.settings_row(
                tr.agent,
                tf(
                    tr.agent_info,
                    &[
                        &self.config.agent.name,
                        &self.config.agent.max_turns.to_string(),
                    ],
                ),
                cx,
            ),
            self.settings_row(
                tr.plan_mode,
                bool_str(self.config.agent.plan_mode).to_string(),
                cx,
            ),
            self.settings_row(tr.shell_tool, shell_value, cx),
            self.settings_row(
                tr.approval_mode,
                match self.config.tools.approval_mode {
                    mortenx_core::config::ApprovalMode::Auto => tr.approval_auto,
                    mortenx_core::config::ApprovalMode::Always => tr.approval_always,
                    mortenx_core::config::ApprovalMode::Never => tr.approval_never,
                }
                .to_string(),
                cx,
            ),
            self.settings_row(tr.sandbox, sandbox_value, cx),
            self.settings_row(tr.memory, memory_value, cx),
            self.settings_row(
                tr.skills,
                tf(tr.skills_dirs, &[&self.config.skills.dirs.join(", ")]),
                cx,
            ),
            self.settings_row(tr.subagents, subagents_value, cx),
            self.settings_row(tr.summarization, summarization_value, cx),
            self.settings_row(tr.token_budget, token_budget_value, cx),
            self.settings_row(tr.language, self.lang.label().to_string(), cx),
            self.settings_row(
                tr.theme,
                if self.dark {
                    tr.theme_dark.to_string()
                } else {
                    tr.theme_light.to_string()
                },
                cx,
            ),
            self.settings_row(tr.upstream_note, tr.upstream_note_value.to_string(), cx),
        ];
        body = body.child(self.settings_card(tr.runtime, rows, cx));

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }

    pub(super) fn render_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        if let Some(err) = &self.error_banner {
            return Some(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .px_3()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(theme.danger.opacity(0.08))
                    .text_color(theme.danger)
                    .child(Icon::new(IconName::CircleAlert).small())
                    .child(div().text_xs().child(st(err.clone())))
                    .into_any_element(),
            );
        }
        if let Some(notice) = &self.notice_banner {
            return Some(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .px_3()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(theme.success.opacity(0.08))
                    .text_color(theme.success)
                    .child(Icon::new(IconName::CircleCheck).small())
                    .child(div().text_xs().child(st(notice.clone())))
                    .into_any_element(),
            );
        }
        None
    }

    pub(super) fn render_thread_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let Some(dialog) = self.thread_dialog else {
            return div().into_any_element();
        };
        let title = match dialog {
            ThreadDialog::Rename => tr.rename_title,
            ThreadDialog::Fork => tr.fork_title,
            ThreadDialog::Export => tr.export_title,
        };
        let mut panel = v_flex()
            .flex_shrink_0()
            .gap_2()
            .px_5()
            .py_3()
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.colors.list)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(st(title.to_string())),
            );
        if let Some(banner) = self.render_banner(cx) {
            panel = panel.child(banner);
        }
        match dialog {
            ThreadDialog::Rename => {
                panel = panel.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&self.rename_input).small()))
                        .child(
                            Button::new("cancel-rename")
                                .ghost()
                                .small()
                                .label(tr.cancel)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.cancel_thread_dialog(cx)),
                                ),
                        )
                        .child(
                            Button::new("save-rename")
                                .primary()
                                .small()
                                .label(tr.save)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_rename(window, cx)
                                })),
                        ),
                );
            }
            ThreadDialog::Fork => {
                panel = panel.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.fork_title_input).small()),
                        )
                        .child(
                            div().w(px(180.)).child(
                                Input::new(&self.fork_max_input).small().prefix(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(tr.fork_max_messages)),
                                ),
                            ),
                        )
                        .child(
                            Button::new("cancel-fork")
                                .ghost()
                                .small()
                                .label(tr.cancel)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.cancel_thread_dialog(cx)),
                                ),
                        )
                        .child(
                            Button::new("confirm-fork")
                                .primary()
                                .small()
                                .label(tr.create)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.submit_fork(window, cx)),
                                ),
                        ),
                );
            }
            ThreadDialog::Export => {
                let is_json = self.export_format == "json";
                panel = panel.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.export_format.to_string())),
                        )
                        .child(
                            Button::new("export-format-markdown")
                                .small()
                                .when(!is_json, |b| b.primary())
                                .when(is_json, |b| b.outline())
                                .label(tr.export_markdown)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.export_format != "markdown" {
                                        this.toggle_export_format(window, cx);
                                    }
                                })),
                        )
                        .child(
                            Button::new("export-format-json")
                                .small()
                                .when(is_json, |b| b.primary())
                                .when(!is_json, |b| b.outline())
                                .label(tr.export_json)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if this.export_format != "json" {
                                        this.toggle_export_format(window, cx);
                                    }
                                })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.export_path.to_string())),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.export_path_input).small()),
                        )
                        .child(
                            Button::new("cancel-export")
                                .ghost()
                                .small()
                                .label(tr.cancel)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.cancel_thread_dialog(cx)),
                                ),
                        )
                        .child(
                            Button::new("confirm-export")
                                .primary()
                                .small()
                                .label(tr.export_chat)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_export(window, cx)
                                })),
                        ),
                );
            }
        }
        panel.into_any_element()
    }

    pub(super) fn render_search_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.search_title,
            tr.search_subtitle,
            IconName::Search,
            div().into_any_element(),
            cx,
        );
        let mut body = v_flex().w_full().max_w(px(1040.)).gap_3().p_6();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        body = body.child(
            v_flex()
                .gap_2()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .child(
                    Input::new(&self.global_search)
                        .id("global-search-input")
                        .accessibility_id("global-search-input")
                        .cleanable(true)
                        .prefix(
                            Icon::new(IconName::Search)
                                .small()
                                .text_color(theme.muted_foreground),
                        ),
                ),
        );
        let query = self.global_search_query.trim().to_string();
        if query.is_empty() {
            body = body.child(self.empty_state(
                IconName::Search,
                tr.search_empty,
                tr.search_empty_detail,
                cx,
            ));
        } else {
            let count = self.search_results.len();
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tf(
                        tr.search_result_count,
                        &[&count.to_string(), &query],
                    ))),
            );
            if self.search_results.is_empty() {
                body = body.child(self.empty_state(
                    IconName::Search,
                    tr.no_matching_conversations,
                    tr.search_empty_detail,
                    cx,
                ));
            }
            for result in self.search_results.clone() {
                let tid = result.thread_id.clone();
                let mut chips = h_flex().items_center().gap_1();
                for hit in &result.matched_in {
                    let label = match hit.as_str() {
                        "title" => tr.search_matched_title,
                        "message" => tr.search_matched_message,
                        other => other,
                    };
                    chips = chips.child(
                        div()
                            .text_xs()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(theme.muted)
                            .text_color(theme.muted_foreground)
                            .child(st(label.to_string())),
                    );
                }
                body = body.child(
                    v_flex()
                        .id(SharedString::from(format!(
                            "search-result-{}",
                            result.thread_id
                        )))
                        .w_full()
                        .gap_1()
                        .p_3()
                        .rounded(theme.radius_lg)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(theme.border)
                        .cursor_pointer()
                        .hover(|this| this.bg(theme.list_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.select_thread(tid.clone(), cx);
                        }))
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(st(display_thread_title(&result.title, tr))),
                                )
                                .child(
                                    h_flex().items_center().gap_2().child(chips).child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(st(short_time(&result.updated_at))),
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(result.snippet.clone())),
                        ),
                );
            }
        }
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("search-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }

    pub(super) fn render_stats_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.stats_title,
            tr.stats_subtitle,
            IconName::ChartPie,
            h_flex()
                .gap_2()
                .child(
                    Button::new("refresh-stats")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_stats)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshStats)
                                .ok();
                            cx.notify();
                        })),
                )
                .into_any_element(),
            cx,
        );
        let mut body = v_flex().w_full().max_w(px(1040.)).gap_3().p_6();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        if let Some(stats) = self.stats.clone() {
            let cards: Vec<(String, String, String)> = vec![
                (
                    tr.stat_threads.to_string(),
                    stats.threads.to_string(),
                    String::new(),
                ),
                (
                    tr.stat_runs.to_string(),
                    stats.runs_total.to_string(),
                    format!("{}: {}", tr.stat_active_runs, stats.runs_active),
                ),
                (
                    tr.stat_tokens.to_string(),
                    stats.total_tokens.to_string(),
                    tf(
                        tr.tokens_usage,
                        &[
                            &stats.input_tokens.to_string(),
                            &stats.output_tokens.to_string(),
                        ],
                    ),
                ),
                (
                    tr.stat_events.to_string(),
                    stats.events.to_string(),
                    String::new(),
                ),
                (
                    tr.stat_checkpoints.to_string(),
                    stats.checkpoints.to_string(),
                    String::new(),
                ),
                (
                    tr.stat_projects.to_string(),
                    stats.projects_active.to_string(),
                    format!(
                        "{}: {} · {}: {}",
                        tr.project_archived,
                        stats.projects_archived,
                        tr.project_trashed,
                        stats.projects_trashed
                    ),
                ),
                (
                    tr.stat_tasks.to_string(),
                    stats.tasks_total.to_string(),
                    format!("{}: {}", tr.task_enabled, stats.tasks_enabled),
                ),
            ];
            let mut grid = h_flex().w_full().flex_wrap().gap_3();
            for (label, value, detail) in cards {
                let mut card = v_flex()
                    .flex_1()
                    .min_w(px(190.))
                    .gap_1()
                    .p_4()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(label)),
                    )
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(st(value)),
                    );
                if !detail.is_empty() {
                    card = card.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(detail)),
                    );
                }
                grid = grid.child(card);
            }
            body = body.child(grid);

            let mut status_rows: Vec<AnyElement> = Vec::new();
            for (status, count) in &stats.runs_by_status {
                status_rows.push(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .py_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(status_text(tr, status).to_string())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.foreground)
                                .child(st(count.to_string())),
                        )
                        .into_any_element(),
                );
            }
            let mut status_card = v_flex()
                .w_full()
                .gap_1()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .child(st(tr.stat_by_status.to_string())),
                );
            if status_rows.is_empty() {
                status_card = status_card.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(st("-")),
                );
            } else {
                status_card = status_card.children(status_rows);
            }
            body = body.child(status_card);

            let mut models_card = v_flex()
                .w_full()
                .gap_1()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.foreground)
                        .pb_1()
                        .child(st(tr.stat_models.to_string())),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .pb_1()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.stat_model.to_string())),
                        )
                        .child(
                            div()
                                .w(px(70.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.stat_runs_col.to_string())),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.stat_input_col.to_string())),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.stat_output_col.to_string())),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.stat_total_col.to_string())),
                        ),
                );
            if stats.models.is_empty() {
                models_card = models_card.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(st(tr.stat_no_models.to_string())),
                );
            }
            for model in &stats.models {
                models_card = models_card.child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .py_1()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(st(model.model_name.clone())),
                        )
                        .child(
                            div()
                                .w(px(70.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(model.runs.to_string())),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(model.input_tokens.to_string())),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(model.output_tokens.to_string())),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(st(model.total_tokens.to_string())),
                        ),
                );
            }
            body = body.child(models_card);
        } else {
            body = body.child(
                div()
                    .py_8()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(st("…")),
            );
        }
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("stats-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }

    pub(super) fn render_tasks_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.tasks_title,
            tr.tasks_subtitle,
            IconName::Calendar,
            h_flex()
                .gap_2()
                .child(
                    Button::new("refresh-tasks")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_tasks)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshTasks)
                                .ok();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("new-task")
                        .primary()
                        .small()
                        .icon(IconName::Plus)
                        .label(tr.new_task)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.show_task_form = !this.show_task_form;
                            cx.notify();
                        })),
                )
                .into_any_element(),
            cx,
        );
        let mut body = v_flex().w_full().max_w(px(1040.)).gap_3().p_6();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        if self.show_task_form {
            body = body.child(
                v_flex()
                    .gap_3()
                    .p_4()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(st(tr.create_task.to_string())),
                    )
                    .child(Input::new(&self.task_name).small())
                    .child(Input::new(&self.task_schedule).small())
                    .child(Input::new(&self.task_model).small())
                    .child(
                        Textarea::new(&self.task_prompt)
                            .appearance(true)
                            .bordered(true)
                            .w_full(),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("cancel-task")
                                    .ghost()
                                    .small()
                                    .label(tr.cancel)
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        this.show_task_form = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("create-task")
                                    .primary()
                                    .small()
                                    .label(tr.create_task)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_task(window, cx)
                                    })),
                            ),
                    ),
            );
        }
        if self.tasks.is_empty() {
            body = body.child(self.empty_state(
                IconName::Calendar,
                tr.no_tasks,
                tr.no_tasks_detail,
                cx,
            ));
        }
        for task in self.tasks.clone() {
            let trigger_id = task.id.clone();
            let toggle_id = task.id.clone();
            let delete_id = task.id.clone();
            let toggle_enabled = !task.enabled;
            let status_badge = if task.enabled {
                tr.task_enabled
            } else {
                tr.task_paused
            };
            let badge_color = if task.enabled {
                theme.success
            } else {
                theme.muted_foreground
            };
            let next_run = task
                .next_run_at
                .clone()
                .unwrap_or_else(|| tr.task_never.into());
            let last_run = match (&task.last_run_at, &task.last_status) {
                (Some(at), Some(status)) => tf(tr.task_last_run, &[at, status_text(tr, status)]),
                (Some(at), None) => tf(tr.task_last_run, &[at, "-"]),
                _ => tf(tr.task_last_run, &[tr.task_never, "-"]),
            };
            let mut card = v_flex()
                .w_full()
                .gap_2()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .child(st(task.name.clone())),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.muted)
                                        .text_color(badge_color)
                                        .child(st(status_badge.to_string())),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(theme.muted)
                                        .text_color(theme.muted_foreground)
                                        .child(st(task.schedule.clone())),
                                ),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "trigger-task-{}",
                                        task.id
                                    )))
                                    .outline()
                                    .small()
                                    .icon(IconName::Play)
                                    .label(tr.task_trigger)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::TriggerTask {
                                                id: trigger_id.clone(),
                                            })
                                            .ok();
                                        this.error_banner = None;
                                        this.notice_banner = None;
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "toggle-task-{}",
                                        task.id
                                    )))
                                    .ghost()
                                    .small()
                                    .label(if toggle_enabled {
                                        tr.task_enable
                                    } else {
                                        tr.task_disable
                                    })
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::ToggleTask {
                                                id: toggle_id.clone(),
                                                enabled: toggle_enabled,
                                            })
                                            .ok();
                                        this.error_banner = None;
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "delete-task-{}",
                                        task.id
                                    )))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Delete)
                                    .tooltip(tr.task_delete)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::DeleteTask {
                                                id: delete_id.clone(),
                                            })
                                            .ok();
                                        this.error_banner = None;
                                        cx.notify();
                                    })),
                                ),
                        ),
                );
            if !task.prompt.trim().is_empty() {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(st(task.prompt.clone())),
                );
            }
            let mut meta = format!("{} · {}", tf(tr.task_next_run, &[&next_run]), last_run);
            if let Some(model) = &task.model_name {
                meta.push_str(&format!(" · {}: {}", tr.model, model));
            }
            if let Some(tid) = &task.thread_id {
                meta.push_str(&format!(" · thread: {tid}"));
            }
            card = card.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(meta),
            );
            body = body.child(card);
        }
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("tasks-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }
}
