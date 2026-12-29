//! mortenx-harness: agent harness SDK — sandbox, tools, agent loop, middleware,
//! skills, memory, subagents and MCP client.

pub mod agent;
pub mod compaction;
pub mod mcp;
pub mod subagents;
pub mod events;
pub mod fs;
pub mod memory;
pub mod skills;
pub mod middleware;
pub mod prompt;
pub mod sandbox;
pub mod tools;

pub use fs::{DirEntryInfo, GrepMatch};
pub use agent::{run_context, Agent, AgentOutcome, AgentSettings};
pub use compaction::{compact_messages, CompactionResult};
pub use events::{AgentEvent, CollectingSink, EventSink};
pub use memory::{MemoryEntry, MemoryStore};
pub use mcp::McpClient;
pub use skills::{parse_skill, render_skill, Skill, SkillStore};
pub use subagents::{SubagentRunner, SubagentTool};
pub use middleware::{Middleware, MiddlewareChain, RunContext};
pub use prompt::build_system_prompt;
pub use sandbox::Workspace;
pub use tools::{Tool, ToolContext, ToolRegistry};
