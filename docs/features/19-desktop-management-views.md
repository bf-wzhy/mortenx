# 功能 19：Skills / Memory / Projects / Settings 管理视图

## 目标

补齐桌面端侧边导航对应的管理页面，使桌面应用覆盖 deer-flow Web 的主要管理能力：
技能 CRUD、长期记忆 CRUD/搜索、项目生命周期管理、模型与运行时配置查看、主题切换。

## 交付内容（`app.rs` + `bridge.rs` 小扩展）

### Skills 视图

- 头部：标题/说明/刷新按钮/`New Skill` 切换创建表单
- 创建表单：名称 `InputState`、描述 `InputState`、正文 `TextareaState`（自动增高），
  Create 提交 `CreateSkill` 并清空输入（名称规范化/重名错误由 worker 返回并显示错误条）
- 技能列表：卡片展示 `name`、`/name` 斜杠标签、描述、allowed tools；点击选中展示详情，
  删除按钮发送 `DeleteSkill`，选中详情同步刷新/清除
- 详情面板：名称、描述、正文（等宽字体、最大高度滚动）
- 空状态引导提示

### Memory 视图

- 头部：刷新按钮（重置查询并 `RefreshMemory`）
- 添加表单：内容输入框 + category 输入框 + Add 按钮 → `AddMemory`，清空输入
- 搜索框：`InputEvent::Change` 实时发送 `SearchMemory`，worker 返回匹配结果（带 query 校验
  避免旧搜索结果覆盖新列表）
- 记忆列表：内容、category chip、创建时间、删除按钮 → `DeleteMemory`
- 空状态提示

### Projects 视图

- 头部：刷新按钮
- 创建表单：名称 + 描述 + Create 按钮 → `CreateProject`
- 项目列表卡片：文件夹图标、名称、状态徽标（active 绿色 / archived 黄色 / trashed 红色）、
  描述、更新时间；操作按钮：
  - Archive / Unarchive（`ArchiveProject { archive }`）
  - Trash（`TrashProject`）
  - 回收站项目显示 Restore（新增 `WorkerCommand::RestoreProject`，调用
    `SqliteStore::restore_project` 并刷新列表）
- 空状态提示

### Settings 视图

- 头部：主题切换按钮
- **Models** 卡片：逐个展示配置模型：
  - `display_name` / 本地 `name` 标签 / `default` 徽标
  - provider 与上游 `model`（明确区分本地名称与云端模型标识）
  - base_url、能力标记（tools/vision/thinking）与 API Key 是否配置（不显示密钥）
- **Runtime** 卡片：项目根目录、数据库路径、存储后端、默认模型、agent/max_turns、
  plan mode、shell 开关与超时、approval mode、sandbox 根与符号链接策略、memory 开关/路径/
  容量、skills 目录、subagents 开关/并发、summarization 配置、token budget 状态、主题模式
- 顶部提示再次说明 `models[].name` 与 `models[].model` 语义

### Worker 扩展

- `WorkerCommand::RestoreProject { id }`：从回收站恢复项目并 `load_projects`
- 桥接测试补充 trash → restore → active 断言

## 验证

- `mise exec -- cargo check -p mortenx-desktop`、`cargo test -p mortenx-desktop` 通过
- 所有管理视图复用统一的 `page_header` / `empty_state` / 卡片样式与主题 token，
  在深浅主题下保持一致对比度

## 与 deer-flow Web 的差异

- 技能视图支持创建/删除/查看，未提供在线编辑已有技能与原始 SKILL.md 导入表单
- 项目文档（project documents）管理与回收站清空未接入 UI（后端 runtime 已有能力）
- 设置页为只读配置概览，未实现配置热更新/文件编辑
