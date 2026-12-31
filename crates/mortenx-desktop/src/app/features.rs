use super::*;

impl MortenxApp {
    pub(super) fn pause_run(&mut self, cx: &mut Context<Self>) {
        if let Some(run_id) = self.active_run_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::PauseRun { run_id })
                .ok();
            self.is_paused = true;
            self.run_status = "paused".into();
            cx.notify();
        }
    }

    pub(super) fn resume_run(&mut self, cx: &mut Context<Self>) {
        if let Some(run_id) = self.active_run_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::ResumeRun { run_id })
                .ok();
            self.is_paused = false;
            self.run_status = "running".into();
            cx.notify();
        }
    }

    pub(super) fn resolve_approval(
        &mut self,
        approval_id: String,
        approved: bool,
        cx: &mut Context<Self>,
    ) {
        self.commands
            .unbounded_send(WorkerCommand::ResolveApproval {
                approval_id,
                approved,
            })
            .ok();
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn approve_all_approvals(&mut self, cx: &mut Context<Self>) {
        let run_id = self
            .active_run_id
            .clone()
            .or_else(|| self.pending_approvals.first().map(|a| a.run_id.clone()));
        if let Some(run_id) = run_id {
            self.commands
                .unbounded_send(WorkerCommand::ApproveAllApprovals { run_id })
                .ok();
            self.error_banner = None;
            cx.notify();
        }
    }

    pub(super) fn submit_auth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tr = messages(self.lang);
        let password = self.auth_password_input.read(cx).value().to_string();
        if password.trim().is_empty() {
            self.error_banner = Some(tr.auth_required_fields.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        match self.auth_mode {
            AuthMode::Login => {
                let identifier = self
                    .auth_identifier_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_string();
                if identifier.is_empty() {
                    self.error_banner = Some(tr.auth_required_fields.into());
                    self.notice_banner = None;
                    cx.notify();
                    return;
                }
                self.commands
                    .unbounded_send(WorkerCommand::Login {
                        identifier,
                        password,
                    })
                    .ok();
                self.auth_password_input
                    .update(cx, |s, cx| s.clean(window, cx));
            }
            AuthMode::Register => {
                let username = self
                    .auth_identifier_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_string();
                let email = self.auth_email_input.read(cx).value().trim().to_string();
                if username.is_empty() || email.is_empty() {
                    self.error_banner = Some(tr.auth_required_fields.into());
                    self.notice_banner = None;
                    cx.notify();
                    return;
                }
                let display_name = self
                    .auth_display_name_input
                    .read(cx)
                    .value()
                    .trim()
                    .to_string();
                self.commands
                    .unbounded_send(WorkerCommand::Register {
                        username,
                        email,
                        password,
                        display_name: if display_name.is_empty() {
                            None
                        } else {
                            Some(display_name)
                        },
                    })
                    .ok();
                self.auth_password_input
                    .update(cx, |s, cx| s.clean(window, cx));
            }
        }
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn logout(&mut self, cx: &mut Context<Self>) {
        self.commands.unbounded_send(WorkerCommand::Logout).ok();
        self.notice_banner = None;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn discover_acp_agents(&mut self, cx: &mut Context<Self>) {
        self.discovering_acp = true;
        self.error_banner = None;
        self.notice_banner = None;
        self.commands
            .unbounded_send(WorkerCommand::DiscoverAcpAgents)
            .ok();
        cx.notify();
    }

    pub(super) fn add_acp_candidate(&mut self, candidate: AcpCandidateItem, cx: &mut Context<Self>) {
        let command = if candidate.executable.trim().is_empty() {
            candidate.command.clone()
        } else {
            candidate.executable.clone()
        };
        self.commands
            .unbounded_send(WorkerCommand::CreateAgent {
                name: candidate.name.clone(),
                description: "ACP proxy agent".into(),
                kind: "proxy".into(),
                config: serde_json::json!({
                    "protocol": "acp",
                    "command": command,
                    "args": candidate.args,
                    "env": {},
                }),
            })
            .ok();
        self.notice_banner = Some(tf(messages(self.lang).acp_added, &[&candidate.name]));
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn clear_skill_form_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let empty = "";
        self.skill_name
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_desc
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_license_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_compat_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_allowed_tools_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.skill_body
            .update(cx, |s, cx| s.set_value(empty, window, cx));
    }

    pub(super) fn open_skill_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing_skill_name = None;
        self.clear_skill_form_inputs(window, cx);
        self.show_skill_form = true;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn open_skill_edit(
        &mut self,
        skill: SkillInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_skill_name = Some(skill.name.clone());
        self.skill_name
            .update(cx, |s, cx| s.set_value(skill.name.clone(), window, cx));
        self.skill_desc.update(cx, |s, cx| {
            s.set_value(skill.description.clone(), window, cx)
        });
        self.skill_license_input
            .update(cx, |s, cx| s.set_value(skill.license.clone(), window, cx));
        self.skill_compat_input.update(cx, |s, cx| {
            s.set_value(skill.compatibility.clone(), window, cx)
        });
        self.skill_allowed_tools_input.update(cx, |s, cx| {
            s.set_value(skill.allowed_tools.join(", "), window, cx)
        });
        self.skill_body
            .update(cx, |s, cx| s.set_value(skill.body.clone(), window, cx));
        self.show_skill_form = true;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn submit_knowledge_base(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.kb_name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error_banner = Some(messages(self.lang).kb_name_required.into());
            cx.notify();
            return;
        }
        let description = self.kb_desc_input.read(cx).value().trim().to_string();
        self.commands
            .unbounded_send(WorkerCommand::CreateKnowledgeBase { name, description })
            .ok();
        self.kb_name_input.update(cx, |s, cx| s.clean(window, cx));
        self.kb_desc_input.update(cx, |s, cx| s.clean(window, cx));
        self.show_knowledge_form = false;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn delete_knowledge_base(&mut self, id: String, cx: &mut Context<Self>) {
        if self.active_knowledge_id.as_deref() == Some(id.as_str()) {
            self.active_knowledge_id = None;
            self.knowledge_files.clear();
            self.knowledge_preview = None;
        }
        self.commands
            .unbounded_send(WorkerCommand::DeleteKnowledgeBase { id })
            .ok();
        cx.notify();
    }

    pub(super) fn select_knowledge_base(&mut self, id: String, cx: &mut Context<Self>) {
        self.active_knowledge_id = Some(id.clone());
        self.knowledge_files.clear();
        self.knowledge_preview = None;
        self.commands
            .unbounded_send(WorkerCommand::RefreshKnowledgeFiles {
                knowledge_base_id: id,
            })
            .ok();
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn submit_knowledge_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kb_id) = self.active_knowledge_id.clone() else {
            return;
        };
        let path = self.kb_file_path_input.read(cx).value().trim().to_string();
        if path.is_empty() {
            self.error_banner = Some(messages(self.lang).kb_file_path_required.into());
            cx.notify();
            return;
        }
        let content = self.kb_file_content.read(cx).value().to_string();
        self.commands
            .unbounded_send(WorkerCommand::AddKnowledgeFile {
                knowledge_base_id: kb_id,
                path,
                content,
            })
            .ok();
        self.kb_file_path_input
            .update(cx, |s, cx| s.clean(window, cx));
        self.kb_file_content.update(cx, |s, cx| s.clean(window, cx));
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn pick_knowledge_file(&mut self, cx: &mut Context<Self>) {
        if let Some(kb_id) = self.active_knowledge_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::PickKnowledgeFile {
                    knowledge_base_id: kb_id,
                })
                .ok();
            self.error_banner = None;
            cx.notify();
        }
    }

    pub(super) fn delete_knowledge_file(&mut self, path: String, cx: &mut Context<Self>) {
        if let Some(kb_id) = self.active_knowledge_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::DeleteKnowledgeFile {
                    knowledge_base_id: kb_id,
                    path,
                })
                .ok();
            self.error_banner = None;
            cx.notify();
        }
    }

    pub(super) fn open_knowledge_file(&mut self, path: String, cx: &mut Context<Self>) {
        if let Some(kb_id) = self.active_knowledge_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::ReadKnowledgeFile {
                    knowledge_base_id: kb_id,
                    path,
                })
                .ok();
            cx.notify();
        }
    }

    pub(super) fn render_subagents_panel_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);

        let mut content = v_flex().gap_3().p_3();
        if self.subagents.is_empty() {
            content = content.child(self.empty_state(
                IconName::Bot,
                tr.subagents_empty,
                tr.subagents_empty_detail,
                cx,
            ));
        }
        for sub in self.subagents.clone() {
            let running = sub.status == "running";
            let status_text = if running {
                tr.subagent_running
            } else if sub.status == "success" {
                tr.subagent_done
            } else {
                tr.subagent_failed
            };
            let color = if running {
                theme.warning
            } else if sub.status == "success" {
                theme.success
            } else {
                theme.danger
            };
            let mut card = v_flex()
                .id(SharedString::from(format!("subagent-{}", sub.id)))
                .gap_1()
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
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(st(if sub.description.trim().is_empty() {
                                    sub.task.chars().take(60).collect::<String>()
                                } else {
                                    sub.description.clone()
                                })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(color.opacity(0.15))
                                .text_color(color)
                                .child(st(status_text.to_string())),
                        ),
                );
            if !sub.task.trim().is_empty() {
                card = card.child(
                    v_flex()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.subagent_task)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.foreground)
                                .child(st(sub.task.clone())),
                        ),
                );
            }
            if let Some(report) = &sub.report {
                if !report.trim().is_empty() {
                    card = card.child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.subagent_report)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .child(st(report.clone())),
                            ),
                    );
                }
            }
            if let Some(err) = &sub.error {
                card = card
                    .child(div().text_xs().text_color(theme.danger).child(st(err.clone())));
            }
            if sub.reclaimed {
                card = card.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(st(tr.subagent_reclaimed)),
                );
            }
            content = content.child(card);
        }
        div()
            .id("subagents-panel-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(content)
            .into_any_element()
    }

    pub(super) fn render_pending_approvals(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.pending_approvals.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let approvals = self.pending_approvals.clone();
        let mut panel = v_flex()
            .gap_2()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(theme.warning.opacity(0.08))
            .border_1()
            .border_color(theme.warning)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::CircleAlert)
                                    .small()
                                    .text_color(theme.warning),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(st(tf(
                                        tr.approval_queue,
                                        &[&approvals.len().to_string()],
                                    ))),
                            ),
                    )
                    .child(
                        Button::new("approve-all")
                            .primary()
                            .small()
                            .icon(IconName::Check)
                            .label(tr.approve_all)
                            .on_click(
                                cx.listener(|this, _, _window, cx| this.approve_all_approvals(cx)),
                            ),
                    ),
            );
        for approval in approvals {
            let approve_id = approval.approval_id.clone();
            let deny_id = approval.approval_id.clone();
            panel = panel.child(
                v_flex()
                    .gap_1()
                    .p_2()
                    .rounded(theme.radius)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .child(st(tf(tr.approval_tool, &[&approval.tool]))),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(theme.mono_font_family.clone())
                                            .text_color(theme.muted_foreground)
                                            .child(st(approval.arguments.clone())),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "approve-{}",
                                            approval.approval_id
                                        )))
                                        .primary()
                                        .xsmall()
                                        .label(tr.approve)
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.resolve_approval(approve_id.clone(), true, cx)
                                        })),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "deny-{}",
                                            approval.approval_id
                                        )))
                                        .outline()
                                        .xsmall()
                                        .label(tr.deny)
                                        .on_click(cx.listener(move |this, _, _window, cx| {
                                            this.resolve_approval(deny_id.clone(), false, cx)
                                        })),
                                    ),
                            ),
                    ),
            );
        }
        Some(
            h_flex()
                .flex_shrink_0()
                .justify_center()
                .px_6()
                .pt_3()
                .child(div().w_full().max_w(px(940.)).child(panel))
                .into_any_element(),
        )
    }

    pub(super) fn render_account_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.account_title,
            tr.account_subtitle,
            IconName::User,
            div().into_any_element(),
            cx,
        );
        let mut body = v_flex().w_full().max_w(px(760.)).gap_3().p_6();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        if let Some(user) = self.current_user.clone() {
            body = body.child(
                v_flex()
                    .gap_3()
                    .p_5()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(44.))
                                    .rounded_full()
                                    .bg(theme.primary)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::User)
                                            .text_color(theme.primary_foreground),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .child(st(user.display_name.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(st(format!(
                                                "@{} · {}",
                                                user.username, user.email
                                            ))),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tf(tr.auth_logged_in_as, &[&user.username]))),
                    )
                    .child(
                        h_flex().justify_end().child(
                            Button::new("logout")
                                .outline()
                                .small()
                                .label(tr.auth_logout)
                                .on_click(cx.listener(|this, _, _window, cx| this.logout(cx))),
                        ),
                    ),
            );
        } else {
            let is_register = self.auth_mode == AuthMode::Register;
            let mut form = v_flex()
                .gap_3()
                .p_5()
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
                            Button::new("auth-tab-login")
                                .small()
                                .when(!is_register, |b| b.primary())
                                .when(is_register, |b| b.ghost())
                                .label(tr.auth_login)
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.auth_mode = AuthMode::Login;
                                    this.error_banner = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("auth-tab-register")
                                .small()
                                .when(is_register, |b| b.primary())
                                .when(!is_register, |b| b.ghost())
                                .label(tr.auth_register)
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    this.auth_mode = AuthMode::Register;
                                    this.error_banner = None;
                                    cx.notify();
                                })),
                        ),
                );
            if is_register {
                form = form
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.auth_username)),
                            )
                            .child(
                                Input::new(&self.auth_identifier_input)
                                    .id("auth-username-input")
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
                                    .child(st(tr.auth_email)),
                            )
                            .child(
                                Input::new(&self.auth_email_input)
                                    .id("auth-email-input")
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
                                    .child(st(tr.auth_password)),
                            )
                            .child(
                                Input::new(&self.auth_password_input)
                                    .id("auth-password-input")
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
                                    .child(st(tr.auth_display_name)),
                            )
                            .child(
                                Input::new(&self.auth_display_name_input)
                                    .id("auth-display-name-input")
                                    .small(),
                            ),
                    );
            } else {
                form = form
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.auth_username)),
                            )
                            .child(
                                Input::new(&self.auth_identifier_input)
                                    .id("auth-identifier-input")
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
                                    .child(st(tr.auth_password)),
                            )
                            .child(
                                Input::new(&self.auth_password_input)
                                    .id("auth-password-input")
                                    .small(),
                            ),
                    );
            }
            form = form.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        Button::new("auth-switch-mode")
                            .ghost()
                            .xsmall()
                            .label(if is_register {
                                tr.auth_switch_login
                            } else {
                                tr.auth_switch_register
                            })
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.auth_mode = if this.auth_mode == AuthMode::Register {
                                    AuthMode::Login
                                } else {
                                    AuthMode::Register
                                };
                                this.error_banner = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("auth-submit")
                            .primary()
                            .small()
                            .label(if is_register {
                                tr.auth_register_action
                            } else {
                                tr.auth_login_action
                            })
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit_auth(window, cx)),
                            ),
                    ),
            );
            body = body.child(form);
        }
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("account-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }

    pub(super) fn render_knowledge_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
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
                    .child(st(tr.create_knowledge_base)),
            )
            .child(Input::new(&self.kb_name_input).id("kb-name-input").small())
            .child(
                Input::new(&self.kb_desc_input)
                    .id("kb-description-input")
                    .small(),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-kb")
                            .ghost()
                            .small()
                            .label(tr.cancel)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.show_knowledge_form = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("create-kb")
                            .primary()
                            .small()
                            .label(tr.create)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_knowledge_base(window, cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_knowledge_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut left = v_flex().w(px(260.)).flex_shrink_0().gap_2();
        if self.knowledge_bases.is_empty() {
            left = left.child(
                v_flex()
                    .gap_1()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.foreground)
                            .child(st(tr.no_knowledge_bases)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.no_knowledge_bases_detail)),
                    ),
            );
        }
        for kb in self.knowledge_bases.clone() {
            let selected = self.active_knowledge_id.as_deref() == Some(kb.id.as_str());
            let id_for_select = kb.id.clone();
            let id_for_delete = kb.id.clone();
            let count = tf(tr.kb_files_count, &[&kb.file_count.to_string()]);
            let mut info = v_flex().flex_1().min_w_0().gap_0p5().child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .text_ellipsis()
                    .child(st(kb.name.clone())),
            );
            if !kb.description.trim().is_empty() {
                info = info.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .text_ellipsis()
                        .child(st(kb.description.clone())),
                );
            }
            info = info.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(count)),
            );
            left = left.child(
                h_flex()
                    .id(SharedString::from(format!("kb-row-{}", kb.id)))
                    .test_support()
                    .w_full()
                    .items_center()
                    .gap_2()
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
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.select_knowledge_base(id_for_select.clone(), cx);
                    }))
                    .child(info)
                    .child(
                        Button::new(SharedString::from(format!("delete-kb-{}", kb.id)))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Delete)
                            .tooltip(tr.delete_knowledge_base)
                            .on_click(cx.listener(move |this, _, _window, cx| {
                                this.delete_knowledge_base(id_for_delete.clone(), cx)
                            })),
                    ),
            );
        }
        left.into_any_element()
    }

    pub(super) fn render_knowledge_add_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut form = v_flex()
            .gap_2()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(st(tr.kb_add_file)),
            )
            .child(
                Input::new(&self.kb_file_path_input)
                    .id("kb-file-path-input")
                    .small(),
            )
            .child(
                Textarea::new(&self.kb_file_content)
                    .accessibility_id("kb-file-content-input")
                    .appearance(true)
                    .bordered(true)
                    .w_full(),
            );
        form = form.child(
            h_flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("kb-import-file")
                        .outline()
                        .small()
                        .label(tr.kb_import_file)
                        .on_click(cx.listener(|this, _, _window, cx| this.pick_knowledge_file(cx))),
                )
                .child(
                    Button::new("kb-add-file")
                        .primary()
                        .small()
                        .label(tr.kb_add_file)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.submit_knowledge_file(window, cx)
                        })),
                ),
        );
        form.into_any_element()
    }

    pub(super) fn render_knowledge_tree(
        &mut self,
        kb: &KnowledgeBaseItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut tree = v_flex()
            .gap_1()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.muted_foreground)
                    .child(st(tf(tr.kb_files_count, &[&kb.file_count.to_string()]))),
            );
        if self.knowledge_files.is_empty() {
            tree = tree.child(
                div()
                    .py_4()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.kb_empty_files)),
            );
        }
        for (idx, file) in self.knowledge_files.clone().into_iter().enumerate() {
            let depth = file.path.matches('/').count();
            let indent = 12. + depth as f32 * 16.;
            let name = file
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&file.path)
                .to_string();
            let path_for_delete = file.path.clone();
            let mut row = h_flex()
                .id(SharedString::from(format!("kb-file-{}", idx)))
                .test_support()
                .w_full()
                .items_center()
                .gap_2()
                .pl(px(indent))
                .py_1()
                .rounded(theme.radius)
                .hover(|this| this.bg(theme.list_hover))
                .child(
                    Icon::new(if file.is_dir {
                        IconName::Folder
                    } else {
                        IconName::FileText
                    })
                    .small()
                    .text_color(if file.is_dir {
                        theme.primary
                    } else {
                        theme.muted_foreground
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(theme.foreground)
                        .text_ellipsis()
                        .child(st(name)),
                );
            if !file.is_dir {
                let path_for_open = file.path.clone();
                row = row.cursor_pointer().on_click(cx.listener(
                    move |this, _: &ClickEvent, _window, cx| {
                        this.open_knowledge_file(path_for_open.clone(), cx)
                    },
                ));
            }
            row = row.child(
                Button::new(SharedString::from(format!("delete-kb-file-{idx}")))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Delete)
                    .tooltip(tr.delete_knowledge_base)
                    .on_click(cx.listener(move |this, _, _window, cx| {
                        this.delete_knowledge_file(path_for_delete.clone(), cx)
                    })),
            );
            tree = tree.child(row);
        }
        tree.into_any_element()
    }

    pub(super) fn render_knowledge_detail(
        &mut self,
        kb: KnowledgeBaseItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let mut right = v_flex().flex_1().min_w_0().gap_3();
        let mut header = v_flex()
            .gap_1()
            .p_3()
            .rounded(theme.radius_lg)
            .bg(theme.colors.list)
            .border_1()
            .border_color(theme.border)
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.foreground)
                    .child(st(kb.name.clone())),
            );
        if !kb.description.trim().is_empty() {
            header = header.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(kb.description.clone())),
            );
        }
        right = right.child(header);
        right = right.child(self.render_knowledge_add_form(cx));
        right = right.child(self.render_knowledge_tree(&kb, cx));
        if let Some((path, content)) = self.knowledge_preview.clone() {
            right = right.child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(st(format!("{}: {}", tr.kb_preview, path))),
                    )
                    .child(
                        div()
                            .id("kb-preview-scroll")
                            .max_h(px(320.))
                            .overflow_y_scrollbar()
                            .p_3()
                            .rounded(theme.radius)
                            .bg(theme.background)
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.foreground)
                                    .child(st(content)),
                            ),
                    ),
            );
        }
        right.into_any_element()
    }

    pub(super) fn render_knowledge_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tr = messages(self.lang);
        let mut body = v_flex().w_full().gap_3();
        if let Some(banner) = self.render_banner(cx) {
            body = body.child(banner);
        }
        if self.show_knowledge_form {
            body = body.child(self.render_knowledge_form(cx));
        }
        let left = self.render_knowledge_list(cx);
        let right = if let Some(kb) = self
            .active_knowledge_id
            .as_ref()
            .and_then(|id| self.knowledge_bases.iter().find(|kb| &kb.id == id).cloned())
        {
            self.render_knowledge_detail(kb, cx)
        } else {
            self.empty_state(
                IconName::HardDrive,
                tr.knowledge_title,
                tr.kb_select_hint,
                cx,
            )
        };
        body.child(
            h_flex()
                .w_full()
                .gap_4()
                .items_start()
                .child(left)
                .child(right),
        )
        .into_any_element()
    }
}
