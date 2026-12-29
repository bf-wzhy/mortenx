# 功能 3：工作区沙箱与文件操作（mortenx-harness::sandbox / fs）

## 目标

对齐 deer-flow `deerflow/sandbox/`（local provider）与文件类内置工具，实现严格的工作区
路径隔离和文件读写/检索原语。

## 交付内容

### `Workspace`（`sandbox.rs`）

- `Workspace::new(root)`：自动创建并 canonicalize 根目录
- `resolve_existing(rel)`：
  - 仅接受相对路径；拒绝绝对路径、NUL 字节、`..` 父目录组件
  - canonicalize 后必须仍位于工作区内
  - 默认拒绝路径中的任意符号链接组件（`allow_symlinks` 可显式放开）
- `resolve_for_write(rel)`：校验已有前缀组件（含符号链接逃逸检查），按需创建父目录
- `lexical_path(rel)`：仅做词法校验，不触碰文件系统

### 文件原语（`fs.rs`）

| 函数 | 说明 |
| --- | --- |
| `read_file(ws, rel, offset, limit)` | 读取文本，支持 1-based 行偏移与行数上限 |
| `write_file(ws, rel, content, append)` | 覆盖写或追加写，返回写入字节数 |
| `edit_file(ws, rel, old, new, replace_all)` | 精确替换；默认要求唯一匹配，否则报错 |
| `list_dir(ws, rel, recursive)` | 列出条目（路径/是否目录/大小），排序输出，跳过符号链接 |
| `glob_files(ws, pattern, max_results)` | 相对工作区的 glob 匹配，拒绝 `..`/绝对模式 |
| `grep_files(ws, pattern, rel, case_insensitive, max_results)` | 正则内容搜索，返回 `{path,line,text}`，单行截断 400 字符 |

## 安全测试

- `../etc/passwd` 与 `a/../../b` 被拒绝
- 绝对路径被拒绝
- 指向工作区外的符号链接目录在读取与写入时均被拒绝
- 非法 glob 模式被拒绝

## 与 deer-flow 的差异

- deer-flow 的 `LocalSandbox` 支持完整的容器化/隔离策略与 bash 执行；mortenx 当前使用
  进程内路径沙箱，文件操作直接调用 std::fs（无独立容器进程），后续可在
  `ToolContext` 中替换为远程沙箱实现。
- 未实现 `present_files` 产物交付校验、上传文件映射与只读挂载点。
