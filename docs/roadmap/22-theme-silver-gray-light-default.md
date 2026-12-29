# 优化：银灰色暗色主题与默认亮色模式

> 注：后续功能 23 进一步采用卡片式布局，并将应用背景调暗、卡片表面调亮（最终色值见
> `docs/roadmap/23-card-layout-premium-style.md`）。

## 需求

- 暗色模式过黑，改为更亮的银灰色调
- 默认主题改为亮色模式

## 实现（`crates/mortenx-desktop/src/app.rs`）

### 新增 `apply_theme(mode, window, cx)`

1. 先调用 gpui-component `Theme::change(mode, ...)` 加载注册表主题
2. 再通过 `Theme::update` 覆盖 `theme.colors` 为 mortenx 自定义银灰调色板
3. 每次切换深/浅主题都会重新应用对应调色板，避免 `Theme::change` 重置回
   gpui-component 内置的近黑暗色主题

### 亮色调色板（默认，银白/浅银灰）

| Token | 颜色 |
| --- | --- |
| background | `#F6F7F9` |
| sidebar | `#ECEFF3` |
| border | `#D3DAE3` |
| foreground | `#1F2933` |
| muted_foreground | `#5E6A79` |
| list（卡片/消息面） | `#FFFFFF` |
| list_hover / list_active | `#E7ECF3` / `#DCE8F7` |
| primary | `#3D6FD6`（hover `#4F80E6`，active `#315CB8`） |
| 语义色 | success `#2E9E6B` / warning `#C58B1B` / danger `#C94A4A` |
| 表格/标签/滚动条/按钮 | 统一为浅银灰层级，保持卡片与背景层次 |

### 暗色调色板（更亮的银灰色，非纯黑）

| Token | 颜色 |
| --- | --- |
| background | `#343A44`（原内置近黑 → 银灰） |
| sidebar | `#3F4652` |
| list（卡片） | `#414854` |
| list_hover | `#4C5563` |
| border | `#5B6575` |
| foreground | `#F2F5F9` |
| muted_foreground | `#C6CED9` |
| primary | `#7FA9F7`（hover `#95B9FF`，active `#6B96E8`） |
| 语义色 | success `#6ECFA2` / warning `#E5BA63` / danger `#F29393` |
| input / tab / table / scrollbar | 同步提亮为银灰层级，保证对比度与可读性 |

### 默认亮色

- `MortenxApp.dark` 默认值从 `true` 改为 `false`
- 启动时执行 `apply_theme(ThemeMode::Light, None, cx)`
- 侧边栏底部主题切换按钮首次点击进入暗色（银灰）模式，再次点击切回亮色
- Settings 视图同步显示当前主题

## 测试

- 新增 `app::tests::theme_palettes_are_silver_gray_and_light_is_bright`：
  - 亮色模式 `is_dark() == false`，背景 `#F6F7F9`、侧边栏 `#ECEFF3`
  - 暗色模式 `is_dark() == true`，背景 `#343A44`、侧边栏 `#3F4652`
  - 在亮/暗之间反复切换后，自定义调色板仍被保留（不会被内置主题覆盖）
- 原有 Headless UI 集成测试（12 项 desktop 测试全部通过）
- `cargo clippy --workspace --all-targets -- -D warnings` 零告警
- 桌面二进制启动冒烟 3 秒存活，无 panic

## 验证

```bash
mise exec -- cargo test -p mortenx-desktop
mise exec -- cargo run -p mortenx-desktop
```

启动后默认为亮银白主题；点击左下角月亮/太阳按钮切换到银灰暗色主题。
