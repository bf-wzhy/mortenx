use super::*;

impl MortenxApp {
    pub(super) fn nav_items_for_plane(
        &self,
        tr: &'static Messages,
    ) -> Vec<(
        SidebarView,
        Option<AgentTab>,
        &'static str,
        &'static str,
        IconName,
    )> {
        match self.nav_plane {
            NavPlane::Data => vec![(
                SidebarView::Search,
                None,
                "Search",
                tr.nav_search,
                IconName::Search,
            )],
            NavPlane::Agents => Vec::new(),
            NavPlane::Control => vec![
                (
                    SidebarView::Agent,
                    Some(AgentTab::Skills),
                    "Skills",
                    tr.nav_skills_library,
                    IconName::BookOpen,
                ),
                (
                    SidebarView::Agent,
                    Some(AgentTab::Knowledge),
                    "Knowledge",
                    tr.nav_knowledge_base,
                    IconName::HardDrive,
                ),
                (
                    SidebarView::Agent,
                    Some(AgentTab::Mcp),
                    "Mcp",
                    tr.nav_mcp_settings,
                    IconName::SquareTerminal,
                ),
                (
                    SidebarView::Tasks,
                    None,
                    "Tasks",
                    tr.nav_tasks,
                    IconName::Calendar,
                ),
                (
                    SidebarView::Stats,
                    None,
                    "Stats",
                    tr.nav_stats,
                    IconName::ChartPie,
                ),
                (
                    SidebarView::Settings,
                    None,
                    "Settings",
                    tr.nav_settings,
                    IconName::Settings,
                ),
                (
                    SidebarView::Account,
                    None,
                    "Account",
                    tr.nav_account,
                    IconName::User,
                ),
            ],
            NavPlane::Projects => Vec::new(),
            NavPlane::Infrastructure => Vec::new(),
        }
    }

    pub(super) fn render_start_chat_button(
        &self,
        id: &'static str,
        primary: bool,
        full_width: bool,
        show_label: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tr = messages(self.lang);
        let app = cx.entity();
        let agents = self.agents.clone();
        let current_id = self.active_agent_id.clone();
        let mut button = Button::new(id).small().icon(IconName::Plus);
        button = if primary {
            button.primary()
        } else {
            button.outline()
        };
        button = if full_width { button.w_full() } else { button };
        button = if show_label {
            button.label(tr.new_chat)
        } else {
            button.tooltip(tr.new_chat).accessibility_label(tr.new_chat)
        };
        let trigger_width = self.dropdown_width(id);
        let width_prepaint = trigger_width.clone();
        let dropdown = button.dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
            let width = trigger_width.get();
            let menu = if show_label && width > px(0.) {
                menu.min_w(width).max_w(width)
            } else {
                menu.min_w(px(200.))
            };
            if agents.is_empty() {
                return menu.item(PopupMenuItem::new(tr.start_chat_no_agent).disabled(true));
            }
            agents.iter().fold(menu, |menu, agent| {
                let agent = agent.clone();
                let app = app.clone();
                let checked = current_id.as_deref() == Some(agent.id.as_str());
                let icon = if agent.is_proxy() {
                    IconName::Network
                } else {
                    IconName::Bot
                };
                let label = display_agent_name(&agent, tr);
                menu.item(
                    PopupMenuItem::new(label)
                        .icon(Icon::new(icon).xsmall())
                        .checked(checked)
                        .on_click(move |_, _, cx| {
                            app.update(cx, |this, cx| {
                                this.start_chat_with_agent(agent.clone(), cx);
                            });
                        }),
                )
            })
        });
        div()
            .when(full_width, |this| this.w_full())
            .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
            .child(dropdown)
            .into_any_element()
    }

    pub(super) fn render_plane_dropdown(
        &self,
        id: &'static str,
        icon_only: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tr = messages(self.lang);
        let theme = cx.theme().clone();
        let current = self.nav_plane;
        let (icon, label) = match current {
            NavPlane::Data => (IconName::Inbox, tr.plane_data),
            NavPlane::Agents => (IconName::Bot, tr.plane_agents),
            NavPlane::Control => (IconName::Cpu, tr.plane_control),
            NavPlane::Projects => (IconName::Folder, tr.plane_projects),
            NavPlane::Infrastructure => (IconName::HardDrive, tr.plane_infrastructure),
        };
        let app = cx.entity();
        let trigger_width = self.dropdown_width("plane-switcher");
        let width_prepaint = trigger_width.clone();
        let mut trigger = Button::new(id).ghost().xsmall().icon(icon);
        trigger = trigger.when(!icon_only, |this| this.label(label).dropdown_caret(true));
        trigger = trigger.accessibility_label(tr.plane_switch);
        let trigger = div()
            .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
            .child(trigger);
        HoverCard::new(SharedString::from(format!("plane-hover:{id}")))
            .anchor(Anchor::TopRight)
            .open_delay(Duration::from_millis(0))
            .close_delay(Duration::from_millis(150))
            .appearance(false)
            .trigger(trigger)
            .content(move |_, _, _| {
                let width = trigger_width.get();
                let width = if width > px(0.) { width } else { px(96.) };
                let mut menu = v_flex()
                    .id("plane-menu-content")
                    .test_support()
                    .w(width)
                    .p_0p5()
                    .gap_0p5()
                    .rounded(theme.radius)
                    .bg(theme.popover)
                    .border_1()
                    .border_color(theme.border);
                let options = [
                    (NavPlane::Data, "plane-option-data", tr.plane_data),
                    (NavPlane::Agents, "plane-option-agents", tr.plane_agents),
                    (NavPlane::Control, "plane-option-control", tr.plane_control),
                    (
                        NavPlane::Projects,
                        "plane-option-projects",
                        tr.plane_projects,
                    ),
                    (
                        NavPlane::Infrastructure,
                        "plane-option-infrastructure",
                        tr.plane_infrastructure,
                    ),
                ];
                for (plane, item_id, item_label) in options {
                    let selected = current == plane;
                    let item_app = app.clone();
                    menu = menu.child(
                        h_flex()
                            .id(item_id)
                            .test_support()
                            .w_full()
                            .items_center()
                            .gap_1()
                            .px_1p5()
                            .py_0p5()
                            .rounded(theme.radius)
                            .when(selected, |this| this.bg(theme.list_active))
                            .hover(|this| this.bg(theme.list_hover))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                item_app.update(cx, |this, cx| {
                                    this.switch_plane(plane, cx);
                                });
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(theme.foreground)
                                    .text_ellipsis()
                                    .child(item_label),
                            )
                            .when(selected, |this| {
                                this.child(
                                    Icon::new(IconName::Check)
                                        .xsmall()
                                        .text_color(theme.primary),
                                )
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    pub(super) fn render_project_browser(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let projects = self.projects.clone();
        let active = self.active_project_id.clone();
        let mut list = v_flex()
            .id("project-browser-list")
            .flex_1()
            .min_h_0()
            .gap_1()
            .px_2()
            .overflow_y_scrollbar();
        if projects.is_empty() {
            list = list.child(
                div()
                    .px_3()
                    .py_4()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.no_projects)),
            );
        }
        for project in projects {
            let selected = active.as_deref() == Some(project.id.as_str());
            let pid = project.id.clone();
            let trashed = project.trashed_at.is_some();
            let status_label = if trashed {
                tr.project_trashed.to_string()
            } else if project.status == "archived" {
                tr.project_archived.to_string()
            } else {
                tr.project_active.to_string()
            };
            let status_color = if trashed {
                theme.danger
            } else if project.status == "archived" {
                theme.warning
            } else {
                theme.success
            };
            let row_bg = if selected {
                theme.sidebar_accent
            } else {
                theme.transparent
            };
            let row_fg = if selected {
                theme.sidebar_accent_foreground
            } else {
                theme.sidebar_foreground
            };
            let hover_bg = if selected {
                theme.sidebar_accent
            } else {
                theme.list_hover
            };
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!(
                        "sidebar-project-{}",
                        project.id
                    )))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(SharedString::from(project.name.clone()))
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(row_bg)
                    .cursor_pointer()
                    .hover(move |this| this.bg(hover_bg))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.active_project_id = Some(pid.clone());
                        this.show_project_form = false;
                        cx.notify();
                    }))
                    .child(Icon::new(IconName::Folder).small().text_color(if selected {
                        row_fg
                    } else {
                        theme.primary
                    }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(if selected {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(row_fg)
                                    .text_ellipsis()
                                    .child(st(project.name.clone())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if selected {
                                        row_fg.opacity(0.75)
                                    } else {
                                        status_color
                                    })
                                    .text_ellipsis()
                                    .child(st(format!(
                                        "{} · {}",
                                        status_label,
                                        short_time(&project.updated_at)
                                    ))),
                            ),
                    ),
            );
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap_2()
            .pt_1()
            .child(
                div().px_3().child(
                    Button::new("new-project")
                        .primary()
                        .w_full()
                        .icon(IconName::Plus)
                        .label(tr.new_project)
                        .on_click(cx.listener(|this, _, _window, cx| {
                            this.show_project_form = !this.show_project_form;
                            cx.notify();
                        })),
                ),
            )
            .child(list)
            .into_any_element()
    }

    pub(super) fn render_agent_browser(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let agents = self.agents.clone();
        let selected = self.selected_agent_id.clone();
        let mut list = v_flex()
            .id("agent-browser-list")
            .flex_1()
            .min_h_0()
            .gap_1()
            .px_2()
            .overflow_y_scrollbar();
        if agents.is_empty() {
            list = list.child(
                div()
                    .px_3()
                    .py_4()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(st(tr.agents_empty)),
            );
        }
        for agent in agents {
            let is_selected = selected.as_deref() == Some(agent.id.as_str());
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
            let aid = agent.id.clone();
            let row_bg = if is_selected {
                theme.sidebar_accent
            } else {
                theme.transparent
            };
            let row_fg = if is_selected {
                theme.sidebar_accent_foreground
            } else {
                theme.sidebar_foreground
            };
            let hover_bg = if is_selected {
                theme.sidebar_accent
            } else {
                theme.list_hover
            };
            let subtitle = format!("{} · {}", kind_label, short_time(&agent.updated_at));
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!("sidebar-agent-{}", agent.id)))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(SharedString::from(display_agent_name(&agent, tr)))
                    .w_full()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(row_bg)
                    .cursor_pointer()
                    .hover(move |this| this.bg(hover_bg))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.selected_agent_id = Some(aid.clone());
                        this.show_agent_form = false;
                        this.memory_query_text.clear();
                        this.refresh_scope_resources(cx);
                    }))
                    .child(Icon::new(icon).small().text_color(if is_selected {
                        row_fg
                    } else {
                        accent
                    }))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .text_sm()
                                            .font_weight(if is_selected {
                                                FontWeight::MEDIUM
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(row_fg)
                                            .text_ellipsis()
                                            .child(st(display_agent_name(&agent, tr))),
                                    )
                                    .when(agent.is_builtin, |this| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .px_1()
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
                                    .text_color(if is_selected {
                                        row_fg.opacity(0.75)
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .text_ellipsis()
                                    .child(st(subtitle)),
                            ),
                    ),
            );
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap_2()
            .pt_1()
            .child(
                div().px_3().child(
                    Button::new("new-agent-sidebar")
                        .primary()
                        .w_full()
                        .icon(IconName::Plus)
                        .label(tr.agent_new)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_agent_create("managed", window, cx);
                        })),
                ),
            )
            .child(list)
            .into_any_element()
    }

    pub(super) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.sidebar_open {
            return self.render_sidebar_rail(cx);
        }
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let nav_items = self.nav_items_for_plane(tr);

        let mut nav = v_flex().gap_1().px_2();
        for (view, tab, key, label, icon) in nav_items {
            if view == SidebarView::Search
                && self.nav_plane == NavPlane::Data
                && self.sidebar_search_open
            {
                nav = nav.child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .h(px(34.))
                        .px_3()
                        .rounded(theme.radius)
                        .bg(theme.sidebar_accent)
                        .child(
                            div()
                                .w(px(20.))
                                .h(px(20.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Search)
                                        .size(px(16.))
                                        .text_color(theme.sidebar_accent_foreground),
                                ),
                        )
                        .child({
                            let show_placeholder = !self.thread_search_focused
                                && self.thread_search.read(cx).value().is_empty();
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    Input::new(&self.thread_search)
                                        .id("thread-search-input")
                                        .small()
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .text_color(theme.sidebar_accent_foreground),
                                )
                                .when(show_placeholder, |this| {
                                    this.child(
                                        div()
                                            .id("thread-search-placeholder")
                                            .test_support()
                                            .absolute()
                                            .top(px(0.))
                                            .bottom(px(0.))
                                            .left(px(0.))
                                            .right(px(0.))
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, window, cx| {
                                                    let focus = this
                                                        .thread_search
                                                        .read(cx)
                                                        .focus_handle(cx);
                                                    focus.focus(window, cx);
                                                    this.thread_search_focused = true;
                                                    cx.notify();
                                                },
                                            ))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .text_color(
                                                        theme
                                                            .sidebar_accent_foreground
                                                            .opacity(0.35),
                                                    )
                                                    .child(st(tr.search_chats)),
                                            ),
                                    )
                                })
                        })
                        .child(
                            Button::new("close-sidebar-search")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Close)
                                .tooltip(tr.close_search)
                                .accessibility_label(tr.close_search)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_sidebar_search(window, cx);
                                })),
                        ),
                );
                continue;
            }
            let selected = if view == SidebarView::Search && self.nav_plane == NavPlane::Data {
                self.sidebar_search_open
            } else {
                match tab {
                    Some(tab) => self.sidebar_view == SidebarView::Agent && self.agent_tab == tab,
                    None => self.sidebar_view == view,
                }
            };
            let item_bg = if selected {
                theme.sidebar_accent
            } else {
                theme.transparent
            };
            let item_fg = if selected {
                theme.sidebar_accent_foreground
            } else {
                theme.sidebar_foreground
            };
            let hover_bg = if selected {
                theme.sidebar_accent
            } else {
                theme.list_hover
            };
            nav = nav.child(
                h_flex()
                    .id(SharedString::from(format!("nav-{key}")))
                    .role(Role::Button)
                    .aria_label(SharedString::from(label))
                    .test_support()
                    .w_full()
                    .items_center()
                    .justify_start()
                    .gap_2()
                    .h(px(34.))
                    .px_3()
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .bg(item_bg)
                    .text_color(item_fg)
                    .font_weight(if selected {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .hover(move |this| this.bg(hover_bg))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if view == SidebarView::Search && this.nav_plane == NavPlane::Data {
                            this.toggle_sidebar_search(window, cx);
                        } else if let Some(tab) = tab {
                            this.open_agent_tab(tab, cx);
                        } else {
                            this.open_sidebar_view(view, cx);
                        }
                    }))
                    // Fixed-width icon slot keeps every icon centered on the same
                    // vertical axis and every label starting at the same x.
                    .child(
                        div()
                            .id(SharedString::from(format!("nav-icon-{key}")))
                            .test_support()
                            .w(px(20.))
                            .h(px(20.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(icon).size(px(16.)).text_color(item_fg)),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("nav-text-{key}")))
                            .test_support()
                            .text_sm()
                            .font_weight(if selected {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(item_fg)
                            .child(st(label)),
                    ),
            );
        }

        let mut sidebar = v_flex()
            .w(px(272.))
            .h_full()
            .flex_shrink_0()
            .rounded(px(16.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .shadow_sm()
            .overflow_hidden()
            .text_color(theme.sidebar_foreground);

        let plane_dropdown = self.render_plane_dropdown("plane-switcher", false, cx);
        // Brand header
        sidebar = sidebar.child(
            h_flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_4()
                .pt_4()
                .pb_3()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(
                            div()
                                .size(px(30.))
                                .rounded(theme.radius_lg)
                                .bg(theme.primary)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Bot)
                                        .small()
                                        .text_color(theme.primary_foreground),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap_0()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .child(st("mortenx")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(st(tr.app_tagline)),
                                ),
                        ),
                )
                .child(
                    h_flex().items_center().gap_1().child(plane_dropdown).child(
                        Button::new("toggle-sidebar")
                            .ghost()
                            .xsmall()
                            .icon(IconName::PanelLeftClose)
                            .tooltip(tr.collapse_sidebar)
                            .accessibility_label(tr.collapse_sidebar)
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.sidebar_open = false;
                                cx.notify();
                            })),
                    ),
                ),
        );

        if self.nav_plane == NavPlane::Projects {
            sidebar = sidebar.child(self.render_project_browser(cx));
        } else if self.nav_plane == NavPlane::Agents {
            sidebar = sidebar.child(self.render_agent_browser(cx));
        } else {
            sidebar = sidebar.child(nav).child(div().my_2());

            if self.is_chat_view() {
                sidebar = sidebar.child(
                    div()
                        .px_3()
                        .pb_2()
                        .child(self.render_start_chat_button("new-chat", true, true, true, cx)),
                );
                let query = self.thread_search_query.trim().to_lowercase();
                let threads: Vec<ThreadSummary> = self
                    .threads
                    .iter()
                    .filter(|t| {
                        let title = display_thread_title(&t.title, tr).to_lowercase();
                        query.is_empty() || title.contains(&query)
                    })
                    .cloned()
                    .collect();
                let active_id = self.active_thread_id.clone();
                let running_id = if self.is_running {
                    self.active_thread_id.clone()
                } else {
                    None
                };

                let mut list = v_flex()
                    .id("thread-list")
                    .gap_1()
                    .px_2()
                    .overflow_y_scrollbar();
                if threads.is_empty() {
                    list = list.child(
                        div()
                            .px_3()
                            .py_4()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(st(if query.is_empty() {
                                tr.no_conversations
                            } else {
                                tr.no_matching_conversations
                            })),
                    );
                }
                for thread in threads {
                    let selected = active_id.as_deref() == Some(thread.id.as_str());
                    let is_running_thread = running_id.as_deref() == Some(thread.id.as_str());
                    let row_bg = if selected {
                        theme.sidebar_accent
                    } else {
                        theme.transparent
                    };
                    let row_fg = if selected {
                        theme.sidebar_accent_foreground
                    } else {
                        theme.sidebar_foreground
                    };
                    let row_hover = theme.list_hover;
                    let tid = thread.id.clone();
                    let tid_del = thread.id.clone();
                    let tid_move = thread.id.clone();
                    let menu_open = self.thread_project_menu.as_deref() == Some(thread.id.as_str());
                    let project_label = thread
                        .project_id
                        .as_ref()
                        .and_then(|pid| self.projects.iter().find(|p| &p.id == pid))
                        .map(|p| p.name.clone());
                    let updated = short_time(&thread.updated_at);
                    let subtitle = if is_running_thread {
                        tf(tr.working_elapsed, &[&updated])
                    } else {
                        updated
                    };
                    let subtitle = match project_label {
                        Some(name) => format!("{subtitle} · {name}"),
                        None => subtitle,
                    };
                    let row_group = SharedString::from(format!("thread-group-{}", thread.id));
                    list = list.child(
                        h_flex()
                            .id(SharedString::from(format!("thread-row-{}", thread.id)))
                            .group(row_group.clone())
                            .w_full()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_2()
                            .rounded(theme.radius)
                            .border_1()
                            .border_color(if selected {
                                theme.list_active_border
                            } else {
                                theme.transparent
                            })
                            .bg(row_bg)
                            .text_color(row_fg)
                            .hover(move |this| this.bg(row_hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.select_thread(tid.clone(), cx);
                            }))
                            .child(
                                div().flex_1().min_w_0().overflow_hidden().child(
                                    v_flex()
                                        .gap_0()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(if selected {
                                                    FontWeight::MEDIUM
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_ellipsis()
                                                .child(st(display_thread_title(&thread.title, tr))),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(if selected {
                                                    row_fg.opacity(0.75)
                                                } else {
                                                    theme.muted_foreground
                                                })
                                                .text_ellipsis()
                                                .child(st(subtitle)),
                                        ),
                                ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_0()
                                    .flex_shrink_0()
                                    .when(selected, |this| this.visible())
                                    .when(!selected, |this| {
                                        this.invisible()
                                            .group_hover(row_group, |style| style.visible())
                                    })
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "move-{}",
                                            thread.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .min_w(px(26.))
                                        .min_h(px(26.))
                                        .icon(IconName::Folder)
                                        .tooltip(tr.move_to_project)
                                        .accessibility_label(tr.move_to_project)
                                        .on_click(
                                            cx.listener(move |this, _, _window, cx| {
                                                cx.stop_propagation();
                                                if this.thread_project_menu.as_deref()
                                                    == Some(tid_move.as_str())
                                                {
                                                    this.thread_project_menu = None;
                                                } else {
                                                    this.thread_project_menu =
                                                        Some(tid_move.clone());
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "del-{}",
                                            thread.id
                                        )))
                                        .ghost()
                                        .xsmall()
                                        .min_w(px(26.))
                                        .min_h(px(26.))
                                        .icon(IconName::Delete)
                                        .tooltip(tr.delete_chat)
                                        .accessibility_label(tr.delete_chat)
                                        .on_click(
                                            cx.listener(move |this, _, _window, cx| {
                                                cx.stop_propagation();
                                                this.delete_thread(tid_del.clone(), cx);
                                            }),
                                        ),
                                    ),
                            ),
                    );
                    if menu_open {
                        let current_project = thread.project_id.clone();
                        let mut menu = v_flex()
                            .gap_1()
                            .mx_2()
                            .mb_2()
                            .p_2()
                            .rounded(theme.radius)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border);
                        menu = menu.child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(st(tr.move_to_project)),
                        );
                        // Move out of any project.
                        let out_tid = thread.id.clone();
                        let is_none = current_project.is_none();
                        menu = menu.child(
                            Button::new(SharedString::from(format!(
                                "move-thread-none-{}",
                                thread.id
                            )))
                            .ghost()
                            .xsmall()
                            .w_full()
                            .label(if is_none {
                                format!("{} · {}", tr.no_project, tr.project_current_badge)
                            } else {
                                tr.no_project.to_string()
                            })
                            .on_click(cx.listener(
                                move |this, _, _window, cx| {
                                    this.commands
                                        .unbounded_send(WorkerCommand::AssignThreadToProject {
                                            thread_id: out_tid.clone(),
                                            project_id: None,
                                        })
                                        .ok();
                                    this.thread_project_menu = None;
                                    cx.notify();
                                },
                            )),
                        );
                        let projects: Vec<ProjectItem> = self
                            .projects
                            .iter()
                            .filter(|p| p.trashed_at.is_none())
                            .cloned()
                            .collect();
                        if projects.is_empty() {
                            menu = menu.child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.no_projects)),
                            );
                        }
                        for project in projects {
                            let pid = project.id.clone();
                            let target_tid = thread.id.clone();
                            let is_current =
                                current_project.as_deref() == Some(project.id.as_str());
                            let label = if is_current {
                                format!("{} · {}", project.name, tr.project_current_badge)
                            } else {
                                project.name.clone()
                            };
                            menu =
                                menu.child(
                                    Button::new(SharedString::from(format!(
                                        "move-thread-{}-{}",
                                        thread.id, project.id
                                    )))
                                    .ghost()
                                    .xsmall()
                                    .w_full()
                                    .label(label)
                                    .on_click(cx.listener(move |this, _, _window, cx| {
                                        this.commands
                                            .unbounded_send(WorkerCommand::AssignThreadToProject {
                                                thread_id: target_tid.clone(),
                                                project_id: Some(pid.clone()),
                                            })
                                            .ok();
                                        this.thread_project_menu = None;
                                        cx.notify();
                                    })),
                                );
                        }
                        list = list.child(menu);
                    }
                }
                sidebar = sidebar.child(div().flex_1().min_h_0().child(list));
            } else {
                sidebar = sidebar.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(match self.sidebar_view {
                            SidebarView::Search => tr.sidebar_desc_search,
                            SidebarView::Tasks => tr.sidebar_desc_tasks,
                            SidebarView::Stats => tr.sidebar_desc_stats,
                            SidebarView::Agent => tr.sidebar_desc_agent,
                            SidebarView::Projects => tr.sidebar_desc_projects,
                            SidebarView::Settings => tr.sidebar_desc_settings,
                            SidebarView::Infrastructure => tr.infra_empty_detail,
                            SidebarView::Account => tr.account_subtitle,
                        }),
                );
                sidebar = sidebar.child(div().flex_1());
            }
        }

        // Footer: theme toggle + status
        sidebar =
            sidebar.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_3()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(theme.muted)
                            .child(div().size(px(7.)).rounded_full().bg(if self.is_running {
                                theme.warning
                            } else {
                                theme.success
                            }))
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                if self.is_running {
                                    tr.agent_running
                                } else {
                                    tr.ready
                                },
                            )),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("language-toggle")
                                    .ghost()
                                    .xsmall()
                                    .min_w(px(28.))
                                    .min_h(px(28.))
                                    .icon(IconName::Globe)
                                    .label(self.lang.short_label())
                                    .tooltip(tr.switch_language)
                                    .accessibility_label(tr.switch_language)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_language(window, cx)
                                    })),
                            )
                            .child(
                                Button::new("theme-toggle")
                                    .ghost()
                                    .xsmall()
                                    .min_w(px(28.))
                                    .min_h(px(28.))
                                    .icon(if self.dark {
                                        IconName::Sun
                                    } else {
                                        IconName::Moon
                                    })
                                    .tooltip(if self.dark {
                                        tr.switch_to_light
                                    } else {
                                        tr.switch_to_dark
                                    })
                                    .accessibility_label(if self.dark {
                                        tr.switch_to_light
                                    } else {
                                        tr.switch_to_dark
                                    })
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_theme(window, cx)
                                    })),
                            ),
                    ),
            );
        sidebar.into_any_element()
    }

    pub(super) fn render_sidebar_rail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let nav_items = self.nav_items_for_plane(tr);
        let plane_dropdown = self.render_plane_dropdown("plane-switcher", true, cx);

        let mut rail = v_flex()
            .w(px(68.))
            .h_full()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .py_3()
            .rounded(px(16.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .shadow_sm()
            .overflow_hidden()
            .text_color(theme.sidebar_foreground)
            .child(
                div()
                    .size(px(32.))
                    .rounded(theme.radius_lg)
                    .bg(theme.primary)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(IconName::Bot)
                            .small()
                            .text_color(theme.primary_foreground),
                    ),
            )
            .child(plane_dropdown)
            .child(
                Button::new("toggle-sidebar")
                    .ghost()
                    .small()
                    .icon(IconName::PanelLeftOpen)
                    .tooltip(tr.expand_sidebar)
                    .accessibility_label(tr.expand_sidebar)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.sidebar_open = true;
                        cx.notify();
                    })),
            );

        for (view, tab, key, label, icon) in nav_items {
            let selected = if view == SidebarView::Search && self.nav_plane == NavPlane::Data {
                self.sidebar_search_open
            } else {
                match tab {
                    Some(tab) => self.sidebar_view == SidebarView::Agent && self.agent_tab == tab,
                    None => self.sidebar_view == view,
                }
            };
            rail = rail.child(
                Button::new(SharedString::from(format!("nav-{key}")))
                    .ghost()
                    .small()
                    .toggled(selected)
                    .icon(icon)
                    .tooltip(label)
                    .accessibility_label(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if view == SidebarView::Search && this.nav_plane == NavPlane::Data {
                            this.toggle_sidebar_search(window, cx);
                        } else if let Some(tab) = tab {
                            this.open_agent_tab(tab, cx);
                        } else {
                            this.open_sidebar_view(view, cx);
                        }
                    })),
            );
        }

        rail = rail
            .child(
                Button::new("new-chat")
                    .primary()
                    .small()
                    .icon(IconName::Plus)
                    .tooltip(tr.new_chat)
                    .accessibility_label(tr.new_chat)
                    .on_click(cx.listener(|this, _, _window, cx| {
                        this.sidebar_open = true;
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::new("language-toggle")
                    .ghost()
                    .small()
                    .icon(IconName::Globe)
                    .tooltip(tr.switch_language)
                    .accessibility_label(tr.switch_language)
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_language(window, cx))),
            )
            .child(
                Button::new("theme-toggle")
                    .ghost()
                    .small()
                    .icon(if self.dark {
                        IconName::Sun
                    } else {
                        IconName::Moon
                    })
                    .tooltip(if self.dark {
                        tr.switch_to_light
                    } else {
                        tr.switch_to_dark
                    })
                    .accessibility_label(if self.dark {
                        tr.switch_to_light
                    } else {
                        tr.switch_to_dark
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_theme(window, cx))),
            );

        rail.into_any_element()
    }
}
