use std::sync::Arc;

use mortenx_core::AppConfig;
use mortenx_harness::{KnowledgeBaseStore, MemoryStore, SkillStore};
use mortenx_runtime::{RunManager, RuntimePaths, UserService};

/// Shared gateway state injected into every handler.
#[derive(Clone)]
pub struct AppState {
    pub manager: Arc<RunManager>,
    pub config: Arc<AppConfig>,
    pub paths: RuntimePaths,
    pub skill_store: Arc<SkillStore>,
    pub memory_store: Option<Arc<MemoryStore>>,
    pub knowledge_store: Arc<KnowledgeBaseStore>,
    pub users: Arc<UserService>,
    api_keys: Arc<Vec<String>>,
}

impl AppState {
    pub fn new(manager: Arc<RunManager>) -> Self {
        let config = Arc::new(manager.config().clone());
        let paths = manager.paths().clone();
        let project_root = paths.project_root();
        let skill_store = Arc::new(SkillStore::from_config(&config.skills, project_root));
        let memory_store = if config.memory.enabled {
            let path = project_root.join(&config.memory.path);
            Some(Arc::new(MemoryStore::new(
                path,
                config.memory.max_entries,
                config.memory.max_entry_chars,
            )))
        } else {
            None
        };
        let mut keys = Vec::new();
        if let Some(k) = &config.server.api_key {
            if !k.is_empty() {
                keys.push(k.clone());
            }
        }
        if let Ok(k) = std::env::var("MORTENX_API_KEY") {
            if !k.is_empty() && !keys.contains(&k) {
                keys.push(k);
            }
        }
        for k in &config.auth.api_keys {
            if !k.key.is_empty() && !keys.contains(&k.key) {
                keys.push(k.key.clone());
            }
        }
        let knowledge_store = Arc::new(KnowledgeBaseStore::from_project_root(project_root));
        let repo: Arc<dyn mortenx_runtime::UserRepository> = manager.store().clone();
        let users = Arc::new(UserService::new(repo));
        Self {
            manager,
            config,
            paths,
            skill_store,
            memory_store,
            knowledge_store,
            users,
            api_keys: Arc::new(keys),
        }
    }

    pub fn auth_enabled(&self) -> bool {
        !self.api_keys.is_empty()
    }

    pub fn is_valid_api_key(&self, key: &str) -> bool {
        self.api_keys.iter().any(|k| k == key)
    }

    pub fn store(&self) -> &Arc<mortenx_runtime::SqliteStore> {
        self.manager.store()
    }
}
