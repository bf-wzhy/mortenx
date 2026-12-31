use super::*;

impl MortenxApp {
    pub(super) fn agent_readonly_row(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        value: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        h_flex()
            .id(id)
            .test_support()
            .w_full()
            .items_center()
            .gap_2()
            .px_2()
            .py_2()
            .rounded(theme.radius)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .child(Icon::new(icon).small().text_color(theme.primary))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .text_color(theme.foreground)
                    .child(st(label)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(value)),
            )
            .into_any_element()
    }

    pub(super) fn agent_config_row(
        &self,
        label: &'static str,
        value: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        h_flex()
            .w_full()
            .items_start()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(label)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(theme.foreground)
                    .text_ellipsis()
                    .child(st(value)),
            )
            .into_any_element()
    }

    pub(super) fn render_right_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let active_subagents = self
            .subagents
            .iter()
            .filter(|s| s.status == "running")
            .count();
        let header = h_flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("tab-activity")
                            .small()
                            .when(self.right_tab == RightTab::Activity, |b| b.primary())
                            .when(self.right_tab != RightTab::Activity, |b| b.ghost())
                            .label(tr.activity)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Activity;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("tab-files")
                            .small()
                            .when(self.right_tab == RightTab::Files, |b| b.primary())
                            .when(self.right_tab != RightTab::Files, |b| b.ghost())
                            .label(tf(tr.files_count, &[&self.artifacts.len().to_string()]))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Files;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("tab-context")
                            .small()
                            .when(self.right_tab == RightTab::Context, |b| b.primary())
                            .when(self.right_tab != RightTab::Context, |b| b.ghost())
                            .label(tr.context_tab)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Context;
                                if let Some(thread_id) = this.active_thread_id.clone() {
                                    this.commands
                                        .unbounded_send(WorkerCommand::SelectThread { thread_id })
                                        .ok();
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("tab-subagents")
                            .small()
                            .when(self.right_tab == RightTab::Subagents, |b| b.primary())
                            .when(self.right_tab != RightTab::Subagents, |b| b.ghost())
                            .label(format!("{} ({active_subagents})", tr.subagent_tab))
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Subagents;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("tab-agent")
                            .small()
                            .when(self.right_tab == RightTab::Agent, |b| b.primary())
                            .when(self.right_tab != RightTab::Agent, |b| b.ghost())
                            .label(tr.agent_panel_tab)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_tab = RightTab::Agent;
                                this.refresh_conversation_mcp();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                Button::new("refresh-artifacts")
                    .ghost()
                    .xsmall()
                    .min_w(px(28.))
                    .min_h(px(28.))
                    .icon(IconName::RefreshCw)
                    .tooltip(match self.right_tab {
                        RightTab::Agent => tr.refresh_agent,
                        RightTab::Context => tr.refresh_context,
                        RightTab::Subagents => tr.subagent_tab,
                        _ => tr.refresh_files,
                    })
                    .accessibility_label(match self.right_tab {
                        RightTab::Agent => tr.refresh_agent,
                        RightTab::Context => tr.refresh_context,
                        RightTab::Subagents => tr.subagent_tab,
                        _ => tr.refresh_files,
                    })
                    .on_click(cx.listener(|this, _, _window, cx| match this.right_tab {
                        RightTab::Agent => {
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshAgents)
                                .ok();
                            this.refresh_conversation_mcp();
                            cx.notify();
                        }
                        RightTab::Context | RightTab::Subagents => {
                            if let Some(thread_id) = this.active_thread_id.clone() {
                                this.commands
                                    .unbounded_send(WorkerCommand::SelectThread { thread_id })
                                    .ok();
                            }
                            cx.notify();
                        }
                        _ => this.refresh_current_thread(cx),
                    })),
            );

        let body: AnyElement = match self.right_tab {
            RightTab::Activity => {
                if self.activity.is_empty() {
                    div()
                        .id("activity-scroll")
                        .test_support()
                        .flex_1()
                        .min_h_0()
                        .into_any_element()
                } else {
                    let mut content = v_flex().gap_3().p_3();
                    // Status card
                    let model = self
                        .selected_model()
                        .map(|m| format!("{} ({})", m.display_name, m.model))
                        .unwrap_or_default();
                    content = content.child(
                        v_flex()
                            .gap_2()
                            .p_3()
                            .rounded(theme.radius_lg)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_xs()
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.muted_foreground)
                                            .child(st(tr.current_run)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .px_2()
                                            .py_1()
                                            .rounded_full()
                                            .bg(theme.muted)
                                            .text_color(theme.foreground)
                                            .child(self.status_text(&self.run_status)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.foreground)
                                    .child(st(model.clone())),
                            )
                            .when_some(self.usage, |this, usage| {
                                this.child(
                                    h_flex()
                                        .gap_4()
                                        .child(
                                            v_flex()
                                                .gap_0()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child(st(tr.input)),
                                                )
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(theme.foreground)
                                                        .child(st(format!(
                                                            "{}",
                                                            usage.input_tokens
                                                        ))),
                                                ),
                                        )
                                        .child(
                                            v_flex()
                                                .gap_0()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child(st(tr.output)),
                                                )
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(theme.foreground)
                                                        .child(st(format!(
                                                            "{}",
                                                            usage.output_tokens
                                                        ))),
                                                ),
                                        )
                                        .child(
                                            v_flex()
                                                .gap_0()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child(st(tr.total)),
                                                )
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(theme.primary)
                                                        .child(st(format!(
                                                            "{}",
                                                            usage.total_tokens
                                                        ))),
                                                ),
                                        ),
                                )
                            }),
                    );
                    if !self.todos.is_empty() {
                        let mut todo_box = v_flex()
                            .gap_2()
                            .p_3()
                            .rounded(theme.radius_lg)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_xs()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.plan)),
                            );
                        for todo in &self.todos {
                            let mark = match todo.status.as_str() {
                                "completed" => "✓",
                                "in_progress" => "◐",
                                "cancelled" => "✕",
                                _ => "○",
                            };
                            let color = if todo.status == "completed" {
                                theme.success
                            } else if todo.status == "in_progress" {
                                theme.primary
                            } else {
                                theme.muted_foreground
                            };
                            todo_box = todo_box.child(
                                h_flex()
                                    .items_start()
                                    .gap_2()
                                    .child(div().text_sm().text_color(color).child(st(mark)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_sm()
                                            .text_color(if todo.status == "completed" {
                                                theme.muted_foreground
                                            } else {
                                                theme.foreground
                                            })
                                            .child(st(todo.content.clone())),
                                    ),
                            );
                        }
                        content = content.child(todo_box);
                    }
                    content = content.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(st(tf(
                                tr.timeline_count,
                                &[&self.activity.len().to_string()],
                            ))),
                    );
                    let activity = self.activity.clone();
                    let existing_ids: HashSet<String> =
                        activity.iter().map(|entry| entry.id.clone()).collect();
                    let mut delta_groups: HashMap<String, Vec<ActivityEntry>> = HashMap::new();
                    for entry in &activity {
                        if entry.kind == "delta" {
                            if let Some(parent) = &entry.group_id {
                                if existing_ids.contains(parent) {
                                    delta_groups
                                        .entry(parent.clone())
                                        .or_default()
                                        .push(entry.clone());
                                }
                            }
                        }
                    }
                    for entry in activity {
                        if entry.kind == "delta"
                            && entry
                                .group_id
                                .as_ref()
                                .is_some_and(|parent| existing_ids.contains(parent))
                        {
                            continue;
                        }
                        let deltas = delta_groups.get(&entry.id).cloned().unwrap_or_default();
                        let color = if entry.is_error {
                            theme.danger
                        } else {
                            theme.primary
                        };
                        let expanded = self.expanded_activity.contains(&entry.id);
                        let (title, detail) = localize_activity(tr, &entry);
                        let expanded_content = if !entry.raw.is_empty() {
                            entry.raw.clone()
                        } else {
                            detail
                        };
                        let can_expand = !expanded_content.is_empty() || !deltas.is_empty();
                        let toggle_id = entry.id.clone();
                        let created_at = short_time(&entry.created_at);
                        let mut card = v_flex()
                            .id(SharedString::from(format!("activity-{}", entry.id)))
                            .test_support()
                            .role(Role::Button)
                            .w_full()
                            .gap_1()
                            .p_2()
                            .rounded(theme.radius)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(if entry.is_error {
                                theme.danger.opacity(0.5)
                            } else {
                                theme.border
                            })
                            .when(can_expand, |this| {
                                this.cursor_pointer()
                                    .hover(|this| this.bg(theme.list_hover))
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _window, cx| {
                                            if !this.expanded_activity.remove(&toggle_id) {
                                                this.expanded_activity.insert(toggle_id.clone());
                                            }
                                            cx.notify();
                                        },
                                    ))
                            })
                            .child(
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .gap_2()
                                    .child(div().size(px(6.)).rounded_full().bg(color))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if entry.is_error {
                                                theme.danger
                                            } else {
                                                theme.foreground
                                            })
                                            .text_ellipsis()
                                            .child(st(title)),
                                    )
                                    .when(!deltas.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded_full()
                                                .bg(theme.primary.opacity(0.12))
                                                .text_color(theme.primary)
                                                .child(st(tf(
                                                    tr.activity_delta_count,
                                                    &[&deltas.len().to_string()],
                                                ))),
                                        )
                                    })
                                    .when(!created_at.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(st(created_at)),
                                        )
                                    })
                                    .when(can_expand, |this| {
                                        this.child(
                                            Icon::new(if expanded {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .xsmall()
                                            .text_color(theme.muted_foreground),
                                        )
                                    }),
                            );
                        if expanded && !expanded_content.is_empty() {
                            card = card.child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(theme.border.opacity(0.6))
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground)
                                    .child(st(expanded_content)),
                            );
                        }
                        if expanded && !deltas.is_empty() {
                            let mut delta_box = v_flex()
                                .w_full()
                                .gap_1()
                                .pt_2()
                                .border_t_1()
                                .border_color(theme.border.opacity(0.6))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.muted_foreground)
                                        .child(st(tr.activity_message_delta)),
                                );
                            for delta in deltas {
                                let delta_time = short_time(&delta.created_at);
                                delta_box = delta_box.child(
                                    h_flex()
                                        .id(SharedString::from(format!(
                                            "activity-delta-{}",
                                            delta.id
                                        )))
                                        .test_support()
                                        .w_full()
                                        .items_start()
                                        .gap_2()
                                        .when(!delta_time.is_empty(), |this| {
                                            this.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(st(delta_time)),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_xs()
                                                .font_family(theme.mono_font_family.clone())
                                                .text_color(theme.foreground)
                                                .child(st(delta.detail.clone())),
                                        ),
                                );
                            }
                            card = card.child(delta_box);
                        }
                        content = content.child(card);
                    }
                    div()
                        .id("activity-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(content)
                        .into_any_element()
                }
            }
            RightTab::Files => {
                let mut content = v_flex().gap_2().p_3();
                if self.artifacts.is_empty() {
                    content = content.child(
                        v_flex()
                            .p_4()
                            .items_center()
                            .gap_2()
                            .rounded(theme.radius_lg)
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                Icon::new(IconName::Folder)
                                    .small()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.no_files)),
                            ),
                    );
                }
                for artifact in self.artifacts.clone() {
                    let path = artifact.path.clone();
                    let selected = self
                        .artifact_preview
                        .as_ref()
                        .map(|(p, _)| p == &artifact.path)
                        .unwrap_or(false);
                    content = content.child(
                        h_flex()
                            .id(SharedString::from(format!("artifact-{}", artifact.path)))
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_2()
                            .rounded(theme.radius)
                            .bg(if selected {
                                theme.list_active
                            } else {
                                theme.colors.list
                            })
                            .border_1()
                            .border_color(if selected {
                                theme.list_active_border
                            } else {
                                theme.border
                            })
                            .cursor_pointer()
                            .hover(|this| this.bg(theme.list_hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.open_artifact(path.clone(), cx);
                            }))
                            .child(
                                Icon::new(IconName::FileText)
                                    .small()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_0()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.foreground)
                                            .text_ellipsis()
                                            .child(st(artifact.path.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(st(format_size(artifact.size))),
                                    ),
                            ),
                    );
                }
                if let Some((path, preview)) = self.artifact_preview.clone() {
                    content = content.child(
                        v_flex()
                            .gap_2()
                            .p_2()
                            .rounded(theme.radius_lg)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_xs()
                            .child(
                                h_flex().items_center().justify_between().child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .text_ellipsis()
                                        .child(st(path)),
                                ),
                            )
                            .child(
                                div()
                                    .id("artifact-preview-scroll")
                                    .max_h(px(380.))
                                    .overflow_y_scrollbar()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(theme.mono_font_family.clone())
                                            .text_color(theme.foreground)
                                            .child(st(preview)),
                                    ),
                            ),
                    );
                }
                div()
                    .id("files-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(content)
                    .into_any_element()
            }
            RightTab::Context => {
                let mut content = v_flex().gap_3().p_3();
                let total_bytes: usize = self.context_messages.iter().map(|m| m.bytes).sum();
                let total_tokens: usize = self.context_messages.iter().map(|m| m.tokens).sum();
                let role_color = |role: &str| match role {
                    "system" => theme.warning,
                    "assistant" => theme.success,
                    "user" => theme.primary,
                    _ => theme.info,
                };
                let summary_text = tf(
                    tr.context_summary,
                    &[
                        &self.context_messages.len().to_string(),
                        &format_size(total_bytes as u64),
                    ],
                );
                let mut summary_card = v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.context_total)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(summary_text)),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_end()
                            .gap_2()
                            .child(
                                div()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(theme.foreground)
                                    .child(st(format!("~{total_tokens}"))),
                            )
                            .child(
                                div()
                                    .pb_0p5()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st("tokens")),
                            ),
                    );
                let max_tokens = self.config.summarization.max_context_tokens;
                if max_tokens > 0 {
                    let ratio = (total_tokens as f32 / max_tokens as f32).clamp(0., 1.);
                    let bar_color = if ratio >= 0.9 {
                        theme.danger
                    } else if ratio >= 0.7 {
                        theme.warning
                    } else {
                        theme.primary
                    };
                    summary_card = summary_card
                        .child(
                            div()
                                .w_full()
                                .h(px(6.))
                                .rounded_full()
                                .bg(theme.muted)
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(bar_color)
                                        .w(relative(ratio)),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tf(tr.context_limit, &[&max_tokens.to_string()]))),
                        );
                }
                content = content.child(summary_card);

                let mut role_cards: Vec<AnyElement> = Vec::new();
                for role in ["system", "assistant", "user", "tool"] {
                    let role_msgs = self.context_messages.iter().filter(|m| m.role == role);
                    let count = role_msgs.clone().count();
                    let tokens: usize = role_msgs.clone().map(|m| m.tokens).sum();
                    let bytes: usize = role_msgs.clone().map(|m| m.bytes).sum();
                    let color = role_color(role);
                    role_cards.push(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .p_2()
                            .rounded(theme.radius)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(color)
                                            .child(st(role)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(st(count.to_string())),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.foreground)
                                    .child(st(format!("~{tokens} tokens"))),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(format_size(bytes as u64))),
                            )
                            .into_any_element(),
                    );
                }
                let mut cards = role_cards.into_iter();
                let row1: Vec<AnyElement> = cards.by_ref().take(2).collect();
                let row2: Vec<AnyElement> = cards.collect();
                content = content.child(
                    v_flex()
                        .gap_2()
                        .child(h_flex().gap_2().children(row1))
                        .child(h_flex().gap_2().children(row2)),
                );

                if self.context_messages.is_empty() {
                    content = content.child(self.empty_state(
                        IconName::FileText,
                        tr.context_empty,
                        tr.context_empty_detail,
                        cx,
                    ));
                } else {
                    let mut ordered: Vec<(usize, &ContextMessage)> =
                        self.context_messages.iter().enumerate().collect();
                    ordered.sort_by(|(ia, a), (ib, b)| {
                        let ta = a.created_at.as_deref().unwrap_or("");
                        let tb = b.created_at.as_deref().unwrap_or("");
                        tb.cmp(ta).then_with(|| ib.cmp(ia))
                    });
                    for (_, msg) in ordered {
                        let color = role_color(&msg.role);
                        let is_long = context_preview_needs_expand(&msg.content);
                        let expanded = is_long && self.expanded_context_messages.contains(&msg.id);
                        let content_element = if msg.content.trim().is_empty() {
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(st(tr.context_empty_content))
                        } else if is_long && !expanded {
                            let single_line = msg.content.replace(['\n', '\r'], " ");
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.foreground)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(st(single_line))
                        } else {
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(st(msg.content.clone()))
                        };
                        let size_label = tf(
                            tr.context_msg_size,
                            &[&msg.tokens.to_string(), &format_size(msg.bytes as u64)],
                        );
                        let mut head = h_flex().items_center().gap_1().child(
                            div()
                                .text_xs()
                                .px_1p5()
                                .py_0p5()
                                .rounded(theme.radius)
                                .bg(color.opacity(0.12))
                                .text_color(color)
                                .child(st(msg.role.clone())),
                        );
                        if msg.hidden {
                            head = head.child(
                                div()
                                    .text_xs()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(theme.radius)
                                    .bg(theme.muted)
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.context_hidden)),
                            );
                        }
                        if let Some(ts) = &msg.created_at {
                            if !ts.is_empty() {
                                head = head.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(short_time(ts))),
                                );
                            }
                        }
                        let mut card = v_flex()
                            .id(SharedString::from(format!("context-msg-{}", msg.id)))
                            .test_support()
                            .gap_1()
                            .p_2()
                            .rounded(theme.radius)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .child(head)
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground)
                                    .child(st(size_label)),
                            )
                            .child(content_element);
                        if is_long {
                            let toggle_id = msg.id.clone();
                            card = card
                                .cursor_pointer()
                                .hover(|this| this.bg(theme.list_hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                    if !this.expanded_context_messages.remove(&toggle_id) {
                                        this.expanded_context_messages.insert(toggle_id.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(div().text_xs().text_color(theme.primary).child(st(
                                            if expanded {
                                                tr.context_collapse
                                            } else {
                                                tr.context_expand
                                            },
                                        )))
                                        .child(
                                            Icon::new(if expanded {
                                                IconName::ChevronUp
                                            } else {
                                                IconName::ChevronDown
                                            })
                                            .xsmall()
                                            .text_color(theme.primary),
                                        ),
                                );
                        }
                        content = content.child(card);
                    }
                }

                div()
                    .id("context-scroll")
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(content)
                    .into_any_element()
            }
            RightTab::Subagents => self.render_subagents_panel_body(cx),
            RightTab::Agent => {
                let mut content = v_flex().gap_3().p_3();
                let Some(agent) = self.conversation_agent() else {
                    content = content.child(self.empty_state(
                        IconName::Bot,
                        tr.agent_select_hint,
                        tr.agent_select_hint,
                        cx,
                    ));
                    return div()
                        .id("agent-panel-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(content)
                        .into_any_element();
                };
                let is_proxy = agent.is_proxy();
                let accent = if is_proxy {
                    theme.warning
                } else {
                    theme.primary
                };
                let icon = if is_proxy {
                    IconName::Network
                } else {
                    IconName::Bot
                };
                let kind_label = if is_proxy {
                    tr.agent_proxy_label
                } else {
                    tr.agent_managed_label
                };
                let name = display_agent_name(&agent, tr);
                let description = display_agent_desc(&agent, tr);
                let model_label = if !agent.model.trim().is_empty() {
                    agent.model.clone()
                } else {
                    self.selected_model()
                        .map(|m| format!("{} ({})", m.display_name, m.model))
                        .unwrap_or_else(|| tr.not_set.to_string())
                };

                content = content.child(
                    v_flex()
                        .gap_2()
                        .p_3()
                        .rounded(theme.radius_lg)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_xs()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .size(px(30.))
                                        .rounded(theme.radius)
                                        .bg(accent.opacity(0.12))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_shrink_0()
                                        .child(Icon::new(icon).small().text_color(accent)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.foreground)
                                        .text_ellipsis()
                                        .child(st(name)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_full()
                                        .bg(accent.opacity(0.12))
                                        .text_color(accent)
                                        .child(st(kind_label)),
                                )
                                .when(agent.is_builtin, |this| {
                                    this.child(
                                        div()
                                            .text_xs()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(theme.primary.opacity(0.12))
                                            .text_color(theme.primary)
                                            .child(st(tr.default_badge)),
                                    )
                                }),
                        )
                        .child(div().text_xs().text_color(theme.muted_foreground).child(st(
                            if description.trim().is_empty() {
                                tr.not_set.to_string()
                            } else {
                                description
                            },
                        ))),
                );

                let mut config = v_flex()
                    .id("agent-panel-config")
                    .test_support()
                    .gap_2()
                    .p_3()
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
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.agent_config)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(theme.muted)
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.agent_readonly)),
                            ),
                    )
                    .child(self.agent_config_row(tr.agent_type, kind_label.to_string(), cx))
                    .child(self.agent_config_row(tr.model, model_label, cx))
                    .child(self.agent_config_row(
                        tr.agent_max_turns,
                        agent.max_turns.to_string(),
                        cx,
                    ));
                if is_proxy {
                    config = config
                        .child(self.agent_config_row(
                            tr.agent_endpoint,
                            if agent.endpoint.trim().is_empty() {
                                tr.not_set.to_string()
                            } else {
                                agent.endpoint.clone()
                            },
                            cx,
                        ))
                        .child(self.agent_config_row(
                            tr.agent_remote_agent,
                            if agent.remote_agent.trim().is_empty() {
                                tr.not_set.to_string()
                            } else {
                                agent.remote_agent.clone()
                            },
                            cx,
                        ))
                        .child(self.agent_config_row(
                            tr.agent_api_key,
                            if agent.api_key.trim().is_empty() {
                                tr.not_set.to_string()
                            } else {
                                tr.configured.to_string()
                            },
                            cx,
                        ));
                }
                config = config.child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.agent_system_prompt)),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_xs()
                                .text_color(if agent.system_prompt.trim().is_empty() {
                                    theme.muted_foreground
                                } else {
                                    theme.foreground
                                })
                                .child(st(if agent.system_prompt.trim().is_empty() {
                                    tr.not_set.to_string()
                                } else {
                                    agent.system_prompt.clone()
                                })),
                        ),
                );
                content = content.child(config);

                let mcp_servers =
                    if self.conversation_mcp_agent_id.as_deref() == Some(agent.id.as_str()) {
                        self.conversation_mcp_servers.clone()
                    } else {
                        self.mcp_servers.clone()
                    };
                let mut mcp_groups: Vec<String> = mcp_servers
                    .iter()
                    .filter(|server| server.enabled)
                    .map(|server| mcp_group_name(&server.name))
                    .collect();
                mcp_groups.sort();
                mcp_groups.dedup();
                let mut mcp_box = v_flex()
                    .id("panel-agent-mcp")
                    .test_support()
                    .w_full()
                    .gap_1p5()
                    .px_2()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::SquareTerminal)
                                    .small()
                                    .text_color(theme.primary),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.foreground)
                                    .child(st(tr.mcp_tools)),
                            ),
                    );
                if mcp_groups.is_empty() {
                    mcp_box = mcp_box.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.not_set)),
                    );
                } else {
                    mcp_box = mcp_box.child(h_flex().w_full().flex_wrap().gap_1().children(
                        mcp_groups.into_iter().map(|group| {
                            div()
                                .text_xs()
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(theme.primary.opacity(0.12))
                                .text_color(theme.primary)
                                .child(st(group))
                                .into_any_element()
                        }),
                    ));
                }
                let resources = v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.muted_foreground)
                            .child(st(tr.agent_resources)),
                    )
                    .child(self.agent_readonly_row(
                        "panel-agent-skills",
                        IconName::BookOpen,
                        tr.nav_skills,
                        self.skills.len().to_string(),
                        cx,
                    ))
                    .child(self.agent_readonly_row(
                        "panel-agent-memory",
                        IconName::MemoryStick,
                        tr.nav_memory,
                        self.memories.len().to_string(),
                        cx,
                    ))
                    .child(mcp_box);
                content = content.child(resources);

                div()
                    .id("agent-panel-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(content)
                    .into_any_element()
            }
        };

        v_flex()
            .w(px(336.))
            .h_full()
            .flex_shrink_0()
            .rounded(px(16.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .shadow_sm()
            .overflow_hidden()
            .child(header)
            .child(body)
            .into_any_element()
    }
}
