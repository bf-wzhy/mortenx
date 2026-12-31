use super::*;

impl MortenxApp {
    pub(super) fn render_message(&self, msg: UiMessage, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let collapsible = match msg.role.as_str() {
            "assistant" => !msg.tool_calls.is_empty(),
            "tool" => true,
            _ => false,
        };
        let expanded = self.expanded_chat_messages.contains(&msg.id);
        if collapsible && !expanded {
            let toggle_id = msg.id.clone();
            let (title_text, preview_text, icon, icon_color, title_color, border) =
                if msg.role == "assistant" {
                    let names = msg
                        .tool_calls
                        .iter()
                        .map(|c| c.name.clone())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let tool_summary = tf(
                        tr.chat_tool_calls_summary,
                        &[&msg.tool_calls.len().to_string(), &names],
                    );
                    let preview = if msg.content.trim().is_empty() {
                        String::new()
                    } else {
                        single_line_preview(&msg.content)
                    };
                    (
                        tool_summary,
                        preview,
                        IconName::Bot,
                        theme.primary,
                        theme.foreground,
                        theme.border,
                    )
                } else {
                    let name = msg.tool_name.clone().unwrap_or_else(|| "tool".into());
                    let title = if msg.is_error {
                        tf(tr.tool_error, &[&name])
                    } else {
                        tf(tr.tool_result, &[&name])
                    };
                    let preview = if msg.content.trim().is_empty() {
                        String::new()
                    } else {
                        single_line_preview(&msg.content)
                    };
                    let color = if msg.is_error {
                        theme.danger
                    } else {
                        theme.muted_foreground
                    };
                    let border = if msg.is_error {
                        theme.danger
                    } else {
                        theme.border
                    };
                    (
                        title,
                        preview,
                        if msg.is_error {
                            IconName::CircleAlert
                        } else {
                            IconName::SquareTerminal
                        },
                        color,
                        color,
                        border,
                    )
                };
            let avatar = if msg.role == "assistant" {
                div()
                    .size(px(28.))
                    .rounded_full()
                    .bg(theme.secondary)
                    .border_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::Bot).small().text_color(theme.primary))
            } else {
                div().size(px(28.)).flex_shrink_0()
            };
            return h_flex()
                .w_full()
                .items_start()
                .gap_3()
                .child(avatar)
                .child(
                    v_flex()
                        .id(SharedString::from(format!("msg-{}", msg.id)))
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .px_3()
                        .py_2()
                        .rounded(theme.radius)
                        .bg(theme.colors.list)
                        .border_1()
                        .border_color(border)
                        .cursor_pointer()
                        .hover(|this| this.bg(theme.list_hover))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.expanded_chat_messages.insert(toggle_id.clone());
                            cx.notify();
                        }))
                        .child(
                            h_flex().items_center().justify_between().gap_2().child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(Icon::new(icon).xsmall().text_color(icon_color))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(title_color)
                                            .text_ellipsis()
                                            .child(st(title_text)),
                                    ),
                            ),
                        )
                        .when(!preview_text.is_empty(), |this| {
                            this.child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(st(preview_text)),
                            )
                        }),
                )
                .into_any_element();
        }
        let id = SharedString::from(format!("md-{}", msg.id));
        match msg.role.as_str() {
            "user" => h_flex()
                .id(SharedString::from(format!("msg-{}", msg.id)))
                .test_support()
                .w_full()
                .justify_end()
                .child(
                    div()
                        .max_w(px(720.))
                        .bg(theme.primary)
                        .text_color(theme.primary_foreground)
                        .rounded(theme.radius_lg)
                        .px_4()
                        .py_3()
                        .child(
                            TextView::markdown(
                                SharedString::from(format!("md-{}", msg.id)),
                                msg.content.clone(),
                            )
                            .selectable(true)
                            .text_color(theme.primary_foreground),
                        ),
                )
                .into_any_element(),
            "assistant" => {
                let mut content = v_flex().flex_1().min_w_0().gap_2();
                for call in &msg.tool_calls {
                    let args_short = truncate_chars(&call.arguments.replace('\n', " "), 160);
                    content = content.child(
                        h_flex()
                            .gap_2()
                            .items_start()
                            .px_3()
                            .py_2()
                            .rounded(theme.radius)
                            .bg(theme.colors.list)
                            .border_1()
                            .border_color(theme.border)
                            .shadow_xs()
                            .child(
                                Icon::new(IconName::SquareTerminal)
                                    .small()
                                    .text_color(theme.muted_foreground),
                            )
                            .child(
                                v_flex()
                                    .gap_0()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(theme.foreground)
                                            .child(st(tf(tr.tool_call, &[&call.name]))),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(theme.mono_font_family.clone())
                                            .text_color(theme.muted_foreground)
                                            .text_ellipsis()
                                            .child(st(args_short)),
                                    ),
                            ),
                    );
                }
                if !msg.content.trim().is_empty() {
                    content = content.child(
                        div().w_full().min_w_0().text_color(theme.foreground).child(
                            TextView::markdown(id.to_string(), msg.content.clone())
                                .selectable(true)
                                .text_color(theme.foreground),
                        ),
                    );
                } else if msg.tool_calls.is_empty() {
                    content = content.child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.empty_response)),
                    );
                }
                let toggle_id = msg.id.clone();
                h_flex()
                    .id(SharedString::from(format!("msg-{}", msg.id)))
                    .test_support()
                    .w_full()
                    .items_start()
                    .gap_3()
                    .when(collapsible, |this| {
                        this.cursor_pointer().on_click(cx.listener(
                            move |this, _: &ClickEvent, _window, cx| {
                                this.expanded_chat_messages.remove(&toggle_id);
                                cx.notify();
                            },
                        ))
                    })
                    .child(
                        div()
                            .size(px(28.))
                            .rounded_full()
                            .bg(theme.secondary)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(IconName::Bot).small().text_color(theme.primary)),
                    )
                    .child(content)
                    .into_any_element()
            }
            "tool" => {
                let name = msg.tool_name.clone().unwrap_or_else(|| "tool".into());
                let content = truncate_chars(&msg.content, 4000);
                let border = if msg.is_error {
                    theme.danger
                } else {
                    theme.border
                };
                let title_color = if msg.is_error {
                    theme.danger
                } else {
                    theme.muted_foreground
                };
                let toggle_id = msg.id.clone();
                let card = v_flex()
                    .id(SharedString::from(format!("msg-card-{}", msg.id)))
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .rounded(theme.radius)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(border)
                    .cursor_pointer()
                    .hover(|this| this.bg(theme.list_hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.expanded_chat_messages.remove(&toggle_id);
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(if msg.is_error {
                                    IconName::CircleAlert
                                } else {
                                    IconName::SquareTerminal
                                })
                                .xsmall()
                                .text_color(title_color),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(title_color)
                                    .child(st(if msg.is_error {
                                        tf(tr.tool_error, &[&name])
                                    } else {
                                        tf(tr.tool_result, &[&name])
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(theme.mono_font_family.clone())
                            .text_color(theme.foreground)
                            .child(st(content)),
                    );
                h_flex()
                    .id(SharedString::from(format!("msg-{}", msg.id)))
                    .test_support()
                    .w_full()
                    .items_start()
                    .gap_3()
                    .child(div().w(px(28.)).flex_shrink_0())
                    .child(card)
                    .into_any_element()
            }
            _ => h_flex()
                .id(SharedString::from(format!("msg-{}", msg.id)))
                .test_support()
                .w_full()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(st(format!("[{}] {}", msg.role, msg.content))),
                )
                .into_any_element(),
        }
    }

    pub(super) fn render_welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let suggestions = [tr.suggestion_1, tr.suggestion_2, tr.suggestion_3];
        let mut cards = v_flex().gap_2().w_full().max_w(px(560.));
        for (idx, text) in suggestions.iter().enumerate() {
            let text_owned = text.to_string();
            cards = cards.child(
                h_flex()
                    .id(SharedString::from(format!("suggestion-{idx}")))
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .rounded(theme.radius_lg)
                    .bg(theme.colors.list)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_xs()
                    .cursor_pointer()
                    .hover(|this| {
                        this.bg(theme.list_hover)
                            .border_color(theme.primary.opacity(0.45))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        let text = text_owned.clone();
                        this.composer
                            .update(cx, |state, cx| state.set_value(text, window, cx));
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.foreground)
                            .child(st(*text)),
                    )
                    .child(
                        Icon::new(IconName::ArrowRight)
                            .xsmall()
                            .text_color(theme.muted_foreground),
                    ),
            );
        }
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_4()
            .px_6()
            .child(
                div()
                    .size(px(56.))
                    .rounded_full()
                    .bg(theme.primary.opacity(0.12))
                    .border_1()
                    .border_color(theme.primary.opacity(0.35))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::Bot).large().text_color(theme.primary)),
            )
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.foreground)
                            .child(st(tr.welcome_title)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(st(tr.welcome_subtitle)),
                    ),
            )
            .child(cards)
            .into_any_element()
    }

    pub(super) fn render_chat_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let model = self.selected_model().cloned();
        let status = if self.is_running {
            let elapsed = self
                .run_started_at
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0)
                .to_string();
            tf(
                tr.running_elapsed,
                &[self.status_text(&self.run_status), &elapsed],
            )
        } else {
            self.status_text(&self.run_status).to_string()
        };
        let status_color = if self.run_error.is_some() {
            theme.danger
        } else if self.is_running {
            theme.warning
        } else if self.run_status == "success" {
            theme.success
        } else {
            theme.muted_foreground
        };

        // Header
        let model_label = match &model {
            Some(m) => format!("{}  ·  {}", m.display_name, m.model),
            None => tr.model.into(),
        };
        let thread_actions = {
            let app = cx.entity();
            let trigger_width = self.dropdown_width("thread-actions");
            let width_prepaint = trigger_width.clone();
            let dropdown = Button::new("thread-actions")
                .ghost()
                .small()
                .icon(IconName::EllipsisVertical)
                .label(tr.thread_actions)
                .tooltip(tr.thread_actions)
                .accessibility_label(tr.thread_actions)
                .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                    let rename_app = app.clone();
                    let fork_app = app.clone();
                    let export_app = app.clone();
                    let width = trigger_width.get();
                    let menu = if width > px(0.) {
                        menu.min_w(width).max_w(width)
                    } else {
                        menu.min_w(px(160.))
                    };
                    menu.item(
                        PopupMenuItem::element(move |_, cx| {
                            let fg = cx.theme().foreground;
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::Replace).xsmall().text_color(fg))
                                .child(div().text_sm().child(st(tr.rename_chat)))
                        })
                        .accessibility_label(tr.rename_chat)
                        .on_click(move |_, window, cx| {
                            rename_app.update(cx, |this, cx| {
                                this.open_thread_dialog(ThreadDialog::Rename, window, cx)
                            });
                        }),
                    )
                    .item(
                        PopupMenuItem::element(move |_, cx| {
                            let fg = cx.theme().foreground;
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::Network).xsmall().text_color(fg))
                                .child(div().text_sm().child(st(tr.fork_chat)))
                        })
                        .accessibility_label(tr.fork_chat)
                        .on_click(move |_, window, cx| {
                            fork_app.update(cx, |this, cx| {
                                this.open_thread_dialog(ThreadDialog::Fork, window, cx)
                            });
                        }),
                    )
                    .item(
                        PopupMenuItem::element(move |_, cx| {
                            let fg = cx.theme().foreground;
                            h_flex()
                                .w_full()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::ExternalLink).xsmall().text_color(fg))
                                .child(div().text_sm().child(st(tr.export_chat)))
                        })
                        .accessibility_label(tr.export_chat)
                        .on_click(move |_, window, cx| {
                            export_app.update(cx, |this, cx| {
                                this.open_thread_dialog(ThreadDialog::Export, window, cx)
                            });
                        }),
                    )
                });
            div()
                .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
                .child(dropdown)
                .into_any_element()
        };
        let model_switcher = {
            let app = cx.entity();
            let models = self.models.clone();
            let selected_idx = self.selected_model_idx;
            let trigger_width = self.dropdown_width("model-switcher");
            let width_prepaint = trigger_width.clone();
            let dropdown = Button::new("model-switcher")
                .ghost()
                .small()
                .label(model_label)
                .dropdown_caret(true)
                .tooltip(tr.model_switcher_tooltip)
                .accessibility_label(tr.model)
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    let width = trigger_width.get();
                    let menu = menu.scrollable(true);
                    let menu = if width > px(0.) {
                        menu.min_w(width).max_w(width)
                    } else {
                        menu.min_w(px(300.))
                    };
                    if models.is_empty() {
                        return menu.item(PopupMenuItem::new(tr.model).disabled(true));
                    }
                    models.iter().enumerate().fold(menu, |menu, (idx, m)| {
                        let display = m.display_name.clone();
                        let wire = m.model.clone();
                        let label = format!("{display}  ·  {wire}");
                        let app = app.clone();
                        menu.item(
                            PopupMenuItem::element(move |_, cx| {
                                let muted = cx.theme().muted_foreground;
                                h_flex()
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .gap_4()
                                    .child(div().text_sm().child(st(display.clone())))
                                    .child(
                                        div().text_xs().text_color(muted).child(st(wire.clone())),
                                    )
                            })
                            .accessibility_label(label)
                            .checked(idx == selected_idx)
                            .on_click(move |_, _, cx| {
                                app.update(cx, |this, cx| {
                                    this.selected_model_idx = idx;
                                    cx.notify();
                                });
                            }),
                        )
                    })
                });
            div()
                .on_prepaint(move |bounds, _, _| width_prepaint.set(bounds.size.width))
                .child(dropdown)
                .into_any_element()
        };
        let header = h_flex()
            .h(px(52.))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .px_5()
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .min_w_0()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .text_ellipsis()
                            .child(st(display_thread_title(&self.active_thread_title, tr))),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(theme.muted)
                            .flex_shrink_0()
                            .child(div().size(px(6.)).rounded_full().bg(status_color))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(status)),
                            ),
                    )
                    .child(thread_actions),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(model_switcher)
                    .child(div().h(px(18.)).w_px().bg(theme.border).flex_shrink_0())
                    .child(
                        Button::new("toggle-right-panel")
                            .ghost()
                            .small()
                            .icon(if self.right_panel_open {
                                IconName::PanelRightClose
                            } else {
                                IconName::PanelRightOpen
                            })
                            .tooltip(if self.right_panel_open {
                                tr.hide_panel
                            } else {
                                tr.show_panel
                            })
                            .accessibility_label(if self.right_panel_open {
                                tr.hide_panel
                            } else {
                                tr.show_panel
                            })
                            .on_click(cx.listener(|this, _, _window, cx| {
                                this.right_panel_open = !this.right_panel_open;
                                cx.notify();
                            })),
                    ),
            );

        header.into_any_element()
    }

    pub(super) fn render_chat_composer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        // Composer
        let mut composer_box = v_flex()
            .gap_0()
            .rounded(theme.radius_lg)
            .bg(theme.input_background())
            .border_1()
            .border_color(theme.input)
            .px_3()
            .pt_3()
            .pb_2();
        if let Some(err) = &self.run_error {
            composer_box = composer_box.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .pb_2()
                    .text_color(theme.danger)
                    .child(Icon::new(IconName::CircleAlert).small())
                    .child(div().text_xs().child(st(err.clone()))),
            );
        }
        if let Some(err) = &self.error_banner {
            composer_box = composer_box.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .pb_2()
                    .text_color(theme.danger)
                    .child(Icon::new(IconName::CircleAlert).small())
                    .child(div().text_xs().child(st(err.clone()))),
            );
        }
        if let Some(notice) = &self.notice_banner {
            composer_box = composer_box.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .px_2()
                    .pb_2()
                    .text_color(theme.success)
                    .child(Icon::new(IconName::CircleCheck).small())
                    .child(div().text_xs().child(st(notice.clone()))),
            );
        }
        composer_box = composer_box
            .child(
                Textarea::new(&self.composer)
                    .accessibility_id("composer")
                    .appearance(false)
                    .bordered(false)
                    .w_full()
                    .text_color(theme.foreground),
            )
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .mt_1()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border.opacity(0.45))
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(st(tr.composer_hint)),
                            )
                            .when_some(self.usage, |this, usage| {
                                this.child(
                                    div().text_xs().text_color(theme.muted_foreground).child(st(
                                        tf(
                                            tr.tokens_usage,
                                            &[
                                                &usage.input_tokens.to_string(),
                                                &usage.output_tokens.to_string(),
                                            ],
                                        ),
                                    )),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .when(self.is_running, |this| {
                                if self.is_paused {
                                    this.child(
                                        Button::new("resume-run")
                                            .outline()
                                            .small()
                                            .icon(IconName::Play)
                                            .label(tr.resume_run)
                                            .on_click(cx.listener(|this, _, _window, cx| {
                                                this.resume_run(cx)
                                            })),
                                    )
                                } else {
                                    this.child(
                                        Button::new("pause-run")
                                            .outline()
                                            .small()
                                            .icon(IconName::Pause)
                                            .label(tr.pause_run)
                                            .on_click(cx.listener(|this, _, _window, cx| {
                                                this.pause_run(cx)
                                            })),
                                    )
                                }
                            })
                            .child(if self.is_running {
                                Button::new("stop-run")
                                    .danger()
                                    .small()
                                    .label(tr.stop)
                                    .on_click(
                                        cx.listener(|this, _, _window, cx| this.cancel_run(cx)),
                                    )
                                    .into_any_element()
                            } else {
                                Button::new("send-message")
                                    .primary()
                                    .small()
                                    .icon(IconName::ArrowUp)
                                    .label(tr.send)
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.send_message(window, cx),
                                    ))
                                    .into_any_element()
                            }),
                    ),
            );

        let composer_area = h_flex()
            .flex_shrink_0()
            .justify_center()
            .px_6()
            .pt_3()
            .pb_4()
            .border_t_1()
            .border_color(theme.border)
            .child(div().w_full().max_w(px(940.)).child(composer_box));

        composer_area.into_any_element()
    }

    pub(super) fn render_chat(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let tr = messages(self.lang);
        let header = self.render_chat_header(cx);

        // Messages / welcome
        let messages_area = if self.messages.is_empty() {
            div()
                .id("welcome-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.message_scroll)
                .child(self.render_welcome(cx))
        } else {
            let message_elements: Vec<AnyElement> = self
                .messages
                .clone()
                .into_iter()
                .map(|m| self.render_message(m, cx))
                .collect();
            div()
                .id("messages-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.message_scroll)
                .child(
                    h_flex().w_full().justify_center().px_6().py_5().child(
                        v_flex()
                            .w_full()
                            .max_w(px(940.))
                            .gap_5()
                            .children(message_elements)
                            .when(self.is_running, |this| {
                                this.child(
                                    h_flex()
                                        .w_full()
                                        .items_center()
                                        .gap_3()
                                        .px_2()
                                        .child(
                                            div()
                                                .size(px(28.))
                                                .rounded_full()
                                                .bg(theme.secondary)
                                                .border_1()
                                                .border_color(theme.border)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    Icon::new(IconName::Loader)
                                                        .small()
                                                        .text_color(theme.primary),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(theme.muted_foreground)
                                                .child(st(tr.working_indicator)),
                                        ),
                                )
                            }),
                    ),
                )
        };

        let composer_area = self.render_chat_composer(cx);

        let dialog_panel = if self.thread_dialog.is_some() {
            Some(self.render_thread_dialog(cx))
        } else {
            None
        };
        let approvals_panel = self.render_pending_approvals(cx);

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .when_some(dialog_panel, |this, panel| this.child(panel))
            .child(messages_area)
            .when_some(approvals_panel, |this, panel| this.child(panel))
            .child(composer_area)
            .into_any_element()
    }
}
