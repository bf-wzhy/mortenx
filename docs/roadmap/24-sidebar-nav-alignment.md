# 优化：侧边栏导航按钮左对齐与图标/文字对齐

## 需求

- Skills、Chats、Memory、Projects、Settings 等功能按钮左对齐
- 图标对齐
- 文字左边缘对齐

## 实现（`crates/mortenx-desktop/src/app.rs`）

原实现使用 gpui-component `Button`（其内部内容默认 `justify_center` 且无公开对齐覆盖接口），
`w_full()` 后图标+文字整体居中，视觉上不齐。现改为自定义可交互导航行：

- 每行 `h_flex().w_full().items_center().justify_start().h(34px).px_3().gap_2()`
  - 统一左内边距与间距，所有文字从相同 x 坐标开始
- **固定宽度图标槽**：`div().w(20px).h(20px).flex_shrink_0().flex().items_center().justify_center()`
  - 图标统一 `16px` 并在 20px 槽内居中，所有图标中心位于同一垂直轴
- 文字：`div().text_sm()`，选中行使用 `FontWeight::MEDIUM`
- 选中/悬停样式：
  - 选中：`theme.sidebar_accent` 背景 + `sidebar_accent_foreground`
  - 未选中 hover：`theme.list_hover`
  - 圆角 `theme.radius`
- 无障碍与测试标识：`role(Role::Button)`、`aria_label(label)`、`.test_support()`，
  图标槽/文字分别带稳定 id `nav-icon-{label}` / `nav-text-{label}`

## 测试回归

在 Headless UI 测试中新增布局断言（1280×820 真实渲染）：

- 5 个导航项的图标槽 `x` 坐标完全一致（图标对齐）
- 5 个导航项的文字 `x` 坐标完全一致（文字左边缘对齐）
- 文字 `x` 大于图标 `x`（文字位于图标右侧）
- 图标 `x` 大于导航行左边界（按钮内容整体左对齐，保留统一内边距）
- 导航点击（`window.click("nav-Skills")` 等）及后续视图切换仍通过

## 验证

- `cargo test -p mortenx-desktop`：12 项全部通过
- `cargo clippy --workspace --all-targets -- -D warnings`：零告警
- 桌面二进制构建成功，启动冒烟运行正常
