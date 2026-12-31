use super::*;

impl MortenxApp {
    pub(super) fn reset_conversation(&mut self) {
        let default_title = messages(self.lang).new_conversation.to_string();
        self.active_thread_id = None;
        self.active_thread_title = default_title;
        self.messages.clear();
        self.context_messages.clear();
        self.expanded_context_messages.clear();
        self.expanded_chat_messages.clear();
        self.expanded_activity.clear();
        self.is_running = false;
        self.active_run_id = None;
        self.run_status = "idle".into();
        self.run_error = None;
        self.usage = None;
        self.activity.clear();
        self.todos.clear();
        self.artifacts.clear();
        self.artifact_preview = None;
        self.run_started_at = None;
        self.error_banner = None;
        self.notice_banner = None;
        self.thread_dialog = None;
        self.pending_approvals.clear();
        self.is_paused = false;
        self.subagents.clear();
    }

    pub(super) fn start_chat_with_agent(&mut self, agent: AgentItem, cx: &mut Context<Self>) {
        self.active_agent_id = Some(agent.id.clone());
        self.selected_agent_id = Some(agent.id.clone());
        self.active_agent_name = Some(display_agent_name(&agent, messages(self.lang)));
        self.reset_conversation();
        self.sidebar_view = SidebarView::Agent;
        self.agent_tab = AgentTab::Sessions;
        self.nav_plane = NavPlane::Data;
        self.error_banner = None;
        self.notice_banner = None;
        self.thread_dialog = None;
        let _ = self.commands.unbounded_send(WorkerCommand::RefreshThreads);
        self.refresh_conversation_mcp();
        cx.notify();
    }

    pub(super) fn select_thread(&mut self, thread_id: String, cx: &mut Context<Self>) {
        self.error_banner = None;
        self.thread_dialog = None;
        self.sidebar_view = SidebarView::Agent;
        self.agent_tab = AgentTab::Sessions;
        self.nav_plane = NavPlane::Data;
        self.commands
            .unbounded_send(WorkerCommand::SelectThread { thread_id })
            .ok();
        cx.notify();
    }

    pub(super) fn clear_agent_form_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let empty = "";
        self.agent_name_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_desc_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_model_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_system_prompt_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_max_turns_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_endpoint_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_remote_agent_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_api_key_input
            .update(cx, |s, cx| s.set_value(empty, window, cx));
        self.agent_selected_skills.clear();
        self.agent_selected_knowledge.clear();
    }

    pub(super) fn open_agent_create(
        &mut self,
        kind: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_agent_id = None;
        self.agent_form_kind = kind.to_string();
        self.clear_agent_form_inputs(window, cx);
        self.show_agent_form = true;
        self.error_banner = None;
        self.notice_banner = None;
        let _ = self.commands.unbounded_send(WorkerCommand::RefreshSkills {
            agent_id: self.agent_scope_id(),
        });
        let _ = self
            .commands
            .unbounded_send(WorkerCommand::RefreshKnowledgeBases);
        cx.notify();
    }

    pub(super) fn open_agent_edit(
        &mut self,
        agent: AgentItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_agent_id = Some(agent.id.clone());
        self.agent_form_kind = if agent.is_proxy() {
            "proxy".into()
        } else {
            "managed".into()
        };
        let set_input = |input: &Entity<InputState>,
                         value: String,
                         window: &mut Window,
                         cx: &mut Context<Self>| {
            input.update(cx, |s, cx| s.set_value(value, window, cx));
        };
        set_input(&self.agent_name_input, agent.name.clone(), window, cx);
        set_input(
            &self.agent_desc_input,
            agent.description.clone(),
            window,
            cx,
        );
        set_input(&self.agent_model_input, agent.model.clone(), window, cx);
        self.agent_system_prompt_input.update(cx, |s, cx| {
            s.set_value(agent.system_prompt.clone(), window, cx)
        });
        set_input(
            &self.agent_max_turns_input,
            agent.max_turns.to_string(),
            window,
            cx,
        );
        set_input(
            &self.agent_endpoint_input,
            agent.endpoint.clone(),
            window,
            cx,
        );
        set_input(
            &self.agent_remote_agent_input,
            agent.remote_agent.clone(),
            window,
            cx,
        );
        set_input(&self.agent_api_key_input, agent.api_key.clone(), window, cx);
        self.agent_selected_skills = agent.skills.iter().cloned().collect();
        self.agent_selected_knowledge = agent.knowledge_bases.iter().cloned().collect();
        self.show_agent_form = true;
        self.error_banner = None;
        self.notice_banner = None;
        let _ = self.commands.unbounded_send(WorkerCommand::RefreshSkills {
            agent_id: self.agent_scope_id(),
        });
        let _ = self
            .commands
            .unbounded_send(WorkerCommand::RefreshKnowledgeBases);
        cx.notify();
    }

    pub(super) fn cancel_agent_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_agent_form = false;
        self.editing_agent_id = None;
        self.clear_agent_form_inputs(window, cx);
        cx.notify();
    }

    pub(super) fn submit_agent_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tr = messages(self.lang);
        let name = self.agent_name_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error_banner = Some(tr.agent_name_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        let description = self.agent_desc_input.read(cx).value().trim().to_string();
        let kind = self.agent_form_kind.clone();
        let is_proxy = kind == "proxy";
        let endpoint = self
            .agent_endpoint_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if is_proxy && endpoint.is_empty() {
            self.error_banner = Some(tr.agent_endpoint_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        let mut selected_skills: Vec<String> =
            self.agent_selected_skills.iter().cloned().collect();
        selected_skills.sort();
        let mut selected_knowledge: Vec<String> =
            self.agent_selected_knowledge.iter().cloned().collect();
        selected_knowledge.sort();
        let mut config = if is_proxy {
            let remote_agent = self
                .agent_remote_agent_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            let api_key = self.agent_api_key_input.read(cx).value().trim().to_string();
            serde_json::json!({
                "endpoint": endpoint,
                "remote_agent": remote_agent,
                "api_key": api_key,
            })
        } else {
            let model = self.agent_model_input.read(cx).value().trim().to_string();
            let system_prompt = self
                .agent_system_prompt_input
                .read(cx)
                .value()
                .trim()
                .to_string();
            let max_turns = self
                .agent_max_turns_input
                .read(cx)
                .value()
                .trim()
                .parse::<u32>()
                .unwrap_or(50)
                .clamp(1, 1000);
            serde_json::json!({
                "model": model,
                "system_prompt": system_prompt,
                "max_turns": max_turns,
            })
        };
        if let Some(obj) = config.as_object_mut() {
            obj.insert("skills".into(), serde_json::json!(selected_skills));
            obj.insert(
                "knowledge_bases".into(),
                serde_json::json!(selected_knowledge),
            );
        }
        if let Some(id) = self.editing_agent_id.clone() {
            self.commands
                .unbounded_send(WorkerCommand::UpdateAgent {
                    id,
                    name,
                    description,
                    kind,
                    config,
                })
                .ok();
        } else {
            self.commands
                .unbounded_send(WorkerCommand::CreateAgent {
                    name,
                    description,
                    kind,
                    config,
                })
                .ok();
        }
        self.show_agent_form = false;
        self.editing_agent_id = None;
        self.clear_agent_form_inputs(window, cx);
        self.error_banner = None;
        self.notice_banner = None;
        cx.notify();
    }

    pub(super) fn delete_agent(&mut self, id: String, cx: &mut Context<Self>) {
        if self.editing_agent_id.as_deref() == Some(id.as_str()) {
            self.show_agent_form = false;
            self.editing_agent_id = None;
        }
        self.error_banner = None;
        self.notice_banner = None;
        self.commands
            .unbounded_send(WorkerCommand::DeleteAgent { id })
            .ok();
        cx.notify();
    }

    pub(super) fn toggle_sidebar_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_search_open {
            self.sidebar_search_open = false;
            self.thread_search_focused = false;
            self.thread_search_query.clear();
            self.thread_search
                .update(cx, |s, cx| s.set_value("", window, cx));
        } else {
            if !self.is_chat_view() {
                self.sidebar_view = SidebarView::Agent;
                self.agent_tab = AgentTab::Sessions;
                self.nav_plane = NavPlane::Data;
                let _ = self.commands.unbounded_send(WorkerCommand::RefreshThreads);
            }
            self.sidebar_open = true;
            self.sidebar_search_open = true;
            self.thread_search_focused = false;
            self.error_banner = None;
        }
        cx.notify();
    }

    pub(super) fn open_thread_dialog(
        &mut self,
        dialog: ThreadDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tr = messages(self.lang);
        let Some(thread_id) = self.active_thread_id.clone() else {
            self.error_banner = Some(tr.thread_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        };
        self.error_banner = None;
        self.notice_banner = None;
        match dialog {
            ThreadDialog::Rename => {
                let title = self.active_thread_title.clone();
                self.rename_input
                    .update(cx, |state, cx| state.set_value(title, window, cx));
            }
            ThreadDialog::Fork => {
                self.fork_title_input
                    .update(cx, |state, cx| state.set_value("", window, cx));
                self.fork_max_input
                    .update(cx, |state, cx| state.set_value("", window, cx));
            }
            ThreadDialog::Export => {
                self.export_format = "markdown".into();
                let path = format!("exports/{thread_id}.md");
                self.export_path_input
                    .update(cx, |state, cx| state.set_value(path, window, cx));
            }
        }
        self.thread_dialog = Some(dialog);
        cx.notify();
    }

    pub(super) fn cancel_thread_dialog(&mut self, cx: &mut Context<Self>) {
        self.thread_dialog = None;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn submit_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread_id) = self.active_thread_id.clone() else {
            self.error_banner = Some(messages(self.lang).thread_required.into());
            cx.notify();
            return;
        };
        let title = self.rename_input.read(cx).value().trim().to_string();
        if title.is_empty() {
            self.error_banner = Some(messages(self.lang).thread_title_required.into());
            cx.notify();
            return;
        }
        self.commands
            .unbounded_send(WorkerCommand::RenameThread { thread_id, title })
            .ok();
        self.rename_input
            .update(cx, |state, cx| state.clean(window, cx));
        self.thread_dialog = None;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn submit_fork(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread_id) = self.active_thread_id.clone() else {
            self.error_banner = Some(messages(self.lang).thread_required.into());
            cx.notify();
            return;
        };
        let title = self.fork_title_input.read(cx).value().trim().to_string();
        let max_raw = self.fork_max_input.read(cx).value().trim().to_string();
        let max_messages = if max_raw.is_empty() {
            None
        } else {
            match max_raw.parse::<usize>() {
                Ok(n) if n > 0 => Some(n),
                _ => {
                    self.error_banner = Some(messages(self.lang).fork_max_invalid.into());
                    cx.notify();
                    return;
                }
            }
        };
        self.commands
            .unbounded_send(WorkerCommand::ForkThread {
                thread_id,
                title: if title.is_empty() { None } else { Some(title) },
                max_messages,
            })
            .ok();
        self.fork_title_input
            .update(cx, |state, cx| state.clean(window, cx));
        self.fork_max_input
            .update(cx, |state, cx| state.clean(window, cx));
        self.thread_dialog = None;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn submit_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread_id) = self.active_thread_id.clone() else {
            self.error_banner = Some(messages(self.lang).thread_required.into());
            cx.notify();
            return;
        };
        let output = self.export_path_input.read(cx).value().trim().to_string();
        if output.is_empty() {
            self.error_banner = Some(messages(self.lang).export_path_required.into());
            cx.notify();
            return;
        }
        self.commands
            .unbounded_send(WorkerCommand::ExportThread {
                thread_id,
                format: self.export_format.clone(),
                output,
            })
            .ok();
        self.export_path_input
            .update(cx, |state, cx| state.clean(window, cx));
        self.thread_dialog = None;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn toggle_export_format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if self.export_format == "json" {
            "markdown"
        } else {
            "json"
        };
        self.export_format = next.into();
        let current = self.export_path_input.read(cx).value().to_string();
        let updated = if next == "json" {
            if let Some(stem) = current.strip_suffix(".md") {
                format!("{stem}.json")
            } else if current.ends_with(".json") {
                current.clone()
            } else {
                format!("{current}.json")
            }
        } else if let Some(stem) = current.strip_suffix(".json") {
            format!("{stem}.md")
        } else if current.ends_with(".md") {
            current.clone()
        } else {
            format!("{current}.md")
        };
        self.export_path_input
            .update(cx, |state, cx| state.set_value(updated, window, cx));
        cx.notify();
    }

    pub(super) fn submit_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.task_name.read(cx).value().trim().to_string();
        let schedule = self.task_schedule.read(cx).value().trim().to_string();
        if name.is_empty() || schedule.is_empty() {
            self.error_banner = Some(messages(self.lang).task_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        let prompt = self.task_prompt.read(cx).value().trim().to_string();
        let model = self.task_model.read(cx).value().trim().to_string();
        self.commands
            .unbounded_send(WorkerCommand::CreateTask {
                name,
                schedule,
                prompt,
                description: String::new(),
                model: if model.is_empty() { None } else { Some(model) },
            })
            .ok();
        self.task_name
            .update(cx, |state, cx| state.clean(window, cx));
        self.task_schedule
            .update(cx, |state, cx| state.clean(window, cx));
        self.task_model
            .update(cx, |state, cx| state.clean(window, cx));
        self.task_prompt
            .update(cx, |state, cx| state.clean(window, cx));
        self.show_task_form = false;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn delete_thread(&mut self, thread_id: String, cx: &mut Context<Self>) {
        self.error_banner = None;
        self.notice_banner = None;
        self.thread_project_menu = None;
        if self.active_thread_id.as_deref() == Some(thread_id.as_str()) {
            self.thread_dialog = None;
        }
        self.commands
            .unbounded_send(WorkerCommand::DeleteThread { thread_id })
            .ok();
        cx.notify();
    }

    pub(super) fn send_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_running {
            return;
        }
        let text = self.composer.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.active_thread_id.is_none() && self.active_agent_id.is_none() {
            self.error_banner = Some(messages(self.lang).agent_required.into());
            self.notice_banner = None;
            cx.notify();
            return;
        }
        self.composer
            .update(cx, |state, cx| state.clean(window, cx));
        self.error_banner = None;
        self.run_error = None;
        self.usage = None;
        self.todos.clear();
        self.artifact_preview = None;
        self.is_running = true;
        self.is_paused = false;
        self.pending_approvals.clear();
        self.run_status = "starting".into();
        self.run_started_at = Some(Instant::now());
        let model = self.selected_model().map(|m| m.name.clone());
        let agent_id = self
            .agent_scope_id()
            .or_else(|| self.active_agent_id.clone());
        self.commands
            .unbounded_send(WorkerCommand::SendMessage {
                thread_id: self.active_thread_id.clone(),
                text,
                model,
                agent_id,
            })
            .ok();
        self.refresh_conversation_mcp();
        self.message_scroll.scroll_to_bottom();
        cx.notify();
    }

    pub(super) fn cancel_run(&mut self, cx: &mut Context<Self>) {
        if let Some(run_id) = self.active_run_id.clone() {
            self.run_status = "cancelling".into();
            self.commands
                .unbounded_send(WorkerCommand::CancelRun { run_id })
                .ok();
            cx.notify();
        }
    }

    pub(super) fn submit_skill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tr = messages(self.lang);
        let name = self.skill_name.read(cx).value().trim().to_string();
        let description = self.skill_desc.read(cx).value().trim().to_string();
        let body = self.skill_body.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error_banner = Some(tr.skill_required.into());
            cx.notify();
            return;
        }
        if description.is_empty() {
            self.error_banner = Some(tr.skill_desc_required.into());
            cx.notify();
            return;
        }
        let license = self.skill_license_input.read(cx).value().trim().to_string();
        let compatibility = self.skill_compat_input.read(cx).value().trim().to_string();
        let allowed_tools: Vec<String> = self
            .skill_allowed_tools_input
            .read(cx)
            .value()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let agent_id = self.agent_scope_id();
        if let Some(original_name) = self.editing_skill_name.clone() {
            self.commands
                .unbounded_send(WorkerCommand::UpdateSkill {
                    agent_id,
                    original_name,
                    name,
                    description,
                    body,
                    allowed_tools,
                    license: (!license.is_empty()).then_some(license),
                    compatibility: (!compatibility.is_empty()).then_some(compatibility),
                })
                .ok();
        } else {
            self.commands
                .unbounded_send(WorkerCommand::CreateSkill {
                    agent_id,
                    name,
                    description,
                    body,
                    allowed_tools,
                    license: (!license.is_empty()).then_some(license),
                    compatibility: (!compatibility.is_empty()).then_some(compatibility),
                })
                .ok();
        }
        self.clear_skill_form_inputs(window, cx);
        self.show_skill_form = false;
        self.editing_skill_name = None;
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn submit_memory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.memory_input.read(cx).value().trim().to_string();
        if content.is_empty() {
            return;
        }
        let category = self.memory_category.read(cx).value().trim().to_string();
        let agent_id = self.agent_scope_id();
        self.commands
            .unbounded_send(WorkerCommand::AddMemory {
                agent_id,
                content,
                category: if category.is_empty() {
                    None
                } else {
                    Some(category)
                },
            })
            .ok();
        self.memory_input.update(cx, |s, cx| s.clean(window, cx));
        self.memory_category.update(cx, |s, cx| s.clean(window, cx));
        self.error_banner = None;
        cx.notify();
    }

    pub(super) fn submit_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.project_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.error_banner = Some(messages(self.lang).project_required.into());
            cx.notify();
            return;
        }
        let description = self.project_desc.read(cx).value().trim().to_string();
        self.commands
            .unbounded_send(WorkerCommand::CreateProject { name, description })
            .ok();
        self.project_name.update(cx, |s, cx| s.clean(window, cx));
        self.project_desc.update(cx, |s, cx| s.clean(window, cx));
        self.show_project_form = false;
        self.error_banner = None;
        cx.notify();
    }
}
