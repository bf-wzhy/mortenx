# 功能 47：全局技能库与全局知识库管理

## 技能库

- SKILL.md 遵循通用 Agent Skill 规范：
  - 必填 frontmatter：`name`（小写字母/数字/连字符）、`description`（非空）
  - 可选：`license`、`compatibility`、`allowed-tools`、`metadata`
  - 标准目录结构：`skills/<name>/SKILL.md`，正文为 Markdown 指令
- `SkillStore` 支持列出、创建、读取、更新/重命名、删除、按所选技能过滤目录。
- 桌面端 Skills 视图支持创建、编辑（名称/描述/许可证/兼容性/允许工具/正文）、查看详情与删除。
- Gateway 技能 API 同步支持 `license` / `compatibility` 字段。

## 知识库

- 新增 `mortenx-harness::knowledge::KnowledgeBaseStore`：
  - 存储于 `.mortenx/knowledge_bases/<kb_id>/files/`，元数据存 `.kb.json`
  - 支持知识库创建/列表/删除；文件树递归列出；添加/导入/读取/删除文件；路径遍历防护。
- Gateway 新增：
  - `GET/POST /api/knowledge-bases`、`GET/DELETE /api/knowledge-bases/{id}`
  - `GET/POST /api/knowledge-bases/{id}/files`
  - `GET/DELETE /api/knowledge-bases/{id}/files/{*path}`
- 桌面端原 Management 的“知识库”入口改为全新 Knowledge Base 视图：
  - 顶部“新建知识库”按钮与新建表单
  - 左侧当前知识库列表（文件数/描述/删除）
  - 点击知识库后右侧展示文件树；支持路径+内容添加文件、从本地文件导入、点击预览、删除文件
- 智能体配置：
  - 管理型 Agent 表单新增“全局技能”与“全局知识库”多选
  - 配置保存在 `agents.config_json` 的 `skills` / `knowledge_bases`
  - 运行时仅注入所选技能目录，并将所选知识库名称、文件列表与内容摘要注入系统上下文。

## 测试

- `mortenx-harness::skills::tests::standard_frontmatter_fields_and_filtered_catalog`
- `mortenx-harness::knowledge::tests::knowledge_base_crud_and_file_tree`
- `mortenx-runtime::manager::tests::managed_agent_applies_selected_skills_and_knowledge_bases`
- `mortenx-gateway::tests::knowledge_base_crud_files_tree_and_path_safety`
- `mortenx-desktop::bridge::tests::bridge_manages_skill_crud_knowledge_bases_and_agent_selection`
