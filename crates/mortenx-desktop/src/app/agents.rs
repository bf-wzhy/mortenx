use super::*;

impl MortenxApp {
    pub(super) fn render_agent_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let active = self.agent_tab;

        let tabs = h_flex()
            .items_center()
            .gap_1()
            .p_0p5()
            .rounded(theme.radius)
            .bg(theme.muted)
            .child(
                Button::new("agent-tab-agents")
                    .small()
                    .when(active == AgentTab::Agents, |b| b.primary())
                    .when(active != AgentTab::Agents, |b| b.ghost())
                    .icon(IconName::Bot)
                    .label(tr.agent_tab_agents)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Agents, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-skills")
                    .small()
                    .when(active == AgentTab::Skills, |b| b.primary())
                    .when(active != AgentTab::Skills, |b| b.ghost())
                    .icon(IconName::BookOpen)
                    .label(tr.nav_skills)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Skills, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-knowledge")
                    .small()
                    .when(active == AgentTab::Knowledge, |b| b.primary())
                    .when(active != AgentTab::Knowledge, |b| b.ghost())
                    .icon(IconName::HardDrive)
                    .label(tr.nav_knowledge_base)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.open_agent_tab(AgentTab::Knowledge, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-memory")
                    .small()
                    .when(active == AgentTab::Memory, |b| b.primary())
                    .when(active != AgentTab::Memory, |b| b.ghost())
                    .icon(IconName::MemoryStick)
                    .label(tr.nav_memory)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Memory, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-mcp")
                    .small()
                    .when(active == AgentTab::Mcp, |b| b.primary())
                    .when(active != AgentTab::Mcp, |b| b.ghost())
                    .icon(IconName::SquareTerminal)
                    .label("MCP")
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Mcp, cx);
                    })),
            )
            .child(
                Button::new("agent-tab-sessions")
                    .small()
                    .when(active == AgentTab::Sessions, |b| b.primary())
                    .when(active != AgentTab::Sessions, |b| b.ghost())
                    .icon(IconName::Inbox)
                    .label(tr.agent_tab_sessions)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.select_agent_tab(AgentTab::Sessions, cx);
                    })),
            );

        let header = self.page_header(
            tr.agent_title,
            tr.agent_subtitle,
            IconName::Bot,
            tabs.into_any_element(),
            cx,
        );

        if active == AgentTab::Sessions {
            if self.nav_plane == NavPlane::Agents {
                let body = self.render_agent_sessions_body(cx);
                return v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(header)
                    .child(
                        div()
                            .id("agent-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .child(h_flex().w_full().justify_center().child(
                                v_flex().w_full().max_w(px(1040.)).gap_4().p_6().child(body),
                            )),
                    )
                    .into_any_element();
            }
            return self.render_chat(cx);
        }

        let mut actions = h_flex().items_center().gap_2();
        let has_actions = match active {
            AgentTab::Agents => {
                actions = actions
                    .child(
                        Button::new("discover-acp")
                            .outline()
                            .small()
                            .icon(IconName::Search)
                            .label(tr.discover_acp)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.discover_acp_agents(cx);
                            })),
                    )
                    .child(
                        Button::new("refresh-agents")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .tooltip(tr.agent_refresh)
                            .accessibility_label(tr.agent_refresh)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.commands
                                    .unbounded_send(WorkerCommand::RefreshAgents)
                                    .ok();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("new-agent")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.agent_new)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_agent_create("managed", window, cx);
                            })),
                    );
                true
            }
            AgentTab::Skills => {
                actions = actions
                    .child(
                        Button::new("refresh-skills")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .tooltip(tr.refresh_skills)
                            .accessibility_label(tr.refresh_skills)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                let agent_id = this.agent_scope_id();
                                this.commands
                                    .unbounded_send(WorkerCommand::RefreshSkills { agent_id })
                                    .ok();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("new-skill")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.new_skill)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_skill_create(window, cx)
                            })),
                    );
                true
            }
            AgentTab::Knowledge => {
                actions = actions
                    .child(
                        Button::new("refresh-knowledge-bases")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .tooltip(tr.knowledge_title)
                            .accessibility_label(tr.knowledge_title)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.commands
                                    .unbounded_send(WorkerCommand::RefreshKnowledgeBases)
                                    .ok();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("new-knowledge-base")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.new_knowledge_base)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show_knowledge_form = !this.show_knowledge_form;
                                if this.show_knowledge_form {
                                    this.kb_name_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                    this.kb_desc_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                }
                                cx.notify();
                            })),
                    );
                true
            }
            AgentTab::Memory => {
                actions = actions.child(
                    Button::new("refresh-memory")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_memories)
                        .accessibility_label(tr.refresh_memories)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.memory_query_text.clear();
                            let agent_id = this.agent_scope_id();
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshMemory { agent_id })
                                .ok();
                            cx.notify();
                        })),
                );
                true
            }
            AgentTab::Mcp => {
                actions = actions.child(
                    Button::new("refresh-mcp")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_mcp)
                        .accessibility_label(tr.refresh_mcp)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            let agent_id = this.agent_scope_id();
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshMcp { agent_id })
                                .ok();
                            cx.notify();
                        })),
                );
                true
            }
            AgentTab::Sessions => unreachable!(),
        };

        let body = match active {
            AgentTab::Agents => self.render_agents_body(cx),
            AgentTab::Skills => self.render_skills_body(cx),
            AgentTab::Knowledge => self.render_knowledge_body(cx),
            AgentTab::Memory => self.render_memory_body(cx),
            AgentTab::Mcp => self.render_mcp_body(cx),
            AgentTab::Sessions => unreachable!(),
        };

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("agent-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(
                        h_flex().w_full().justify_center().child(
                            v_flex()
                                .w_full()
                                .max_w(px(1040.))
                                .gap_3()
                                .p_6()
                                .when(has_actions, |this| {
                                    this.child(h_flex().w_full().justify_end().child(actions))
                                })
                                .child(body),
                        ),
                    ),
            )
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn agent_type_option(
        &self,
        id: &'static str,
        kind: &'static str,
        label: &'static str,
        desc: &'static str,
        selected: bool,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let icon = if kind == "proxy" {
            IconName::Network
        } else {
            IconName::Bot
        };
        h_flex()
            .id(id)
            .test_support()
            .flex_1()
            .min_w_0()
            .items_start()
            .gap_2()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(if selected {
                color.opacity(0.12)
            } else {
                theme.colors.list
            })
            .border_1()
            .border_color(if selected { color } else { theme.border })
            .cursor_pointer()
            .hover(|this| this.bg(theme.list_hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.agent_form_kind = kind.to_string();
                this.error_banner = None;
                cx.notify();
            }))
            .child(
                div()
                    .size(px(30.))
                    .rounded(theme.radius)
                    .bg(color.opacity(0.15))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(Icon::new(icon).small().text_color(color)),
            )
            .child(
                v_flex()
                    .gap_0p5()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(st(label)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(desc)),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_agent_sessions_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let selected = self
            .selected_agent_id
            .as_ref()
            .and_then(|id| self.agents.iter().find(|a| &a.id == id).cloned());
        let Some(agent) = selected else {
            return self.empty_state(
                IconName::Inbox,
                tr.agent_select_hint,
                tr.agent_sessions_hint,
                cx,
            );
        };
        let is_builtin = agent.is_builtin;
        let threads: Vec<ThreadSummary> = self
            .threads
            .iter()
            .filter(|t| match t.agent_id.as_deref() {
                Some(id) => id == agent.id.as_str(),
                None => is_builtin,
            })
            .cloned()
            .collect();
        let mut body = v_flex().w_full().gap_3();
        let agent_for_new = agent.clone();
        body = body.child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    v_flex()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(st(display_agent_name(&agent, tr))),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.agent_sessions_hint)),
                        ),
                )
                .child(
                    Button::new("agent-sessions-new")
                        .primary()
                        .small()
                        .icon(IconName::Plus)
                        .label(tr.new_chat)
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            this.start_chat_with_agent(agent_for_new.clone(), cx);
                        })),
                ),
        );
        if threads.is_empty() {
            body = body.child(self.empty_state(
                IconName::Inbox,
                tr.no_conversations,
                tr.agent_sessions_hint,
                cx,
            ));
            return body.into_any_element();
        }
        for thread in threads {
            let tid = thread.id.clone();
            body = body.child(
                h_flex()
                    .id(SharedString::from(format!("agent-session-{}", thread.id)))
                    .test_support()
                    .role(Role::Button)
                    .w_full()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2p5()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.select_thread(tid.clone(), cx);
                    }))
                    .child(Icon::new(IconName::Inbox).small().text_color(theme.primary))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.foreground)
                                    .text_ellipsis()
                                    .child(st(display_thread_title(&thread.title, tr))),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(short_time(&thread.updated_at))),
                            ),
                    )
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .small()
                            .text_color(theme.muted_foreground),
                    ),
            );
        }
        body.into_any_element()
    }

    pub(super) fn render_agent_resource_pickers(
        &mut self,
        theme: &Theme,
        tr: &'static Messages,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut pickers = v_flex().gap_3();
        let mut skill_picker = v_flex()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.agent_skills)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.agent_select_skills_hint)),
            );
        if self.skills.is_empty() {
            skill_picker = skill_picker.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.no_skills)),
            );
        } else {
            let mut skill_row = h_flex().flex_wrap().gap_2();
            for skill in self.skills.clone() {
                let selected = self.agent_selected_skills.contains(&skill.name);
                let name_for_click = skill.name.clone();
                skill_row = skill_row.child(
                    Button::new(SharedString::from(format!("agent-skill-{}", skill.name)))
                        .xsmall()
                        .when(selected, |b| b.primary())
                        .when(!selected, |b| b.outline())
                        .label(skill.name.clone())
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            if !this.agent_selected_skills.insert(name_for_click.clone()) {
                                this.agent_selected_skills.remove(&name_for_click);
                            }
                            cx.notify();
                        })),
                );
            }
            skill_picker = skill_picker.child(skill_row);
        }
        pickers = pickers.child(skill_picker);

        let mut kb_picker = v_flex()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.agent_knowledge_bases)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.agent_select_kb_hint)),
            );
        if self.knowledge_bases.is_empty() {
            kb_picker = kb_picker.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.no_knowledge_bases)),
            );
        } else {
            let mut kb_row = h_flex().flex_wrap().gap_2();
            for kb in self.knowledge_bases.clone() {
                let selected = self.agent_selected_knowledge.contains(&kb.id);
                let id_for_click = kb.id.clone();
                kb_row = kb_row.child(
                    Button::new(SharedString::from(format!("agent-kb-{}", kb.id)))
                        .xsmall()
                        .when(selected, |b| b.primary())
                        .when(!selected, |b| b.outline())
                        .label(kb.name.clone())
                        .on_click(cx.listener(move |this, _, _window, cx| {
                            if !this.agent_selected_knowledge.insert(id_for_click.clone()) {
                                this.agent_selected_knowledge.remove(&id_for_click);
                            }
                            cx.notify();
                        })),
                );
            }
            kb_picker = kb_picker.child(kb_row);
        }
        pickers = pickers.child(kb_picker);
        pickers.into_any_element()
    }

    pub(super) fn render_acp_candidates_section(
        &mut self,
        theme: &Theme,
        tr: &'static Messages,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.discovering_acp || !self.acp_candidates.is_empty() {
            let mut section = v_flex()
                .gap_2()
                .p_4()
                .rounded(theme.radius_lg)
                .bg(theme.colors.list)
                .border_1()
                .border_color(theme.border)
                .shadow_xs()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(IconName::Network)
                                .small()
                                .text_color(theme.primary),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(st(tr.acp_candidates)),
                        ),
                );
            if self.discovering_acp {
                section = section.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(st("…")),
                );
            } else if self.acp_candidates.is_empty() {
                section = section.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(st(tr.no_acp_candidates)),
                );
            }
            for candidate in self.acp_candidates.clone() {
                let add_candidate = candidate.clone();
                let status_color = if candidate.available {
                    theme.success
                } else {
                    theme.muted_foreground
                };
                let mut row = h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .p_2()
                    .rounded(theme.radius)
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        v_flex()
                            .gap_0p5()
                            .min_w_0()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(theme.foreground)
                                            .child(st(candidate.name.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(status_color.opacity(0.12))
                                            .text_color(status_color)
                                            .child(st(if candidate.available {
                                                tr.acp_available
                                            } else {
                                                tr.acp_unavailable
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.muted_foreground)
                                    .child(st(if candidate.executable.trim().is_empty() {
                                        candidate.command.clone()
                                    } else {
                                        candidate.executable.clone()
                                    })),
                            )
                            .when(!candidate.agent_info.trim().is_empty(), |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(candidate.agent_info.clone())),
                                )
                            })
                            .when_some(candidate.error.clone(), |this, err| {
                                this.child(
                                    div().text_xs().text_color(theme.danger).child(st(err)),
                                )
                            }),
                    );
                if candidate.available {
                    row = row.child(
                        Button::new(SharedString::from(format!("add-acp-{}", candidate.name)))
                            .primary()
                            .xsmall()
                            .label(tr.add_acp_proxy)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.add_acp_candidate(add_candidate.clone(), cx);
                            })),
                    );
                }
                section = section.child(row);
            }
            return Some(section.into_any_element());
        }
        None    }

    pub(super) fn render_agent_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let is_proxy = self.agent_form_kind == "proxy";
        let editing = self.editing_agent_id.is_some();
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
        let kind_desc = if is_proxy {
            tr.agent_proxy_desc
        } else {
            tr.agent_managed_desc
        };
        let mut form = v_flex()
            .id(if is_proxy {
                "agent-form-proxy"
            } else {
                "agent-form-managed"
            })
            .test_support()
            .w_full()
            .gap_3()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(accent.opacity(0.05))
            .border_1()
            .border_color(accent)
            .shadow_xs()
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_start()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(34.))
                                    .rounded(theme.radius)
                                    .bg(accent.opacity(0.15))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(Icon::new(icon).small().text_color(accent)),
                            )
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .min_w_0()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.foreground)
                                                    .child(st(if editing {
                                                        tr.agent_form_edit
                                                    } else {
                                                        tr.agent_form_new
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(accent.opacity(0.15))
                                                    .text_color(accent)
                                                    .child(st(kind_label)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(st(kind_desc)),
                                    ),
                            ),
                    )
                    .child(
                        Button::new("cancel-agent-form")
                            .ghost()
                            .small()
                            .label(tr.cancel)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_agent_form(window, cx);
                            })),
                    ),
            );

        if !editing {
            form = form.child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.agent_type)),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(self.agent_type_option(
                                "agent-type-managed",
                                "managed",
                                tr.agent_managed_label,
                                tr.agent_managed_desc,
                                !is_proxy,
                                theme.primary,
                                cx,
                            ))
                            .child(self.agent_type_option(
                                "agent-type-proxy",
                                "proxy",
                                tr.agent_proxy_label,
                                tr.agent_proxy_desc,
                                is_proxy,
                                theme.warning,
                                cx,
                            )),
                    ),
            );
        }

        form = form
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.agent_name)),
                    )
                    .child(
                        Input::new(&self.agent_name_input)
                            .id("agent-name-input")
                            .small(),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.agent_description)),
                    )
                    .child(
                        Input::new(&self.agent_desc_input)
                            .id("agent-description-input")
                            .small(),
                    ),
            );

        if is_proxy {
            form = form
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.agent_endpoint)),
                        )
                        .child(
                            Input::new(&self.agent_endpoint_input)
                                .id("agent-endpoint-input")
                                .small(),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(tr.agent_remote_agent)),
                                )
                                .child(
                                    Input::new(&self.agent_remote_agent_input)
                                        .id("agent-remote-agent-input")
                                        .small(),
                                ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(tr.agent_api_key)),
                                )
                                .child(
                                    Input::new(&self.agent_api_key_input)
                                        .id("agent-api-key-input")
                                        .small(),
                                ),
                        ),
                );
        } else {
            form = form
                .child(
                    h_flex()
                        .w_full()
                        .gap_3()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(tr.model)),
                                )
                                .child(
                                    Input::new(&self.agent_model_input)
                                        .id("agent-model-input")
                                        .small(),
                                ),
                        )
                        .child(
                            v_flex()
                                .w(px(160.))
                                .flex_shrink_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(tr.agent_max_turns)),
                                )
                                .child(
                                    Input::new(&self.agent_max_turns_input)
                                        .id("agent-max-turns-input")
                                        .small(),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.agent_system_prompt)),
                        )
                        .child(
                            Textarea::new(&self.agent_system_prompt_input)
                                .accessibility_id("agent-system-prompt-input")
                                .appearance(true)
                                .bordered(true)
                                .w_full(),
                        ),
                );
        }

        form = form.child(self.render_agent_resource_pickers(&theme, tr, cx));

        form = form.child(
            h_flex().justify_end().child(
                Button::new("submit-agent")
                    .primary()
                    .small()
                    .icon(IconName::Check)
                    .label(if editing { tr.save } else { tr.create })
                    .on_click(
                        cx.listener(|this, _, window, cx| this.submit_agent_form(window, cx)),
                    ),
            ),
        );
        form.into_any_element()
    }

    pub(super) fn render_agents_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut body = v_flex().w_full().gap_3();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }

        if let Some(section) = self.render_acp_candidates_section(&theme, tr, cx) {
            body = body.child(section);
        }


        if self.show_agent_form {
            let form = self.render_agent_form(cx);
            body = body.child(form);
        }

        if !self.show_agent_form && self.agents.is_empty() {
            body = body.child(self.empty_state(
                IconName::Bot,
                tr.agents_empty,
                tr.agents_empty_detail,
                cx,
            ));
        } else if !self.show_agent_form {
            let selected_agent = self
                .selected_agent_id
                .as_ref()
                .and_then(|id| self.agents.iter().find(|a| &a.id == id).cloned())
                .or_else(|| {
                    self.agents
                        .iter()
                        .find(|a| a.is_builtin)
                        .or_else(|| self.agents.first())
                        .cloned()
                });
            if selected_agent.is_none() {
                body = body.child(self.empty_state(
                    IconName::Bot,
                    tr.agent_select_hint,
                    tr.agent_select_hint,
                    cx,
                ));
            }
            for agent in selected_agent.into_iter() {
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
                let delete_id = agent.id.clone();
                let agent_for_edit = agent.clone();
                let mut card = v_flex()
                    .id(SharedString::from(format!("agent-row-{}", agent.id)))
                    .test_support()
                    .w_full()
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
                            .items_start()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(34.))
                                    .rounded(theme.radius)
                                    .bg(accent.opacity(0.12))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .child(Icon::new(icon).small().text_color(accent)),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        h_flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(theme.foreground)
                                                    .text_ellipsis()
                                                    .child(st(display_agent_name(&agent, tr))),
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
                                                        .bg(theme.primary.opacity(0.15))
                                                        .text_color(theme.primary)
                                                        .child(st(tr.default_badge)),
                                                )
                                            }),
                                    )
                                    .child({
                                        let updated =
                                            tf(tr.updated_at, &[&short_time(&agent.updated_at)]);
                                        let description = display_agent_desc(&agent, tr);
                                        let description = description.trim();
                                        div().text_xs().text_color(theme.muted_foreground).child(
                                            st(if description.is_empty() {
                                                updated
                                            } else {
                                                format!("{description} · {updated}")
                                            }),
                                        )
                                    }),
                            )
                            .when(!agent.is_builtin, |this| {
                                this.child(
                                    h_flex()
                                        .items_center()
                                        .gap_1()
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "edit-agent-{}",
                                                agent.id
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Replace)
                                            .tooltip(tr.agent_edit)
                                            .accessibility_label(tr.agent_edit)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.open_agent_edit(
                                                    agent_for_edit.clone(),
                                                    window,
                                                    cx,
                                                );
                                            })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "delete-agent-{}",
                                                agent.id
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Delete)
                                            .tooltip(tr.agent_delete)
                                            .accessibility_label(tr.agent_delete)
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.delete_agent(delete_id.clone(), cx);
                                            })),
                                        ),
                                )
                            }),
                    );
                let detail_line = if is_proxy {
                    let endpoint = if agent.endpoint.trim().is_empty() {
                        "-".to_string()
                    } else {
                        agent.endpoint.clone()
                    };
                    let remote = if agent.remote_agent.trim().is_empty() {
                        "-".to_string()
                    } else {
                        agent.remote_agent.clone()
                    };
                    let key_state = if agent.api_key.trim().is_empty() {
                        tr.not_set
                    } else {
                        tr.configured
                    };
                    format!(
                        "{}: {} · {}: {} · {}: {}",
                        tr.agent_endpoint,
                        endpoint,
                        tr.agent_remote_agent,
                        remote,
                        tr.agent_api_key,
                        key_state
                    )
                } else {
                    let model = if agent.model.trim().is_empty() {
                        "-".to_string()
                    } else {
                        agent.model.clone()
                    };
                    format!(
                        "{}: {} · {}: {}",
                        tr.model, model, tr.agent_max_turns, agent.max_turns
                    )
                };
                card = card.child(
                    div()
                        .text_xs()
                        .font_family(theme.mono_font_family.clone())
                        .text_color(theme.muted_foreground)
                        .child(st(detail_line)),
                );
                body = body.child(card);
            }
        }
        body.into_any_element()
    }
}
