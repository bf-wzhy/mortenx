# CI/CD：GitHub Actions 自动化流水线

## 目标

为 `bf-wzhy/mortenx` 配置可持续运行的自动化流水线：格式化检查、跨平台 Clippy/测试、
macOS 桌面端无头 UI 测试与构建，以及版本标签触发的发布打包。

所有任务统一通过 **mise** 安装 Rust 工具链（与本地 `mise.toml` 一致），
并使用 `Cargo.lock`（`--locked`）保证依赖可复现。

## 工作流

### 1. `.github/workflows/ci.yml`

触发：`push` 到 `main`、所有 `pull_request`、`workflow_dispatch`；同 ref 并发自动取消旧任务。

| Job | Runner | 内容 |
| --- | --- | --- |
| `fmt` | ubuntu-latest | `cargo fmt --all -- --check` |
| `sdk` | ubuntu-latest | `cargo clippy --workspace --exclude mortenx-desktop --all-targets --locked -- -D warnings`、`cargo test --workspace --exclude mortenx-desktop --locked`、`cargo build --locked -p mortenx-cli` |
| `desktop` | macos-latest | `cargo clippy -p mortenx-desktop --all-targets --locked -- -D warnings`、`cargo test -p mortenx-desktop --locked`（桥接集成 + gpui-kit Headless UI 测试）、构建 `mortenx-desktop` 与 `mortenx-cli` |

说明：

- SDK/Gateway/CLI 在 ubuntu runner 上验证（Linux 兼容）；桌面端依赖
  gpui-fast/macOS 平台，在 macOS runner 上完整验证（含真实 headless 布局断言），
  并且对 Dependabot 自动 PR 跳过 macOS 桌面 job 以节约队列与额度。
- 各 job 设置超时（fmt 15m / sdk 30m / desktop 45m），避免 runner 卡死。
- 使用 `jdx/mise-action@v2` 安装工具链，`Swatinem/rust-cache@v2` 缓存 Cargo 构建。

### 2. `.github/workflows/release.yml`

触发：推送 `v*` 标签或手动 `workflow_dispatch`。

- `cli` 矩阵：`mortenx-cli-linux-x86_64`、`mortenx-cli-macos-arm64`，
  构建 `--release --locked -p mortenx-cli`，打包二进制 + `config.example.yaml` + README
- `desktop`：macOS arm64 构建 `mortenx-desktop` 发布包
- `publish`（仅标签触发）：下载全部产物，生成 `SHA256SUMS.txt`，
  通过 `softprops/action-gh-release@v2` 创建 GitHub Release 并附带自动 release notes

发布步骤：

```bash
git tag v0.1.0
git push origin v0.1.0
```

### 3. `.github/dependabot.yml`

每周检查 Cargo 依赖与 GitHub Actions 版本更新，自动创建 `chore(deps)` / `chore(ci)` PR。

## 本地等价验证

```bash
mise install
mise exec -- cargo fmt --all -- --check
mise exec -- cargo clippy --workspace --all-targets --locked -- -D warnings
mise exec -- cargo test --workspace --locked
mise exec -- cargo build --locked -p mortenx-desktop
```

## 代码质量整理

CI 引入前先对全 workspace 执行 `cargo fmt --all`，统一 rustfmt 风格（独立提交），
确保 `fmt` job 可通过。

## 验证记录

- 本地等价命令全部通过（fmt / clippy 零告警 / workspace 全部测试）
- 工作流提交并推送到 `main` 后，可在
  https://github.com/bf-wzhy/mortenx/actions 查看运行结果
