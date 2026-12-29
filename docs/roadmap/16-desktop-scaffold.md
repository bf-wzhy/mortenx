# 功能 16：桌面应用规划与 gpui-kit 骨架

## 目标

引入 `mortenx-desktop` crate，使用 gpui-kit（GPUI Fast 后端 + gpui-component + 图标资源）
搭建原生桌面应用骨架，并完成整体规划文档。

## 交付内容

- `docs/DESKTOP.md`：桌面端目标、功能范围、架构、线程模型、视觉规范、提交计划与验收标准
- `crates/mortenx-desktop`：
  - `Cargo.toml`：依赖 `gpui-kit 1.2`（`default-features=false, features=["gpui-fast","component","assets"]`）、
    `mortenx-core/harness/runtime/llm`、tokio、futures、serde_json、clap、tracing
  - `src/main.rs`：入口占位，调用 `mortenx_desktop::app::run()`
  - `src/lib.rs`：模块声明 `bridge` / `types` / `app`
- 验证 gpui-kit 在本机工具链下可编译（首次 `cargo check -p mortenx-desktop` 通过）

## 说明

选择 `gpui-fast` 后端（gpui-kit 官方可选后端，保持 `gpui_kit::*` 导入方式不变）以缩短编译时间
并保持与 gpui-component 组件库兼容。
