//! mortenx-harness: agent harness SDK — sandbox, tools, agent loop, middleware,
//! skills, memory, subagents and MCP client.

pub mod acp;
pub mod agent;
pub mod compaction;
pub mod events;
pub mod fs;
pub mod knowledge;
pub mod mcp;
pub mod memory;
pub mod middleware;
pub mod prompt;
pub mod sandbox;
pub mod skills;
pub mod subagents;
pub mod tools;

pub use acp::{AcpAgentSpec, AcpClient, AcpDiscovery, AcpPromptResult};
pub use agent::{run_context, Agent, AgentOutcome, AgentSettings};
pub use compaction::{compact_messages, CompactionResult};
pub use events::{AgentEvent, CollectingSink, EventSink};
pub use fs::{DirEntryInfo, GrepMatch};
pub use knowledge::{KnowledgeBase, KnowledgeBaseMeta, KnowledgeBaseStore, KnowledgeFile};
pub use mcp::McpClient;
pub use memory::{MemoryEntry, MemoryStore};
pub use middleware::{Middleware, MiddlewareChain, RunContext, RunGate};
pub use prompt::build_system_prompt;
pub use sandbox::Workspace;
pub use skills::{parse_skill, render_skill, Skill, SkillStore};
pub use subagents::{SubagentRunner, SubagentTool};
pub use tools::{Tool, ToolContext, ToolRegistry};
