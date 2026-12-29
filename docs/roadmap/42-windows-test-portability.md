# 修复 42：Windows 下 harness 测试跨平台兼容

## 背景

在 Windows + Git Bash 环境运行 `cargo test -p mortenx-harness` 时有两个失败：

1. `sandbox::tests::rejects_symlink_escape`：测试仅在 `cfg(unix)` 创建符号链接，
   Windows 下链接不存在导致断言失败。
2. `tools::shell::tests::shell_runs_command_in_workspace`：Git Bash 的 `pwd`
   输出 `/tmp/.tmpXXXX`（MSYS 将 `%TEMP%` 映射为 `/tmp`），与 Rust 中的
   `C:\Users\...\Temp\.tmpXXXX` 完整路径不一致。

## 修复

- `sandbox.rs`：Windows 下优先使用 `std::os::windows::fs::symlink_dir` 创建符号链接，
  无权限/未开启开发者模式时回退到 `cmd /C mklink /J` 创建目录 junction，验证
  `resolve_existing` / `resolve_for_write` 仍拒绝逃逸。
- `tools/shell.rs`：不再比较完整路径字符串，改为校验 `pwd` 输出行末尾与工作区
  唯一目录名一致，兼容 Unix、Windows 与 MSYS 路径格式。

## 验证

- `cargo test -p mortenx-harness`：54 项全部通过。
- `cargo test --workspace --exclude mortenx-desktop`：全部通过。
