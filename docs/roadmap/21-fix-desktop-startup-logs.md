# 修复：桌面端启动时的 gpui 内部日志干扰

## 现象

执行 `cargo run -p mortenx-desktop` 后终端输出：

```
WARN gpui::fast::text: failed to load font Font { family: "gpui-kit-font-that-is-not-installed", ... }: no font found
INFO gpui_platform_macos::system_notifications: system notifications disabled: not running from an app bundle
```

容易让使用者误以为启动报错。经确认：

- 应用进程保持存活、窗口正常打开，没有 panic 或启动失败
- 第一行来自 gpui-component 初始化时用“故意不存在的字体名”探测字体是否安装
  （`mono_font.rs` 的 `MISSING_FONT_FAMILY`），属于库内部诊断日志
- 第二行是直接运行裸二进制（非 `.app` bundle）时 macOS 平台关于系统通知不可用的提示
- 终端在前台保持运行是 GUI 应用正常行为，关闭窗口即退出

## 修复内容（`crates/mortenx-desktop/src/app.rs`）

1. **调整默认日志过滤器**
   - 未设置 `RUST_LOG` 时使用：
     `warn,gpui=error,gpui_platform_macos=error,mortenx_desktop=info`
   - 隐藏 gpui / gpui-platform 的 WARN/INFO 内部探测日志，保留错误级别
   - 仍完整保留 `RUST_LOG` 覆盖能力
   - `with_target(false)` 让默认输出更简洁
2. **增加明确启动提示**
   - 输出 `mortenx desktop starting — root: <项目根> (close the window to quit)`，
     告知用户应用已启动、项目根位置与退出方式

## 验证

```bash
mise exec -- cargo build -p mortenx-desktop
# 临时目录后台启动 3 秒：进程存活且输出仅包含
# mortenx desktop starting — root: ... (close the window to quit)
```

- `cargo test --workspace` 全部通过
- `cargo clippy --workspace --all-targets -- -D warnings` 零告警

## 说明

若需要查看底层调试日志，可自行指定，例如：

```bash
RUST_LOG=debug mise exec -- cargo run -p mortenx-desktop
```

如果启动后看不到窗口，可检查 Dock/程序切换器（直接终端启动的窗口有时被终端遮挡），
并确认当前目录或 `--root` 指向的配置文件可正常解析；配置解析失败时会回退到内置 mock 配置，
不会阻止窗口打开。
