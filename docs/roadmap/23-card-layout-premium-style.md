# 优化：卡片式高级界面风格

## 需求

- 边框使用圆角矩形
- 各区域做成卡片效果，像浮在背景上
- 应用背景稍暗，卡片表面更亮

## 实现（`crates/mortenx-desktop/src/app.rs`）

### 整体布局

- 根容器（`render_root`）改为带内边距与间距的工作台布局：
  - `p_3`（12px 外边距）+ `gap_3`（12px 卡片间距）
  - 背景使用 `theme.background`（较深的银灰底色）
- 三个主区域全部升级为独立圆角卡片（16px 圆角）：
  - 左侧边栏卡片：`rounded(16) + border_1 + theme.border + theme.sidebar + shadow_sm + overflow_hidden`
  - 中间主区域卡片（聊天/管理视图共用）：同样的圆角、描边、表面色、阴影与裁剪
  - 右侧 Activity/Files 面板卡片：同样卡片化（移除原先的分隔线贴边布局）
- 卡片之间通过 gap 留出背景缝隙，形成“浮于背景之上”的层次

### 圆角规范

- 主题 `theme.radius` 调整为 `10px`（控件/按钮/输入框）
- `theme.radius_lg` 调整为 `16px`（卡片/对话框）
- 主区域卡片固定 `16px` 圆角

### 内层卡片

- Skills 表单/详情、Memory 表单/条目、Projects 表单/条目、Settings 卡片、
  欢迎页建议卡片、工具调用卡片等统一使用 `theme.colors.list` 表面 +
  圆角 + 细边框 + `shadow_xs()` 轻阴影（共 12 处卡片容器）
- 消息工具卡片、右面板内部条目保持紧凑圆角与描边层次

### 最终调色板（背景更暗、卡片更亮）

| Token | 亮色（默认） | 暗色（银灰） |
| --- | --- | --- |
| 应用背景 `background` | `#E6EAF0` | `#2B3038` |
| 卡片表面 `sidebar` | `#F7F9FB` | `#3C4350` |
| 内层卡片 `list` | `#FFFFFF` | `#444C5A` |
| list_hover | `#E7ECF3` | `#505A6A` |
| 边框 `border` | `#D3DAE3` | `#576274` |
| 主文字 `foreground` | `#1F2933` | `#F2F5F9` |
| 次级文字 `muted_foreground` | `#5E6A79` | `#C6CED9` |
| 主色 `primary` | `#3D6FD6` | `#7FA9F7` |

暗色仍保持银灰而非纯黑，但背景相对卡片略暗、卡片表面提亮，层次更清晰。

## 测试与验证

- 主题测试更新断言：亮色背景 `#E6EAF0` / 卡片 `#F7F9FB`；暗色背景 `#2B3038` / 卡片 `#3C4350`；
  反复切换仍保留自定义调色板
- `cargo test -p mortenx-desktop`：12 项全部通过（含 Headless UI 导航/发送/流式渲染测试）
- `cargo clippy --workspace --all-targets -- -D warnings`：零告警
- 桌面二进制构建成功，启动冒烟 3 秒进程存活无 panic

> 注：项目文档目录已从 `docs/roadmap/` 迁移为 `docs/roadmap/`，本文件位于新目录。
