# 功能 6：技能与记忆（mortenx-harness::skills / memory）

## 目标

对齐 deer-flow 的 `deerflow/skills/`（SKILL.md 发现与注入）与
`deerflow/agents/memory`（持久记忆检索/写入）。

## 交付内容

### Skills（`skills.rs`）

- **`Skill`**：`name`、`description`、`body`、`allowed_tools`、`metadata`、`path`
- **`parse_skill` / `render_skill`**：解析/渲染 `SKILL.md`
  - YAML frontmatter（`---` 包围），必填 `name`，`description`、
    `allowed-tools`（逗号字符串或数组）、其余字段进入 `metadata`
  - 名称规范化：小写、`_`→`-`，仅允许字母数字连字符，禁止首尾 `-` 与 `--`
  - 拒绝缺少 frontmatter、未闭合、缺 name、非法名称
- **`SkillStore`**
  - `from_config(config.skills, project_root)` 解析目录（默认 `skills/`）
  - `discover/list/get`：扫描 `<dir>/<skill>/SKILL.md`（以及目录下直接 `SKILL.md`），
    同名技能先出现的目录获胜，非法技能记录 warning 并跳过
  - `create/save/delete`：CRUD，创建拒绝重名，删除仅作用于技能自己的目录
  - `catalog_section()`：生成系统提示中的技能目录（名称+描述）
  - `active_from_query("/skill-name ...")`：解析斜杠激活
- **上下文注入**：`Agent::enrich_context(ctx, query)` 将技能目录与激活技能的完整
  body 追加到 `ctx.dynamic_sections`，最终进入 system prompt

### Memory（`memory.rs`）

- **`MemoryEntry`**：`id/content/category/created_at/updated_at`
- **`MemoryStore`**（JSON 文件或内存）
  - `new(path, max_entries, max_entry_chars)` 启动加载；原子写（tmp + rename）
  - `add`：内容去重（相同内容返回已有条目）、字符上限截断、超容量按最旧淘汰
  - `delete/clear/list`
  - `search(query, top_k)`：精确子串优先 + 关键词命中计数排序，
    空查询返回最近条目
  - `render_section(entries)`：渲染 `## Memory` 数据段（显式标注为数据而非指令）
- **Agent 工具**：`remember`（写入记忆，可按 category）与 `recall`（检索）
- **上下文注入**：`enrich_context` 取最近用户消息作为查询，注入 top 相关记忆，
  并随 `remember/recall` 工具让模型主动读写

## 测试

- 技能 frontmatter 解析、非法文档拒绝、render/parse 往返、Store CRUD/目录发现、
  目录渲染、斜杠激活
- 记忆去重/搜索/删除/渲染、持久化重载、容量淘汰、超长截断
- remember/recall 工具（内存禁用时报错）
- `enrich_context` 注入记忆与激活技能到模型请求的 system message

## 与 deer-flow 的差异

- 未实现技能安全扫描（skillscan）、技能审核/变更历史、技能包导出与容器注册表。
- 记忆为关键词/子串检索，未实现向量检索/DeerMem 嵌入索引与自动摘要写入；
  `remember` 由模型显式调用。
