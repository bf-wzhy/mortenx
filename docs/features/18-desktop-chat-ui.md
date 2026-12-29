# 功能 18：现代聊天界面与流式交互（mortenx-desktop UI）

## 目标

基于 gpui-kit / gpui-component 实现参考 deer-flow Web 聊天页的桌面主界面：
侧边导航与线程列表、现代对话气泡、Markdown 渲染、流式运行状态、可取消运行、
右侧 Activity/Files 面板、模型切换与深色主题。

## 交付内容（`app.rs`）

### 应用外壳

- `MortenxApp` 根视图，`gpui_kit::application().with_assets(...)` + `Theme::change(ThemeMode::Dark)`
- 窗口：1440×920 初始尺寸、最小 1020×660、标题 `mortenx`
- CLI 参数 `--root` / `--config`（clap），`tracing` 日志初始化
- 事件泵：`cx.spawn` 消费 `Bridge.events`，每个 `WorkerEvent` 触发 `handle_event` + `cx.notify()`，
  主线程不做 IO

### 三栏布局

1. **左侧边栏（272px，`theme.sidebar`）**
   - 品牌区：primary 圆角 Bot 图标 + `mortenx / agent desktop`
   - 导航：Chats / Skills / Memory / Projects / Settings（图标 + 选中高亮）
   - Chats 视图：`New Chat` primary 按钮、搜索输入框（图标 + cleanable + 实时过滤）、
     线程列表（标题省略、时间、工作状态、hover/选中样式、删除按钮）
   - 底部状态：运行状态圆点（success/warning）+ 主题切换按钮
2. **中间聊天区**
   - 顶部栏（52px）：线程标题、状态 pill（idle/starting/running/success/error + 运行秒数）、
     模型切换按钮（显示 `本地显示名 · 上游 model`，点击轮换）、右侧面板开关
   - 空会话欢迎页：Bot 图标、标题、能力副标题、3 个可点击建议（点击自动填入输入框）
   - 消息列表：最大宽度 940px 居中、垂直滚动 + `ScrollHandle` 自动滚底
     - 用户消息：右对齐 primary 圆角气泡 + Markdown 渲染
     - 助手消息：头像 + 工具调用卡片（等宽参数摘要）+ Markdown 渲染
     - 工具消息：等宽紧凑卡片（`Tool result/error · name`），错误红色边框
     - 运行中底部显示 Loader 图标 + “mortenx is working…”
   - 输入区：`TextareaState` 自动增高（1-6 行）、`submit_on_enter(true)`（Enter 发送，
     Shift+Enter 换行）、内嵌错误/运行错误提示、token 用量、发送/停止按钮
3. **右侧面板（336px，可开关）**
   - 头部：Activity / Files 切换按钮、刷新产物按钮
   - Activity：当前状态卡片（模型、INPUT/OUTPUT/TOTAL token）、Todo 计划卡片（状态符号着色）、
     倒序时间线（运行/工具/审批/上下文压缩/错误等条目，错误红色）
   - Files：产物列表（路径 + 大小，选中高亮）、点击读取预览（等宽字体、最大高度可滚动）、
     空状态提示；路径穿越由 worker 沙箱拒绝

### 状态管理

- `handle_event` 处理全部 `WorkerEvent`：线程列表/选择/删除、乐观 Transcript、RunStarted
  清空活动并记录开始、Activity 时间线（上限 300）、Usage、Title、Todo、RunError、
  RunFinished（状态/错误/标题/用量）、Artifacts/ArtifactContent、全局错误条
- 切换线程时重置运行视图；流式事件按 `thread_id` 过滤，后台线程运行不影响当前浏览
- `reset_conversation`、`new_chat`、`select_thread`、`delete_thread`、`send_message`、
  `cancel_run`、`cycle_model`、`toggle_theme`、`open_artifact`、`refresh_current_thread`

## 视觉规范

- 全部颜色取自 gpui-component 主题 token（`background/sidebar/border/list/list_hover/
  primary/muted/danger/success/warning/...`），支持深/浅主题切换
- 圆角使用 `theme.radius` / `theme.radius_lg`；等宽字体使用 `theme.mono_font_family`
- 交互元素带 hover/selected 状态、cursor pointer、tooltip 与无障碍 id

## 验证

- `mise exec -- cargo check -p mortenx-desktop` 通过
- 后续提交补全 Skills/Memory/Projects/Settings 管理视图并执行 headless UI 测试

## 与 deer-flow Web 的差异

- 不做多页面路由；管理视图在同一窗口主区域切换。
- 模型选择采用点击轮换按钮（配置通常较少），未做搜索式下拉弹层。
- 工具调用展示为消息内卡片 + Activity 时间线，未做可展开参数 JSON 树。
