use super::*;

impl MortenxApp {
    pub(super) fn render_mcp_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let servers = self.mcp_servers.clone();
        let scoped = self.nav_plane == NavPlane::Agents && self.selected_agent_id.is_some();
        let mut body = v_flex().w_full().gap_3();
        if servers.is_empty() {
            body = body.child(self.empty_state(
                IconName::SquareTerminal,
                tr.no_mcp_servers,
                if scoped {
                    tr.agent_no_mcp_detail
                } else {
                    tr.no_mcp_servers_detail
                },
                cx,
            ));
        } else {
            for server in servers {
                let mut env_keys = server.env.clone();
                env_keys.sort();
                let command_line = if server.args.is_empty() {
                    server.command.clone()
                } else {
                    format!("{} {}", server.command, server.args.join(" "))
                };
                let status_color = if server.enabled {
                    theme.success
                } else {
                    theme.muted_foreground
                };
                let mut card = v_flex()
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
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        Icon::new(IconName::SquareTerminal)
                                            .small()
                                            .text_color(theme.primary),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .child(st(server.name.clone())),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(theme.muted)
                                            .text_color(theme.muted_foreground)
                                            .child(st("stdio")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(theme.muted)
                                            .text_color(status_color)
                                            .child(st(if server.enabled {
                                                tr.enabled
                                            } else {
                                                tr.disabled
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.mcp_command)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.foreground)
                            .child(st(command_line)),
                    );
                if !env_keys.is_empty() {
                    card = card.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(format!("{}: {}", tr.mcp_env, env_keys.join(", ")))),
                    );
                }
                body = body.child(card);
            }
            body = body.child(div().text_xs().text_color(theme.muted_foreground).child(st(
                if scoped {
                    tr.mcp_note_scoped
                } else {
                    tr.mcp_note
                },
            )));
        }
        body.into_any_element()
    }

    pub(super) fn render_skills_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut body = v_flex().w_full().gap_3();
        if self.show_skill_form {
            let editing = self.editing_skill_name.is_some();
            let field = |label: &'static str, input: Entity<InputState>| {
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(label)),
                    )
                    .child(Input::new(&input).small())
                    .into_any_element()
            };
            let form =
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
                            .child(st(if editing {
                                tr.skill_edit
                            } else {
                                tr.create_skill
                            })),
                    )
                    .child(field(tr.agent_name, self.skill_name.clone()))
                    .child(field(tr.agent_description, self.skill_desc.clone()))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .child(div().flex_1().min_w_0().child(field(
                                tr.skill_license,
                                self.skill_license_input.clone(),
                            )))
                            .child(div().flex_1().min_w_0().child(field(
                                tr.skill_compatibility,
                                self.skill_compat_input.clone(),
                            ))),
                    )
                    .child(field(
                        tr.skill_allowed_tools,
                        self.skill_allowed_tools_input.clone(),
                    ))
                    .child(
                        Textarea::new(&self.skill_body)
                            .appearance(true)
                            .bordered(true)
                            .w_full(),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("cancel-skill")
                                    .ghost()
                                    .small()
                                    .label(tr.cancel)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.show_skill_form = false;
                                        this.editing_skill_name = None;
                                        this.clear_skill_form_inputs(window, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("create-skill")
                                    .primary()
                                    .small()
                                    .label(if editing { tr.save } else { tr.create })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.submit_skill(window, cx)
                                    })),
                            ),
                    );
            body = body.child(form);
        }

        let scoped = self.nav_plane == NavPlane::Agents && self.selected_agent_id.is_some();
        if self.skills.is_empty() {
            body = body.child(self.empty_state(
                IconName::BookOpen,
                tr.no_skills,
                if scoped {
                    tr.agent_no_skills_detail
                } else {
                    tr.no_skills_detail
                },
                cx,
            ));
        } else {
            for skill in self.skills.clone() {
                let selected = self
                    .selected_skill
                    .as_ref()
                    .map(|s| s.name == skill.name)
                    .unwrap_or(false);
                let skill_for_select = skill.clone();
                let name_for_delete = skill.name.clone();
                let allowed = if skill.allowed_tools.is_empty() {
                    tr.all_tools.to_string()
                } else {
                    skill.allowed_tools.join(", ")
                };
                let row = h_flex()
                    .w_full()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .rounded(theme.radius_lg)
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
                    .child(
                        div()
                            .id(SharedString::from(format!("skill-row-{}", skill.name)))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.selected_skill = Some(skill_for_select.clone());
                                cx.notify();
                            }))
                            .child(
                                v_flex()
                                    .gap_1()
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
                                                    .child(st(skill.name.clone())),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(theme.muted)
                                                    .text_color(theme.muted_foreground)
                                                    .child(st(format!("/{}", skill.name))),
                                            ),
                                    )
                                    .child(
                                        div().text_xs().text_color(theme.muted_foreground).child(
                                            st(if skill.description.is_empty() {
                                                tr.no_description.into()
                                            } else {
                                                skill.description.clone()
                                            }),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(st(tf(tr.allowed_tools, &[&allowed]))),
                                    ),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("edit-skill-{}", skill.name)))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Replace)
                            .tooltip(tr.skill_edit)
                            .on_click(cx.listener({
                                let skill = skill.clone();
                                move |this, _, window, cx| {
                                    this.open_skill_edit(skill.clone(), window, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("delete-skill-{}", skill.name)))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Delete)
                            .tooltip(tr.delete_skill)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                let agent_id = this.agent_scope_id();
                                this.commands
                                    .unbounded_send(WorkerCommand::DeleteSkill {
                                        agent_id,
                                        name: name_for_delete.clone(),
                                    })
                                    .ok();
                                if this
                                    .selected_skill
                                    .as_ref()
                                    .map(|s| s.name == name_for_delete)
                                    .unwrap_or(false)
                                {
                                    this.selected_skill = None;
                                }
                                cx.notify();
                            })),
                    );
                body = body.child(row);
            }
        }

        if let Some(skill) = self.selected_skill.clone() {
            body = body.child(
                v_flex()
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
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(st(tf(tr.skill_detail_title, &[&skill.name]))),
                            )
                            .child(
                                Button::new("close-skill-detail")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Close)
                                    .on_click(cx.listener(|this, _, _window, cx| {
                                        this.selected_skill = None;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(skill.description.clone())),
                    )
                    .when(!skill.license.trim().is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(format!("{}: {}", tr.skill_license, skill.license))),
                        )
                    })
                    .when(!skill.compatibility.trim().is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(format!(
                                    "{}: {}",
                                    tr.skill_compatibility, skill.compatibility
                                ))),
                        )
                    })
                    .when(
                        !skill.metadata.trim().is_empty() && skill.metadata.trim() != "{}",
                        |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(format!("{}: {}", tr.skill_metadata, skill.metadata))),
                            )
                        },
                    )
                    .child(
                        div()
                            .id("skill-body-scroll")
                            .max_h(px(360.))
                            .overflow_y_scrollbar()
                            .p_3()
                            .rounded(theme.radius)
                            .bg(theme.background)
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.foreground)
                                    .child(st(skill.body.clone())),
                            ),
                    ),
            );
        }

        body.into_any_element()
    }

    pub(super) fn render_memory_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut body = v_flex().w_full().gap_3();
        let add_form = v_flex()
            .gap_2()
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
                    .child(st(tr.add_memory)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().child(Input::new(&self.memory_input).small()))
                    .child(
                        div()
                            .w(px(150.))
                            .child(Input::new(&self.memory_category).small()),
                    )
                    .child(
                        Button::new("add-memory")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.add)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit_memory(window, cx)),
                            ),
                    ),
            );
        body = body.child(add_form);
        body = body.child(
            h_flex().items_center().gap_2().child(
                div().flex_1().child(
                    Input::new(&self.memory_query)
                        .small()
                        .cleanable(true)
                        .prefix(
                            Icon::new(IconName::Search)
                                .small()
                                .text_color(theme.muted_foreground),
                        ),
                ),
            ),
        );

        let scoped = self.nav_plane == NavPlane::Agents && self.selected_agent_id.is_some();
        if self.memories.is_empty() {
            body = body.child(self.empty_state(
                IconName::MemoryStick,
                tr.no_memories,
                if scoped {
                    tr.agent_no_memories_detail
                } else {
                    tr.no_memories_detail
                },
                cx,
            ));
        } else {
            for memory in self.memories.clone() {
                let id = memory.id.clone();
                body = body.child(
                    h_flex()
                        .items_start()
                        .gap_3()
                        .p_3()
                        .rounded(theme.radius_lg)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(theme.border)
                        .shadow_xs()
                        .child(
                            Icon::new(IconName::MemoryStick)
                                .small()
                                .text_color(theme.primary),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(theme.foreground)
                                        .child(st(memory.content.clone())),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .when_some(memory.category.clone(), |this, cat| {
                                            this.child(
                                                div()
                                                    .text_xs()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(theme.muted)
                                                    .text_color(theme.muted_foreground)
                                                    .child(st(cat)),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(st(short_time(&memory.created_at))),
                                        ),
                                ),
                        )
                        .child(
                            Button::new(SharedString::from(format!("delete-memory-{id}")))
                                .ghost()
                                .xsmall()
                                .icon(IconName::Delete)
                                .tooltip(tr.delete_memory)
                                .on_click(cx.listener(move |this, _, _window, cx| {
                                    let agent_id = this.agent_scope_id();
                                    this.commands
                                        .unbounded_send(WorkerCommand::DeleteMemory {
                                            agent_id,
                                            id: id.clone(),
                                        })
                                        .ok();
                                    cx.notify();
                                })),
                        ),
                );
            }
        }

        body.into_any_element()
    }
}
