# 功能 20：桌面端测试、图标修正与发布文档

## 目标

为桌面应用补充自动化验证与发布说明，修复运行时资源路径问题，并更新仓库级文档。

## 交付内容

### Headless UI 集成测试（`app.rs` 单元测试模块）

- 使用 `gpui-kit/test-support` 的 `#[gpui_kit::test]` 与 `TestAppContext` / `Root` 同步测试窗口，
  在 1280×820 逻辑尺寸下真实渲染 `MortenxApp`
- 为避免 GPUI TestScheduler 的线程亲和性限制，测试中手动构造 `Bridge` 通道：
  - 不启动后台 worker 线程（worker 线程行为由 `bridge.rs` 的 tokio 测试覆盖）
  - 在测试线程投递 `WorkerEvent`（Ready/Threads/Skills/Memory/Projects），
    驱动真实 UI 状态机与渲染
- 测试流程：
  1. 渲染首页，断言按钮 `new-chat`、`send-message` 可见
  2. 依次点击 `nav-Skills` / `nav-Memory` / `nav-Projects` / `nav-Settings` / `nav-Chats`，
     每次重新渲染并断言对应按钮（`new-skill`、`add-memory`、`create-project`、
     `settings-theme` 等）存在——验证真实指针点击与视图切换
  3. 通过 `TextareaState` 填入 "hello ui" 并点击真实 Send 按钮，捕获
     `WorkerCommand::SendMessage { text:"hello ui", model:Some("mock") }`
  4. 模拟 worker 流事件（ThreadCreated/ThreadSelected/Transcript/RunStarted/
     Transcript/Title/Usage/RunFinished），断言 UI 消息列表、活动线程、标题、token 用量、
     Activity 时间线、运行状态全部正确收敛
  5. 再次渲染断言完成态聊天界面与右侧面板仍可正常渲染

### 运行时冒烟验证

- `mise exec -- cargo build -p mortenx-desktop` 成功生成 `target/debug/mortenx-desktop`
- 在临时目录后台启动应用 4 秒：进程保持存活（无 panic/启动崩溃），
  日志仅包含 gpui 平台提示（未打包应用的通知提示与系统字体探测），无资源缺失错误
- 修复图标资源：`gpui-kit-assets` 仅内置 default-icons 集合，将不存在的
  `MessageSquare`/`Brain`/`Activity`/`StickyNote`/`ArchiveRestore` 替换为内置
  `Inbox`/`MemoryStick`/`ChartPie`/`RotateCw`，消除运行时 `could not find asset` 错误

### 文档更新

- `README.md`：新增桌面端快速启动与 Crate 结构行、文档索引更新
- `docs/DESKTOP.md`：补充“实现状态与使用方式”
- `docs/FEATURE_MAP.md`：新增 `mortenx-desktop` 功能行（桌面聊天/管理视图/流式/Headless 测试）
- 本文件：测试、验证命令与差异清单

## 验证结果

| 命令 | 结果 |
| --- | --- |
| `mise exec -- cargo test --workspace` | 全部通过（含 desktop 11 项测试：10 桥接/类型 + 1 Headless UI） |
| `mise exec -- cargo clippy --workspace --all-targets -- -D warnings` | 零告警 |
| `mise exec -- cargo build -p mortenx-desktop` | 成功 |
| 桌面二进制启动冒烟（4s） | 进程存活，无 panic、无缺失资源日志 |

桌面端测试统计：

| 测试 | 位置 | 数量 |
| --- | --- | --- |
| 类型/配置/桥接集成（真实 worker 线程 + SQLite + mock 模型） | `types.rs` + `bridge.rs` | 10 |
| Headless UI 渲染/导航/发送命令/流式状态收敛 | `app.rs` tests | 1 |

## 使用方式

```bash
cd ~/Projects/mortenx
mise exec -- cargo run -p mortenx-desktop
# 或指定项目根/配置
mise exec -- cargo run -p mortenx-desktop -- --root /path/to/project --config config.yaml
```

- 未找到 `config.yaml` 时自动使用内置 mock 离线配置（`.mortenx/mortenx.db` 与线程工作区
  在项目根下创建）
- 首次运行可先在项目根执行 `mortenx init`（CLI）生成配置；模型接入后可在设置页查看
  本地 `name` 与上游 `model` 映射

## 与 deer-flow Web 的差异（汇总）

- 无登录/多用户/分享/IM 渠道/定时任务页面
- 聊天流式按完整 assistant 消息帧更新（runtime 不提供 token 级增量）
- 模型切换为点击轮换按钮；文件上传/项目文档管理未进入桌面 UI
