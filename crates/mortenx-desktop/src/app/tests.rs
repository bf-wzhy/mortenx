use super::{apply_theme, MortenxApp, NavPlane};
use crate::bridge::{Bridge, WorkerCommand, WorkerEvent};
use crate::types::{default_desktop_config, ActivityEntry};
use gpui_kit::base::Root;
use gpui_kit::component::ThemeMode;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{div, IntoElement, ParentElement as _, Styled as _};
use gpui_kit::{
    px, size, AnyWindowHandle, App, AppContext as _, Context, Entity, Pixels, Render, Size,
    TestAppContext, Window, WindowHandle,
};

fn open_window<V: Render>(
    cx: &mut TestAppContext,
    size: Option<Size<Pixels>>,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> (WindowHandle<Root>, Entity<V>) {
    let mut content = None;
    let build = |window: &mut Window, cx: &mut Context<Root>| {
        let view = build(window, cx);
        content = Some(view.clone());
        Root::new(view, window, cx)
    };
    let window = match size {
        Some(size) => cx.open_window(size, build),
        None => cx.add_window(build),
    };
    (window, content.expect("window builder ran"))
}

#[gpui_kit::test]
fn app_renders_navigates_and_streams_ui(cx: &mut TestAppContext) {
    use crate::types::{
        models_from_config, ProjectItem, ProjectUploadItem, ThreadSummary, UiMessage, UiToolCall,
        UsageInfo,
    };
    use futures::channel::mpsc;

    cx.update(gpui_kit::init);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".mortenx")).unwrap();
    std::fs::write(
        dir.path().join(".mortenx/preferences.json"),
        r#"{"language":"zh-CN"}"#,
    )
    .unwrap();
    let cfg = default_desktop_config();
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded::<WorkerCommand>();
    let (evt_tx, evt_rx) = mpsc::unbounded::<crate::bridge::WorkerEvent>();
    let bridge = Bridge {
        commands: cmd_tx,
        events: evt_rx,
    };
    let cfg_for_app = cfg.clone();
    let root = dir.path().to_path_buf();
    let (handle, app) = open_window(cx, Some(size(px(1280.), px(820.))), move |window, cx| {
        cx.new(|cx| MortenxApp::new(cfg_for_app.clone(), root.clone(), bridge, window, cx))
    });

    // Feed initial worker events on the test thread (deterministic scheduler).
    for event in [
        WorkerEvent::Ready {
            models: models_from_config(&cfg),
            default_model: Some("mock".into()),
            root: dir.path().display().to_string(),
            db_path: dir.path().join(".mortenx/mortenx.db").display().to_string(),
        },
        WorkerEvent::Threads { threads: vec![] },
        WorkerEvent::Skills {
            agent_id: None,
            skills: vec![],
        },
        WorkerEvent::Memory {
            agent_id: None,
            items: vec![],
            query: None,
        },
        WorkerEvent::McpServers {
            agent_id: None,
            servers: vec![],
        },
        WorkerEvent::Agents {
            agents: vec![crate::types::AgentItem {
                id: mortenx_runtime::BUILTIN_AGENT_ID.into(),
                name: "Default Agent".into(),
                description: "Built-in default agent used for new chats".into(),
                kind: "managed".into(),
                model: String::new(),
                system_prompt: String::new(),
                max_turns: 50,
                endpoint: String::new(),
                remote_agent: String::new(),
                api_key: String::new(),
                protocol: String::new(),
                command: String::new(),
                args: Vec::new(),
                skills: Vec::new(),
                knowledge_bases: Vec::new(),
                is_builtin: true,
                created_at: "2026-01-01T00:00:00Z".into(),
                updated_at: "2026-01-01T00:00:00Z".into(),
            }],
        },
        WorkerEvent::Projects { projects: vec![] },
    ] {
        evt_tx.unbounded_send(event).unwrap();
    }
    cx.run_until_parked();
    let models_loaded = cx.update(|cx| !app.read(cx).models.is_empty());
    assert!(models_loaded);
    assert_eq!(
        cx.update(|cx| app.read(cx).active_agent_id.clone()),
        Some(mortenx_runtime::BUILTIN_AGENT_ID.to_string())
    );

    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("new-chat").is_some());
        assert!(window.try_find("send-message").is_some());
        assert!(window.try_find("activity-scroll").is_some());
        assert!(window.try_find("panel-new-chat").is_none());
        assert!(window.try_find("run-activity-empty").is_none());

        // Localization: starts in Chinese, toggles to English and back.
        assert_eq!(window.find("nav-Search").label(), Some("搜索"));
        window.click("language-toggle", cx);
        window.render_frame(cx);
        assert_eq!(window.find("nav-Search").label(), Some("Search"));
        let root = app.read(cx).root.clone();
        let prefs = std::fs::read_to_string(root.join(".mortenx/preferences.json")).unwrap();
        assert!(prefs.contains("en-US"));
        window.click("language-toggle", cx);
        window.render_frame(cx);
        assert_eq!(window.find("nav-Search").label(), Some("搜索"));

        // Default plane is Chat; plane switcher is a dropdown in the brand header.
        assert!(window.try_find("plane-switcher").is_some());
        assert!(window.try_find("plane-data").is_none());
        assert!(window.try_find("plane-control").is_none());
        assert!(window.try_find("plane-infrastructure").is_none());
        assert!(window.try_find("nav-Search").is_some());
        assert!(window.try_find("nav-Sessions").is_none());
        assert!(window.try_find("nav-Tasks").is_none());
        assert!(window.try_find("nav-Stats").is_none());
        assert!(window.try_find("nav-Agents").is_none());

        let nav_keys = ["Search"];
        let icon_x: Vec<Pixels> = nav_keys
            .iter()
            .map(|l| {
                let id = format!("nav-icon-{l}");
                window.find(id).bounds().origin.x
            })
            .collect();
        let text_x: Vec<Pixels> = nav_keys
            .iter()
            .map(|l| {
                let id = format!("nav-text-{l}");
                window.find(id).bounds().origin.x
            })
            .collect();
        assert!(
            icon_x.windows(2).all(|w| w[0] == w[1]),
            "icon x mismatch: {icon_x:?}"
        );
        assert!(
            text_x.windows(2).all(|w| w[0] == w[1]),
            "label x mismatch: {text_x:?}"
        );
        assert!(
            text_x[0] > icon_x[0],
            "labels must sit to the right of icons"
        );
        let nav_left = window.find("nav-Search").bounds().origin.x;
        assert!(
            icon_x[0] > nav_left,
            "icons must be left-aligned inside padded nav row"
        );

        // Connections plane is intentionally empty; Data/Management switch views.
        app.update(cx, |this, cx| {
            this.switch_plane(NavPlane::Infrastructure, cx)
        });
        window.render_frame(cx);
        assert!(window.try_find("infra-empty").is_some());
        assert!(window.try_find("nav-Search").is_none());
        assert!(window.try_find("nav-Agents").is_none());

        app.update(cx, |this, cx| this.switch_plane(NavPlane::Data, cx));
        window.render_frame(cx);
        assert!(window.try_find("new-chat").is_some());
        assert!(window.try_find("send-message").is_some());
        assert!(window.try_find("nav-Search").is_some());

        app.update(cx, |this, cx| this.switch_plane(NavPlane::Control, cx));
        window.render_frame(cx);
        assert!(window.try_find("nav-Agents").is_none());
        assert!(window.try_find("nav-Skills").is_some());
        assert!(window.try_find("nav-Knowledge").is_some());
        assert!(window.try_find("nav-Mcp").is_some());
        assert!(window.try_find("nav-Account").is_some());
        assert!(window.try_find("nav-Tasks").is_some());
        assert!(window.try_find("nav-Stats").is_some());
        assert!(window.try_find("nav-Projects").is_none());
        assert!(window.try_find("nav-Settings").is_some());
        assert!(window.try_find("nav-Search").is_none());

        // Dedicated Agents plane lists agents in the sidebar and opens the selected agent detail.
        app.update(cx, |this, cx| this.switch_plane(NavPlane::Agents, cx));
        window.render_frame(cx);
        assert!(window.try_find("tab-agent").is_none());
        assert!(window.try_find("new-agent").is_some());
        assert!(window.try_find("new-agent-sidebar").is_some());
        assert!(window
            .try_find(format!(
                "sidebar-agent-{}",
                mortenx_runtime::BUILTIN_AGENT_ID
            ))
            .is_some());
        assert!(window.try_find("refresh-agents").is_some());
        assert!(window.try_find("agent-tab-agents").is_some());
        assert!(window.try_find("agent-tab-skills").is_some());
        assert!(window.try_find("agent-tab-knowledge").is_some());
        assert!(window.try_find("agent-tab-memory").is_some());
        assert!(window.try_find("agent-tab-mcp").is_some());
        assert!(window.try_find("agent-tab-sessions").is_some());
        assert!(window
            .try_find(format!("agent-row-{}", mortenx_runtime::BUILTIN_AGENT_ID))
            .is_some());
        assert!(window
            .try_find(format!(
                "delete-agent-{}",
                mortenx_runtime::BUILTIN_AGENT_ID
            ))
            .is_none());

        // Managed and Proxy creation forms use different fields/styles.
        window.click("new-agent", cx);
        window.render_frame(cx);
        assert!(window.try_find("agent-form-managed").is_some());
        assert!(window.try_find("agent-model-input").is_some());
        assert!(window.try_find("agent-max-turns-input").is_some());
        assert!(window.try_find("agent-endpoint-input").is_none());
        window.click("agent-type-proxy", cx);
        window.render_frame(cx);
        assert!(window.try_find("agent-form-proxy").is_some());
        assert!(window.try_find("agent-endpoint-input").is_some());
        assert!(window.try_find("agent-api-key-input").is_some());
        assert!(window.try_find("agent-model-input").is_none());
        window.click("cancel-agent-form", cx);
        window.render_frame(cx);
        assert!(window.try_find("agent-form-proxy").is_none());

        window.click("agent-tab-skills", cx);
        window.render_frame(cx);
        assert!(window.try_find("new-skill").is_some());
        assert!(window.try_find("refresh-skills").is_some());
        assert!(window.try_find("agent-tab-memory").is_some());
        assert!(window.try_find("agent-tab-mcp").is_some());
        assert!(window.try_find("agent-tab-sessions").is_some());

        window.click("agent-tab-memory", cx);
        window.render_frame(cx);
        assert!(window.try_find("add-memory").is_some());
        assert!(window.try_find("refresh-memory").is_some());
        assert!(window.try_find("new-skill").is_none());

        window.click("agent-tab-mcp", cx);
        window.render_frame(cx);
        assert!(window.try_find("new-skill").is_none());
        assert!(window.try_find("send-message").is_none());

        window.click("agent-tab-skills", cx);
        window.render_frame(cx);
        assert!(window.try_find("new-skill").is_some());

        app.update(cx, |this, cx| this.switch_plane(NavPlane::Projects, cx));
        window.render_frame(cx);
        assert!(window.try_find("new-project").is_some());
        assert!(window.try_find("create-project").is_some());
        assert!(window.try_find("nav-Settings").is_none());

        app.update(cx, |this, cx| this.switch_plane(NavPlane::Control, cx));
        window.render_frame(cx);
        window.click("nav-Settings", cx);
        window.render_frame(cx);
        assert!(window.try_find("settings-theme").is_none());
        assert!(window.try_find("settings-language").is_none());

        window.click("nav-Tasks", cx);
        window.render_frame(cx);
        assert!(window.try_find("refresh-tasks").is_some());
        assert!(window.try_find("new-task").is_some());

        window.click("nav-Stats", cx);
        window.render_frame(cx);
        assert!(window.try_find("refresh-stats").is_some());

        app.update(cx, |this, cx| this.switch_plane(NavPlane::Data, cx));
        window.render_frame(cx);
        window.click("nav-Search", cx);
        window.render_frame(cx);
        assert!(window.try_find("thread-search-input").is_some());
        assert!(window.try_find("thread-search-placeholder").is_some());
        assert!(window.try_find("global-search-input").is_none());
        assert!(window.try_find("send-message").is_some());
        window.click("thread-search-placeholder", cx);
        window.render_frame(cx);
        assert!(window.try_find("thread-search-placeholder").is_none());
        window.click("close-sidebar-search", cx);
        window.render_frame(cx);
        assert!(window.try_find("thread-search-input").is_none());

        app.update(cx, |this, cx| this.switch_plane(NavPlane::Data, cx));
        window.render_frame(cx);
        assert!(window.try_find("new-chat").is_some());
        assert!(window.try_find("send-message").is_some());
        window.click("tab-agent", cx);
        window.render_frame(cx);
        assert!(window.try_find("agent-panel-config").is_some());
        assert!(window.try_find("panel-agent-agents").is_none());
        assert!(window.try_find("panel-agent-skills").is_some());
        assert!(window.try_find("panel-agent-memory").is_some());
        assert!(window.try_find("panel-agent-mcp").is_some());
        // Agent tab is read-only: clicking resource rows must not navigate away.
        window.click("panel-agent-skills", cx);
        window.render_frame(cx);
        assert!(window.try_find("new-agent-sidebar").is_none());
        assert!(window.try_find("agent-panel-config").is_some());

        // Sidebar can be folded into an icon rail and expanded again.
        window.click("toggle-sidebar", cx);
        window.render_frame(cx);
        assert!(window.try_find("nav-icon-Search").is_none());
        assert!(window.try_find("toggle-sidebar").is_some());
        window.click("toggle-sidebar", cx);
        window.render_frame(cx);
        assert!(window.try_find("nav-icon-Search").is_some());
    })
    .unwrap();

    // Fill composer programmatically then click Send; the UI emits a worker command.
    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        app.update(cx, |app, cx| {
            app.active_agent_id = Some("agent_test".into());
            app.active_agent_name = Some("Test Agent".into());
            app.composer
                .update(cx, |state, cx| state.set_value("hello ui", window, cx));
        });
        window.render_frame(cx);
        window.click("send-message", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let text = loop {
        let command = cmd_rx
            .try_recv()
            .expect("send-message should emit WorkerCommand");
        match command {
            WorkerCommand::SendMessage { text, model, .. } => {
                assert_eq!(model.as_deref(), Some("mock"));
                break text;
            }
            _ => continue,
        }
    };
    assert_eq!(text, "hello ui");

    // Simulate the worker stream events for the new thread.
    let thread = ThreadSummary {
        id: "thread_ui_test".into(),
        title: "hello ui".into(),
        project_id: None,
        agent_id: None,
        updated_at: "2026-01-01T00:00:00.000Z".into(),
        created_at: "2026-01-01T00:00:00.000Z".into(),
    };
    let user_msg = UiMessage::user("hello ui");
    let mut intermediate = UiMessage::user("[mock] calling read_file");
    intermediate.id = "assistant_step".into();
    intermediate.role = "assistant".into();
    intermediate.tool_calls = vec![UiToolCall {
        id: "call_1".into(),
        name: "read_file".into(),
        arguments: "{\"path\":\"a.txt\"}".into(),
    }];
    let mut tool_msg = UiMessage::user("file content result\nsecond line");
    tool_msg.id = "tool_step".into();
    tool_msg.role = "tool".into();
    tool_msg.tool_name = Some("read_file".into());
    let mut assistant = UiMessage::user("[mock] hello ui");
    assistant.id = "assistant_final".into();
    assistant.role = "assistant".into();
    let usage = UsageInfo {
        input_tokens: 12,
        output_tokens: 8,
        total_tokens: 20,
    };
    for event in [
        WorkerEvent::ThreadCreated {
            thread: thread.clone(),
        },
        WorkerEvent::ThreadSelected {
            thread: thread.clone(),
            messages: vec![],
            artifacts: vec![],
        },
        WorkerEvent::Context {
            thread_id: thread.id.clone(),
            messages: vec![
                crate::types::ContextMessage {
                    id: "ctx_sys".into(),
                    role: "system".into(),
                    content: "system prompt".into(),
                    created_at: Some("2026-01-01T00:00:00Z".into()),
                    hidden: false,
                    bytes: 13,
                    tokens: 8,
                },
                crate::types::ContextMessage {
                    id: "ctx_long".into(),
                    role: "tool".into(),
                    content: "x".repeat(420),
                    created_at: Some("2026-01-01T00:03:00Z".into()),
                    hidden: false,
                    bytes: 420,
                    tokens: 109,
                },
                crate::types::ContextMessage {
                    id: "ctx_old".into(),
                    role: "user".into(),
                    content: "hello ui".into(),
                    created_at: Some("2026-01-01T00:01:00Z".into()),
                    hidden: false,
                    bytes: 8,
                    tokens: 6,
                },
                crate::types::ContextMessage {
                    id: "ctx_new".into(),
                    role: "assistant".into(),
                    content: "[mock] hello ui".into(),
                    created_at: Some("2026-01-01T00:02:00Z".into()),
                    hidden: false,
                    bytes: 16,
                    tokens: 10,
                },
                crate::types::ContextMessage {
                    id: "ctx_tool".into(),
                    role: "tool".into(),
                    content: "tool result".into(),
                    created_at: Some("2026-01-01T00:01:30Z".into()),
                    hidden: false,
                    bytes: 11,
                    tokens: 7,
                },
            ],
        },
        WorkerEvent::Transcript {
            thread_id: thread.id.clone(),
            messages: vec![user_msg.clone()],
        },
        WorkerEvent::RunStarted {
            thread_id: thread.id.clone(),
            run_id: "run_ui_test".into(),
            model: "mock-1".into(),
        },
        WorkerEvent::Transcript {
            thread_id: thread.id.clone(),
            messages: vec![
                user_msg.clone(),
                intermediate.clone(),
                tool_msg.clone(),
                assistant.clone(),
            ],
        },
        WorkerEvent::Title {
            thread_id: thread.id.clone(),
            title: "hello ui".into(),
        },
        WorkerEvent::Usage {
            thread_id: thread.id.clone(),
            run_id: "run_ui_test".into(),
            usage,
        },
        WorkerEvent::RunFinished {
            thread_id: thread.id.clone(),
            run_id: "run_ui_test".into(),
            status: "success".into(),
            error: None,
            stop_reason: None,
            title: Some("hello ui".into()),
            usage: Some(usage),
        },
    ] {
        evt_tx.unbounded_send(event).unwrap();
    }
    cx.run_until_parked();
    cx.run_until_parked();

    let mut old_activity = ActivityEntry::new("tool_start", "read_file", "{\"path\":\"a.txt\"}");
    old_activity.id = "event-1".into();
    old_activity.created_at = "2099-01-01T00:00:01.000Z".into();
    old_activity.raw = "{\"seq\":1,\"event_type\":\"tool.start\",\"content\":{}}".into();
    old_activity.seq = Some(1);
    let mut new_activity = ActivityEntry::new("mcp", "", "filesystem");
    new_activity.id = "event-2".into();
    new_activity.created_at = "2099-01-01T00:00:02.000Z".into();
    new_activity.raw = "{\"seq\":2,\"event_type\":\"custom.mcp\",\"content\":{}}".into();
    new_activity.seq = Some(2);
    let mut message_activity = ActivityEntry::new("message", "", "hello delta");
    message_activity.id = "event-3".into();
    message_activity.created_at = "2099-01-01T00:00:03.000Z".into();
    message_activity.raw = "{\"seq\":3,\"event_type\":\"message.assistant\",\"content\":{}}".into();
    message_activity.seq = Some(3);
    let mut delta_activity = ActivityEntry::new("delta", "", "hel");
    delta_activity.id = "event-4".into();
    delta_activity.created_at = "2099-01-01T00:00:04.000Z".into();
    delta_activity.raw = "{\"seq\":4,\"event_type\":\"message.delta\",\"content\":{}}".into();
    delta_activity.seq = Some(4);
    delta_activity.group_id = Some("event-3".into());
    evt_tx
        .unbounded_send(WorkerEvent::ActivityTimeline {
            thread_id: "thread_ui_test".into(),
            entries: vec![old_activity, new_activity, message_activity, delta_activity],
        })
        .unwrap();
    cx.run_until_parked();
    cx.run_until_parked();

    let state = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.messages.len(),
            app.active_thread_id.clone(),
            app.active_thread_title.clone(),
            app.usage.is_some(),
            app.activity.len(),
            app.is_running,
        )
    });
    assert!(state.0 >= 2, "messages: {}", state.0);
    assert_eq!(state.1.as_deref(), Some("thread_ui_test"));
    assert_eq!(state.2, "hello ui");
    assert!(state.3);
    assert!(state.4 > 0);
    assert!(!state.5);
    // Re-render after completion to assert the final chat UI stays healthy.
    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("send-message").is_some());
        assert!(window.try_find("tab-files").is_some());
        assert!(window.try_find("tab-context").is_some());
        assert!(window.try_find("toggle-right-panel").is_some());
        window.click("tab-activity", cx);
        window.render_frame(cx);
        assert!(window.try_find("activity-event-1").is_some());
        assert!(window.try_find("activity-event-2").is_some());
        assert!(window.try_find("activity-event-3").is_some());
        // message.delta events are folded under their parent message.
        assert!(window.try_find("activity-event-4").is_none());
        assert!(window.try_find("activity-delta-event-4").is_none());
        window.click("activity-event-3", cx);
        window.render_frame(cx);
        assert!(window.try_find("activity-delta-event-4").is_some());
        window.click("activity-event-3", cx);
        window.render_frame(cx);
        assert!(window.try_find("activity-delta-event-4").is_none());
        assert!(!app.read(cx).expanded_activity.contains("event-2"));
        let y_new = window.find("activity-event-2").bounds().origin.y;
        let y_old = window.find("activity-event-1").bounds().origin.y;
        assert!(y_new < y_old, "newer activity must render on top");
        let collapsed_height = window.find("activity-event-2").bounds().size.height;
        window.click("activity-event-2", cx);
        window.render_frame(cx);
        assert!(app.read(cx).expanded_activity.contains("event-2"));
        let expanded_height = window.find("activity-event-2").bounds().size.height;
        assert!(expanded_height > collapsed_height);
        window.click("activity-event-2", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).expanded_activity.contains("event-2"));

        // Historical intermediate assistant/tool messages collapse by default;
        // user question and final answer stay expanded.
        assert!(window.try_find("msg-assistant_final").is_some());
        assert!(window.try_find("msg-assistant_step").is_some());
        assert!(window.try_find("msg-tool_step").is_some());
        assert!(!app
            .read(cx)
            .expanded_chat_messages
            .contains("assistant_step"));
        assert!(!app.read(cx).expanded_chat_messages.contains("tool_step"));

        let collapsed_tool_height = window.find("msg-tool_step").bounds().size.height;
        window.click("msg-tool_step", cx);
        window.render_frame(cx);
        assert!(app.read(cx).expanded_chat_messages.contains("tool_step"));
        let expanded_tool_height = window.find("msg-tool_step").bounds().size.height;
        assert!(expanded_tool_height > collapsed_tool_height);
        window.click("msg-tool_step", cx);
        window.render_frame(cx);
        assert!(!app.read(cx).expanded_chat_messages.contains("tool_step"));

        let collapsed_step_height = window.find("msg-assistant_step").bounds().size.height;
        window.click("msg-assistant_step", cx);
        window.render_frame(cx);
        assert!(app
            .read(cx)
            .expanded_chat_messages
            .contains("assistant_step"));
        let expanded_step_height = window.find("msg-assistant_step").bounds().size.height;
        assert!(expanded_step_height > collapsed_step_height);
        window.click("msg-assistant_step", cx);
        window.render_frame(cx);
        assert!(!app
            .read(cx)
            .expanded_chat_messages
            .contains("assistant_step"));

        // Context tab shows all role categories and messages newest-first.
        window.click("tab-context", cx);
        window.render_frame(cx);
        assert!(window.try_find("context-msg-ctx_sys").is_some());
        assert!(window.try_find("context-msg-ctx_old").is_some());
        assert!(window.try_find("context-msg-ctx_new").is_some());
        assert!(window.try_find("context-msg-ctx_tool").is_some());
        assert!(window.try_find("context-msg-ctx_long").is_some());
        let y_long = window.find("context-msg-ctx_long").bounds().origin.y;
        let y_new = window.find("context-msg-ctx_new").bounds().origin.y;
        let y_tool = window.find("context-msg-ctx_tool").bounds().origin.y;
        let y_old = window.find("context-msg-ctx_old").bounds().origin.y;
        assert!(y_long < y_new, "newest message should be first");
        assert!(y_new < y_tool, "messages should be time-descending");
        assert!(y_tool < y_old, "messages should be time-descending");

        // Long context messages are collapsed by default and toggle on click.
        let collapsed_height = window.find("context-msg-ctx_long").bounds().size.height;
        let expanded_before = app.read(cx).expanded_context_messages.contains("ctx_long");
        assert!(!expanded_before);
        window.click("context-msg-ctx_long", cx);
        window.render_frame(cx);
        let expanded_after = app.read(cx).expanded_context_messages.contains("ctx_long");
        assert!(expanded_after);
        let expanded_height = window.find("context-msg-ctx_long").bounds().size.height;
        assert!(
            expanded_height > collapsed_height,
            "expanded message should be taller"
        );
        window.click("context-msg-ctx_long", cx);
        window.render_frame(cx);
        let collapsed_again = app.read(cx).expanded_context_messages.contains("ctx_long");
        assert!(!collapsed_again);

        // Thread actions are folded into a dropdown menu.
        assert!(window.try_find("thread-actions").is_some());
        assert!(window.try_find("rename-thread").is_none());
        assert!(window.try_find("fork-thread").is_none());
        assert!(window.try_find("export-thread").is_none());

        // Rename (menu item 0)
        window.click("thread-actions", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("popup-menu").is_some());
        window.click(0usize, cx);
        window.render_frame(cx);
        assert!(window.try_find("save-rename").is_some());
        window.click("cancel-rename", cx);
        window.render_frame(cx);
        assert!(window.try_find("save-rename").is_none());
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        // Fork (menu item 1)
        window.click("thread-actions", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(1usize, cx);
        window.render_frame(cx);
        assert!(window.try_find("confirm-fork").is_some());
        window.click("cancel-fork", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        // Export (menu item 2)
        window.click("thread-actions", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        window.click(2usize, cx);
        window.render_frame(cx);
        assert!(window.try_find("confirm-export").is_some());
        window.click("cancel-export", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    // Move-thread menu: the small folder button after the thread tab expands
    // a project list; choosing a project emits the move command.
    let project = ProjectItem {
        id: "proj_ui_test".into(),
        name: "UI Project".into(),
        description: String::new(),
        instructions: String::new(),
        status: "active".into(),
        trashed_at: None,
        updated_at: "2026-01-01T00:00:00.000Z".into(),
        agent_ids: vec![mortenx_runtime::BUILTIN_AGENT_ID.into()],
    };
    evt_tx
        .unbounded_send(WorkerEvent::Projects {
            projects: vec![project],
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("move-thread_ui_test").is_some());
        window.click("move-thread_ui_test", cx);
        window.render_frame(cx);
        assert!(window.try_find("move-thread-none-thread_ui_test").is_some());
        assert!(window
            .try_find("move-thread-thread_ui_test-proj_ui_test")
            .is_some());
        window.click("move-thread-thread_ui_test-proj_ui_test", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let moved = loop {
        match cmd_rx.try_recv() {
            Ok(WorkerCommand::AssignThreadToProject {
                thread_id,
                project_id,
            }) => break (thread_id, project_id),
            Ok(_) => continue,
            Err(_) => panic!("move menu should emit AssignThreadToProject"),
        }
    };
    assert_eq!(moved.0, "thread_ui_test");
    assert_eq!(moved.1.as_deref(), Some("proj_ui_test"));

    // Project view: left browser lists projects; clicking shows shared
    // files and project agents in the middle detail area.
    evt_tx
        .unbounded_send(WorkerEvent::ProjectUploads {
            project_id: "proj_ui_test".into(),
            uploads: vec![ProjectUploadItem {
                id: "up_ui_test".into(),
                project_id: "proj_ui_test".into(),
                name: "readme.md".into(),
                path: "shared/readme.md".into(),
                size: 12,
                created_at: "2026-01-01T00:00:00Z".into(),
            }],
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        app.update(cx, |this, cx| this.switch_plane(NavPlane::Projects, cx));
        window.render_frame(cx);
        assert!(window.try_find("sidebar-project-proj_ui_test").is_some());
        window.click("sidebar-project-proj_ui_test", cx);
        window.render_frame(cx);
        assert!(window.try_find("project-upload-row-up_ui_test").is_some());
        assert!(window.try_find("project-upload-proj_ui_test").is_some());
        assert!(window
            .try_find(format!(
                "project-agent-row-proj_ui_test-{}",
                mortenx_runtime::BUILTIN_AGENT_ID
            ))
            .is_some());
        assert!(window.try_find("project-agent-add-proj_ui_test").is_some());
        window.click("new-project", cx);
        window.render_frame(cx);
        assert!(window.try_find("create-project").is_some());
        assert!(window.try_find("project-upload-proj_ui_test").is_none());
        window.click("cancel-project", cx);
        window.render_frame(cx);
        assert!(window.try_find("project-upload-proj_ui_test").is_some());
        app.update(cx, |this, cx| this.switch_plane(NavPlane::Data, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    // Clicking delete must not bubble to the row and queue SelectThread
    // for the deleted thread (which would surface a "not found" error).
    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.render_frame(cx);
        window.click("del-thread_ui_test", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let mut saw_delete = false;
    let mut saw_select = false;
    while let Ok(cmd) = cmd_rx.try_recv() {
        match cmd {
            WorkerCommand::DeleteThread { .. } => saw_delete = true,
            WorkerCommand::SelectThread { .. } => saw_select = true,
            _ => {}
        }
    }
    assert!(saw_delete, "delete button should emit DeleteThread");
    assert!(
        !saw_select,
        "delete click must not also select the deleted thread"
    );
}

#[gpui_kit::test]
fn plane_dropdown_switches_views(cx: &mut TestAppContext) {
    use futures::channel::mpsc;

    cx.update(gpui_kit::init);
    let dir = tempfile::tempdir().unwrap();
    let cfg = default_desktop_config();
    let (cmd_tx, _cmd_rx) = mpsc::unbounded::<WorkerCommand>();
    let (_evt_tx, evt_rx) = mpsc::unbounded::<crate::bridge::WorkerEvent>();
    let bridge = Bridge {
        commands: cmd_tx,
        events: evt_rx,
    };
    let root = dir.path().to_path_buf();
    let (handle, _app) = open_window(cx, Some(size(px(1280.), px(820.))), move |window, cx| {
        cx.new(|cx| MortenxApp::new(cfg, root, bridge, window, cx))
    });

    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("plane-switcher").is_some());
        assert!(window.try_find("nav-Search").is_some());
        window.hover("plane-switcher", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("plane-menu-content").is_some());
        assert!(window.try_find("plane-option-infrastructure").is_some());
        window.click("plane-option-infrastructure", cx);
        window.render_frame(cx);
        assert!(window.try_find("infra-empty").is_some());
        assert!(window.try_find("nav-Search").is_none());
        window.hover("toggle-sidebar", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(200));
    cx.run_until_parked();
    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("plane-menu-content").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn start_chat_requires_agent_selection(cx: &mut TestAppContext) {
    use crate::types::AgentItem;
    use futures::channel::mpsc;

    cx.update(gpui_kit::init);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".mortenx")).unwrap();
    std::fs::write(
        dir.path().join(".mortenx/preferences.json"),
        r#"{"language":"zh-CN"}"#,
    )
    .unwrap();
    let cfg = default_desktop_config();
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded::<WorkerCommand>();
    let (evt_tx, evt_rx) = mpsc::unbounded::<crate::bridge::WorkerEvent>();
    let bridge = Bridge {
        commands: cmd_tx,
        events: evt_rx,
    };
    let root = dir.path().to_path_buf();
    let (handle, app) = open_window(cx, Some(size(px(1280.), px(820.))), move |window, cx| {
        cx.new(|cx| MortenxApp::new(cfg, root, bridge, window, cx))
    });

    // Sending as a new conversation without an agent is blocked.
    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("new-chat").is_some());
        app.update(cx, |app, cx| {
            app.composer
                .update(cx, |s, cx| s.set_value("hello", window, cx));
        });
        window.render_frame(cx);
        window.click("send-message", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let blocked = cx.update(|cx| app.read(cx).error_banner.clone());
    assert_eq!(blocked.as_deref(), Some("请先指定智能体"));
    assert!(cmd_rx.try_recv().is_err());

    // Once agents exist, Start Chat dropdown selects one and unblocks sending.
    evt_tx
        .unbounded_send(WorkerEvent::Agents {
            agents: vec![AgentItem {
                id: "agent_demo".into(),
                name: "Demo Agent".into(),
                description: "demo".into(),
                kind: "managed".into(),
                model: "mock".into(),
                system_prompt: String::new(),
                max_turns: 50,
                endpoint: String::new(),
                remote_agent: String::new(),
                api_key: String::new(),
                protocol: String::new(),
                command: String::new(),
                args: Vec::new(),
                skills: Vec::new(),
                knowledge_bases: Vec::new(),
                is_builtin: false,
                created_at: "2026-01-01T00:00:00Z".into(),
                updated_at: "2026-01-01T00:00:00Z".into(),
            }],
        })
        .unwrap();
    cx.run_until_parked();

    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.click("new-chat", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        assert!(window.try_find("popup-menu").is_some());
        window.click(0usize, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let selected = cx.update(|cx| {
        let app = app.read(cx);
        (
            app.active_agent_id.clone(),
            app.active_agent_name.clone(),
            app.error_banner.clone(),
        )
    });
    assert_eq!(selected.0.as_deref(), Some("agent_demo"));
    assert_eq!(selected.1.as_deref(), Some("Demo Agent"));
    assert!(selected.2.is_none());

    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        app.update(cx, |app, cx| {
            app.composer
                .update(cx, |s, cx| s.set_value("hello", window, cx));
        });
        window.render_frame(cx);
        window.click("send-message", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let mut sent = false;
    while let Ok(cmd) = cmd_rx.try_recv() {
        if matches!(cmd, WorkerCommand::SendMessage { .. }) {
            sent = true;
        }
    }
    assert!(
        sent,
        "send-message should emit SendMessage after agent selection"
    );
}

#[gpui_kit::test]
fn theme_palettes_are_silver_gray_and_light_is_bright(cx: &mut TestAppContext) {
    use gpui_kit::component::Theme as KitTheme;
    cx.update(gpui_kit::init);
    cx.update(|cx| {
        apply_theme(ThemeMode::Light, None, cx);
        let light = KitTheme::global(cx);
        assert!(!light.is_dark());
        assert_eq!(light.colors.background, gpui_kit::rgb(0xE6EAF0).into());
        assert_eq!(light.colors.sidebar, gpui_kit::rgb(0xF7F9FB).into());

        apply_theme(ThemeMode::Dark, None, cx);
        let dark = KitTheme::global(cx);
        assert!(dark.is_dark());
        // Dark app background is slightly darker than floating card surfaces,
        // but still a lighter silver-gray rather than near-black.
        assert_eq!(dark.colors.background, gpui_kit::rgb(0x2A2F37).into());
        assert_eq!(dark.colors.sidebar, gpui_kit::rgb(0x3B424F).into());

        // Switching modes again re-applies our custom palettes instead of
        // falling back to gpui-component's built-in near-black dark theme.
        apply_theme(ThemeMode::Light, None, cx);
        assert_eq!(
            KitTheme::global(cx).colors.background,
            gpui_kit::rgb(0xE6EAF0).into()
        );
        apply_theme(ThemeMode::Dark, None, cx);
        assert_eq!(
            KitTheme::global(cx).colors.background,
            gpui_kit::rgb(0x2A2F37).into()
        );
    });
}
#[test]
fn mcp_group_labels_only_use_server_names() {
    assert_eq!(super::mcp_group_name("github"), "github mcp");
    assert_eq!(super::mcp_group_name("github mcp"), "github mcp");
    assert_eq!(super::mcp_group_name("Filesystem"), "Filesystem mcp");
    assert_eq!(super::mcp_group_name(""), "mcp");
}
struct CopyTestView;

impl Render for CopyTestView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .p_4()
                .flex()
                .flex_col()
                .child(super::st("alpha beta"))
                .child(super::st("gamma delta")),
        )
    }
}

#[gpui_kit::test]
fn all_text_runs_are_selectable_and_copyable(cx: &mut TestAppContext) {
    use gpui_kit::base::TextSelection;
    use gpui_kit::point;

    cx.update(gpui_kit::init);
    let (handle, _view) = open_window(cx, Some(size(px(400.), px(200.))), |_, cx| {
        cx.new(|_| CopyTestView)
    });
    cx.update_window(AnyWindowHandle::from(handle), |_, window, cx| {
        window.render_frame(cx);
        window.drag(point(px(8.), px(18.)), point(px(220.), px(52.)), cx);
        let selected = TextSelection::selected_text(window, cx);
        assert!(
            selected.contains("alpha beta") && selected.contains("gamma delta"),
            "expected selectable text, got {selected:?}"
        );
    })
    .unwrap();
}
