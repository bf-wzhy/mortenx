use super::*;

impl MortenxApp {
    pub(super) fn render_projects_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.page_header(
            tr.projects_title,
            tr.projects_subtitle,
            IconName::Folder,
            h_flex()
                .gap_2()
                .child(
                    Button::new("refresh-projects")
                        .ghost()
                        .small()
                        .icon(IconName::RefreshCw)
                        .tooltip(tr.refresh_projects)
                        .accessibility_label(tr.refresh_projects)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.commands
                                .unbounded_send(WorkerCommand::RefreshProjects)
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

        let show_form = self.show_project_form || self.projects.is_empty();
        if show_form {
            let mut form = v_flex()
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
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.foreground)
                                .child(st(tr.new_project)),
                        ),
                );
            if !self.projects.is_empty() {
                form = form.child(
                    h_flex().justify_end().child(
                        Button::new("cancel-project")
                            .ghost()
                            .small()
                            .label(tr.cancel)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.show_project_form = false;
                                cx.notify();
                            })),
                    ),
                );
            }
            form = form.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div().w(px(220.)).child(
                            Input::new(&self.project_name)
                                .id("project-name-input")
                                .small(),
                        ),
                    )
                    .child(
                        div().flex_1().child(
                            Input::new(&self.project_desc)
                                .id("project-description-input")
                                .small(),
                        ),
                    )
                    .child(
                        Button::new("create-project")
                            .primary()
                            .small()
                            .icon(IconName::Plus)
                            .label(tr.create)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.submit_project(window, cx)),
                            ),
                    ),
            );
            body = body.child(form);
        }

        if !show_form {
            let selected_project = self
                .active_project_id
                .as_ref()
                .and_then(|id| self.projects.iter().find(|p| &p.id == id).cloned());
            if let Some(project) = selected_project {
                let pid = project.id.clone();
                let trashed = project.trashed_at.is_some();
                let archived = project.status == "archived";
                let status_label = if trashed {
                    tr.project_trashed.to_string()
                } else if archived {
                    tr.project_archived.to_string()
                } else {
                    tr.project_active.to_string()
                };
                let status_color = if trashed {
                    theme.danger
                } else if archived {
                    theme.warning
                } else {
                    theme.success
                };

                let overview = v_flex()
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
                                        Icon::new(IconName::Folder)
                                            .small()
                                            .text_color(theme.primary),
                                    )
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .text_ellipsis()
                                            .child(st(project.name.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(theme.muted)
                                            .text_color(status_color)
                                            .child(st(status_label)),
                                    ),
                            )
                            .child({
                                let id_archive = pid.clone();
                                let id_trash = pid.clone();
                                let id_restore = pid.clone();
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .flex_shrink_0()
                                    .when(!trashed, |this| {
                                        this.child(
                                            Button::new(SharedString::from(format!(
                                                "archive-{id_archive}"
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .label(if archived { tr.unarchive } else { tr.archive })
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.commands
                                                    .unbounded_send(WorkerCommand::ArchiveProject {
                                                        id: id_archive.clone(),
                                                        archive: !archived,
                                                    })
                                                    .ok();
                                                cx.notify();
                                            })),
                                        )
                                    })
                                    .when(!trashed, |this| {
                                        this.child(
                                            Button::new(SharedString::from(format!(
                                                "trash-{id_trash}"
                                            )))
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::Delete)
                                            .tooltip(tr.move_to_trash)
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.commands
                                                    .unbounded_send(WorkerCommand::TrashProject {
                                                        id: id_trash.clone(),
                                                    })
                                                    .ok();
                                                cx.notify();
                                            })),
                                        )
                                    })
                                    .when(trashed, |this| {
                                        this.child(
                                            Button::new(SharedString::from(format!(
                                                "restore-{id_restore}"
                                            )))
                                            .outline()
                                            .xsmall()
                                            .icon(IconName::RotateCw)
                                            .label(tr.restore)
                                            .on_click(cx.listener(move |this, _, _window, cx| {
                                                this.commands
                                                    .unbounded_send(WorkerCommand::RestoreProject {
                                                        id: id_restore.clone(),
                                                    })
                                                    .ok();
                                                cx.notify();
                                            })),
                                        )
                                    })
                            }),
                    )
                    .child(div().text_xs().text_color(theme.muted_foreground).child(st(
                        if project.description.trim().is_empty() {
                            tr.no_description.into()
                        } else {
                            project.description.clone()
                        },
                    )))
                    .when(!project.instructions.trim().is_empty(), |this| {
                        this.child(
                            v_flex()
                                .gap_1()
                                .p_3()
                                .rounded(theme.radius)
                                .bg(theme.background)
                                .border_1()
                                .border_color(theme.border)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(tr.project_instructions)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.foreground)
                                        .child(st(project.instructions.clone())),
                                ),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tf(tr.updated_at, &[&short_time(&project.updated_at)]))),
                    );
                body = body.child(overview);

                // Shared data area files
                let pid_pick = pid.clone();
                let mut shared = v_flex()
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
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(st(tr.project_shared_files)),
                            )
                            .child(
                                Button::new(SharedString::from(format!("project-upload-{}", pid)))
                                    .primary()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label(tr.project_upload)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::PickProjectFile {
                                                project_id: pid_pick.clone(),
                                            })
                                            .ok();
                                        cx.notify();
                                    })),
                            ),
                    );
                let uploads = self.project_uploads.get(&pid).cloned().unwrap_or_default();
                if uploads.is_empty() {
                    shared = shared.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.project_no_shared_files)),
                    );
                } else {
                    for upload in uploads {
                        let pid_del = pid.clone();
                        let uid = upload.id.clone();
                        let upload_id_key = upload.id.clone();
                        shared = shared.child(
                            h_flex()
                                .id(SharedString::from(format!(
                                    "project-upload-row-{}",
                                    upload.id
                                )))
                                .test_support()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_2()
                                .rounded(theme.radius)
                                .bg(theme.background)
                                .border_1()
                                .border_color(theme.border)
                                .child(
                                    Icon::new(IconName::FileText)
                                        .small()
                                        .text_color(theme.muted_foreground),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(theme.foreground)
                                        .text_ellipsis()
                                        .child(st(upload.path.clone())),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(format_size(upload.size.max(0) as u64))),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "project-upload-del-{}-{}",
                                        pid, upload_id_key
                                    )))
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Delete)
                                    .tooltip(tr.delete_memory)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::DeleteProjectUpload {
                                                project_id: pid_del.clone(),
                                                upload_id: uid.clone(),
                                            })
                                            .ok();
                                        cx.notify();
                                    })),
                                ),
                        );
                    }
                }
                body = body.child(shared);

                // Project agents
                let project_agent_ids = project.agent_ids.clone();
                let project_agents: Vec<AgentItem> = self
                    .agents
                    .iter()
                    .filter(|a| project_agent_ids.contains(&a.id))
                    .cloned()
                    .collect();
                let available_agents: Vec<AgentItem> = self
                    .agents
                    .iter()
                    .filter(|a| !project_agent_ids.contains(&a.id))
                    .cloned()
                    .collect();
                let app = cx.entity();
                let add_width = self.dropdown_width("project-agent-add");
                let width_prepaint = add_width.clone();
                let pid_for_add = pid.clone();
                let add_dropdown =
                    Button::new(SharedString::from(format!("project-agent-add-{}", pid)))
                        .outline()
                        .small()
                        .icon(IconName::Plus)
                        .label(tr.project_add_agent)
                        .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                            let width = add_width.get();
                            let menu = if width > px(0.) {
                                menu.min_w(width).max_w(width)
                            } else {
                                menu.min_w(px(180.))
                            };
                            if available_agents.is_empty() {
                                return menu.item(
                                    PopupMenuItem::new(tr.project_all_agents_added).disabled(true),
                                );
                            }
                            available_agents.iter().fold(menu, |menu, agent| {
                                let agent = agent.clone();
                                let app = app.clone();
                                let pid = pid_for_add.clone();
                                let icon = if agent.is_proxy() {
                                    IconName::Network
                                } else {
                                    IconName::Bot
                                };
                                let label = display_agent_name(&agent, tr);
                                menu.item(
                                    PopupMenuItem::new(label)
                                        .icon(Icon::new(icon).xsmall())
                                        .on_click(move |_, _, cx| {
                                            let aid = agent.id.clone();
                                            app.update(cx, |this, cx| {
                                                this.commands
                                                    .unbounded_send(
                                                        WorkerCommand::AddProjectAgent {
                                                            project_id: pid.clone(),
                                                            agent_id: aid.clone(),
                                                        },
                                                    )
                                                    .ok();
                                                cx.notify();
                                            });
                                        }),
                                )
                            })
                        });
                let add_control = div()
                    .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
                    .child(add_dropdown)
                    .into_any_element();
                let mut agents_card = v_flex()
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
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(st(tr.project_agents)),
                            )
                            .child(add_control),
                    );
                if project_agents.is_empty() {
                    agents_card = agents_card.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.project_no_agents)),
                    );
                } else {
                    for agent in project_agents {
                        let pid_remove = pid.clone();
                        let aid_remove = agent.id.clone();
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
                        let desc = display_agent_desc(&agent, tr);
                        agents_card = agents_card.child(
                            h_flex()
                                .id(SharedString::from(format!(
                                    "project-agent-row-{}-{}",
                                    pid, agent.id
                                )))
                                .test_support()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_2()
                                .rounded(theme.radius)
                                .bg(theme.background)
                                .border_1()
                                .border_color(theme.border)
                                .child(Icon::new(icon).small().text_color(accent))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_0p5()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_weight(FontWeight::MEDIUM)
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
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .text_ellipsis()
                                                .child(st(desc)),
                                        ),
                                )
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "project-agent-remove-{}-{}",
                                        pid, agent.id
                                    )))
                                    .ghost()
                                    .xsmall()
                                    .label(tr.project_remove_agent)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::RemoveProjectAgent {
                                                project_id: pid_remove.clone(),
                                                agent_id: aid_remove.clone(),
                                            })
                                            .ok();
                                        cx.notify();
                                    })),
                                ),
                        );
                    }
                }
                body = body.child(agents_card);

                // Project threads
                let mut threads_card = v_flex()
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
                            .child(st(tr.project_threads)),
                    );
                let threads: Vec<ThreadSummary> = self
                    .threads
                    .iter()
                    .filter(|t| t.project_id.as_deref() == Some(pid.as_str()))
                    .cloned()
                    .collect();
                if threads.is_empty() {
                    threads_card = threads_card.child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.no_conversations)),
                    );
                } else {
                    for t in threads {
                        let tid = t.id.clone();
                        let title = display_thread_title(&t.title, tr).to_string();
                        threads_card = threads_card.child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .py_2()
                                .rounded(theme.radius)
                                .bg(theme.background)
                                .border_1()
                                .border_color(theme.border)
                                .child(div().flex_1().min_w_0().text_sm().child(st(title)))
                                .child(
                                    Button::new(SharedString::from(format!(
                                        "project-thread-{}-{}",
                                        pid, t.id
                                    )))
                                    .ghost()
                                    .xsmall()
                                    .label(tr.project_remove_thread)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::AssignThreadToProject {
                                                thread_id: tid.clone(),
                                                project_id: None,
                                            })
                                            .ok();
                                        cx.notify();
                                    })),
                                ),
                        );
                    }
                }
                body = body.child(threads_card);
            } else if !self.projects.is_empty() {
                body = body.child(self.empty_state(
                    IconName::Folder,
                    tr.project_select_hint,
                    tr.projects_subtitle,
                    cx,
                ));
            }
        }

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("projects-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(h_flex().w_full().justify_center().child(body)),
            )
            .into_any_element()
    }
}
