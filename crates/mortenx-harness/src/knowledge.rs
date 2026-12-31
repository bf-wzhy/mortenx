//! Global knowledge bases: named collections of files shared across agents.
//!
//! Storage layout (under `<project_root>/.mortenx/knowledge_bases/`):
//! `<kb_id>/.kb.json` metadata + `<kb_id>/files/...` user files.

use std::path::{Component, Path, PathBuf};

use mortenx_core::{new_id, now_rfc3339, MortenxError, Result};
use serde::{Deserialize, Serialize};

const META_FILE: &str = ".kb.json";

/// Metadata record for a knowledge base.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnowledgeBaseMeta {
    pub id: String,
    pub name: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Knowledge base projection with computed file count.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnowledgeBase {
    pub id: String,
    pub name: String,
    pub description: String,
    pub created_at: String,
    pub updated_at: String,
    pub file_count: usize,
}

/// A file or directory entry in a knowledge base tree.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnowledgeFile {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

/// File-system backed global knowledge base store.
#[derive(Debug, Clone)]
pub struct KnowledgeBaseStore {
    root: PathBuf,
}

impl KnowledgeBaseStore {
    /// Create store rooted at `<project_root>/.mortenx/knowledge_bases`.
    pub fn from_project_root(project_root: &Path) -> Self {
        Self::new(project_root.join(".mortenx").join("knowledge_bases"))
    }

    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn validate_id(id: &str) -> Result<()> {
        if id.is_empty()
            || id.len() > 128
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(MortenxError::InvalidInput(format!(
                "invalid knowledge base id `{id}`"
            )));
        }
        Ok(())
    }

    fn kb_dir(&self, id: &str) -> Result<PathBuf> {
        Self::validate_id(id)?;
        Ok(self.root.join(id))
    }

    fn files_dir(&self, id: &str) -> Result<PathBuf> {
        Ok(self.kb_dir(id)?.join("files"))
    }

    fn read_meta(&self, id: &str) -> Result<KnowledgeBaseMeta> {
        let path = self.kb_dir(id)?.join(META_FILE);
        let text = std::fs::read_to_string(&path)
            .map_err(|_| MortenxError::NotFound(format!("knowledge base `{id}`")))?;
        serde_json::from_str(&text)
            .map_err(|e| MortenxError::Storage(format!("invalid knowledge base metadata: {e}")))
    }

    fn write_meta(&self, meta: &KnowledgeBaseMeta) -> Result<()> {
        let dir = self.kb_dir(&meta.id)?;
        std::fs::create_dir_all(dir.join("files"))?;
        let tmp = dir.join(".kb.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(meta)?)?;
        std::fs::rename(&tmp, dir.join(META_FILE))?;
        Ok(())
    }

    /// List all knowledge bases sorted by name.
    pub fn list(&self) -> Vec<KnowledgeBase> {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(id) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Ok(meta) = self.read_meta(id) else {
                continue;
            };
            let file_count = self.count_files(id);
            out.push(KnowledgeBase {
                id: meta.id,
                name: meta.name,
                description: meta.description,
                created_at: meta.created_at,
                updated_at: meta.updated_at,
                file_count,
            });
        }
        out.sort_by_key(|a| a.name.to_lowercase());
        out
    }

    fn count_files(&self, id: &str) -> usize {
        self.list_files(id)
            .into_iter()
            .filter(|f| !f.is_dir)
            .count()
    }

    pub fn get(&self, id: &str) -> Result<KnowledgeBase> {
        let meta = self.read_meta(id)?;
        let file_count = self.count_files(id);
        Ok(KnowledgeBase {
            id: meta.id,
            name: meta.name,
            description: meta.description,
            created_at: meta.created_at,
            updated_at: meta.updated_at,
            file_count,
        })
    }

    /// Create a new knowledge base (rejects duplicate names).
    pub fn create(&self, name: &str, description: &str) -> Result<KnowledgeBase> {
        let name = name.trim();
        if name.is_empty() {
            return Err(MortenxError::InvalidInput(
                "knowledge base name must not be empty".into(),
            ));
        }
        if name.chars().count() > 120 {
            return Err(MortenxError::InvalidInput(
                "knowledge base name is too long".into(),
            ));
        }
        if self
            .list()
            .iter()
            .any(|kb| kb.name.eq_ignore_ascii_case(name))
        {
            return Err(MortenxError::Conflict(format!(
                "knowledge base `{name}` already exists"
            )));
        }
        let now = now_rfc3339();
        let meta = KnowledgeBaseMeta {
            id: new_id("kb"),
            name: name.to_string(),
            description: description.trim().to_string(),
            created_at: now.clone(),
            updated_at: now,
        };
        std::fs::create_dir_all(self.files_dir(&meta.id)?)?;
        self.write_meta(&meta)?;
        self.get(&meta.id)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let dir = self.kb_dir(id)?;
        if !dir.exists() {
            return Err(MortenxError::NotFound(format!("knowledge base `{id}`")));
        }
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    fn touch(&self, id: &str) -> Result<()> {
        let mut meta = self.read_meta(id)?;
        meta.updated_at = now_rfc3339();
        self.write_meta(&meta)
    }

    /// Validate and normalize a relative path inside a knowledge base.
    pub fn normalize_rel_path(path: &str) -> Result<String> {
        let replaced = path.trim().replace('\\', "/");
        if replaced.is_empty() {
            return Err(MortenxError::InvalidInput(
                "file path must not be empty".into(),
            ));
        }
        let p = Path::new(&replaced);
        if p.is_absolute() {
            return Err(MortenxError::InvalidInput(
                "file path must be relative".into(),
            ));
        }
        let mut parts = Vec::new();
        for comp in p.components() {
            match comp {
                Component::Normal(s) => {
                    let part = s.to_string_lossy().to_string();
                    if part.is_empty() || part == "." || part == ".." {
                        return Err(MortenxError::InvalidInput(
                            "invalid file path component".into(),
                        ));
                    }
                    parts.push(part);
                }
                _ => {
                    return Err(MortenxError::InvalidInput(
                        "file path must be relative without traversal".into(),
                    ));
                }
            }
        }
        Ok(parts.join("/"))
    }

    fn resolve_file_path(&self, id: &str, rel_path: &str) -> Result<PathBuf> {
        let rel = Self::normalize_rel_path(rel_path)?;
        let base = self.files_dir(id)?;
        let joined = base.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if joined.exists() {
            let canon_base = base.canonicalize().unwrap_or(base);
            let canon = joined.canonicalize()?;
            if !canon.starts_with(&canon_base) {
                return Err(MortenxError::Sandbox(
                    "file path escapes knowledge base".into(),
                ));
            }
        }
        Ok(joined)
    }

    /// List all files and directories as a sorted tree-flattened list.
    pub fn list_files(&self, id: &str) -> Vec<KnowledgeFile> {
        let Ok(base) = self.files_dir(id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        collect_tree(&base, &base, &mut out);
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    fn collect_tree(base: &Path, dir: &Path, out: &mut Vec<KnowledgeFile>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()) != Some(META_FILE))
            .collect();
        paths.sort();
        for path in paths {
            let Ok(rel) = path.strip_prefix(base) else {
                continue;
            };
            let rel_str = rel
                .components()
                .filter_map(|c| c.as_os_str().to_str())
                .collect::<Vec<_>>()
                .join("/");
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                out.push(KnowledgeFile {
                    path: rel_str,
                    is_dir: true,
                    size: 0,
                });
                Self::collect_tree(base, &path, out);
            } else if meta.is_file() {
                out.push(KnowledgeFile {
                    path: rel_str,
                    is_dir: false,
                    size: meta.len(),
                });
            }
        }
    }

    /// Add or overwrite a text file in a knowledge base.
    pub fn add_file(&self, id: &str, path: &str, content: &str) -> Result<KnowledgeFile> {
        self.add_file_bytes(id, path, content.as_bytes())
    }

    /// Add or overwrite a binary/text file in a knowledge base.
    pub fn add_file_bytes(&self, id: &str, path: &str, bytes: &[u8]) -> Result<KnowledgeFile> {
        self.read_meta(id)?;
        let rel = Self::normalize_rel_path(path)?;
        let target = self.resolve_file_path(id, &rel)?;
        if target.is_dir() {
            return Err(MortenxError::Conflict(format!("`{rel}` is a directory")));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, bytes)?;
        self.touch(id)?;
        Ok(KnowledgeFile {
            path: rel,
            is_dir: false,
            size: bytes.len() as u64,
        })
    }

    /// Delete a file (or directory) from a knowledge base.
    pub fn delete_file(&self, id: &str, path: &str) -> Result<()> {
        self.read_meta(id)?;
        let rel = Self::normalize_rel_path(path)?;
        let target = self.resolve_file_path(id, &rel)?;
        if !target.exists() {
            return Err(MortenxError::NotFound(format!(
                "knowledge base file `{rel}`"
            )));
        }
        if target.is_dir() {
            std::fs::remove_dir_all(&target)?;
        } else {
            std::fs::remove_file(&target)?;
        }
        self.touch(id)?;
        Ok(())
    }

    /// Read a file as UTF-8 text (truncated when large / non-text placeholder).
    pub fn read_file(&self, id: &str, path: &str) -> Result<String> {
        self.read_meta(id)?;
        let target = self.resolve_file_path(id, path)?;
        if !target.is_file() {
            return Err(MortenxError::NotFound(format!(
                "knowledge base file `{path}`"
            )));
        }
        const MAX_PREVIEW: usize = 256 * 1024;
        let bytes = std::fs::read(&target)?;
        if bytes.len() > MAX_PREVIEW {
            let head = String::from_utf8_lossy(&bytes[..MAX_PREVIEW]).to_string();
            return Ok(format!(
                "{head}\n\n… preview truncated ({} bytes total)",
                bytes.len()
            ));
        }
        match String::from_utf8(bytes) {
            Ok(text) => Ok(text),
            Err(_) => Ok("(binary file — preview unavailable)".into()),
        }
    }

    /// Render context sections for selected knowledge base ids (for agent prompts).
    pub fn context_section(
        &self,
        ids: &[String],
        max_file_chars: usize,
        max_total_chars: usize,
    ) -> String {
        if ids.is_empty() {
            return String::new();
        }
        let per_file = max_file_chars.max(200);
        let total_limit = max_total_chars.max(per_file);
        let mut out = String::from(
            "## Knowledge Bases\nSelected global knowledge bases available for reference:\n",
        );
        for id in ids {
            let Ok(kb) = self.get(id) else {
                continue;
            };
            out.push_str(&format!(
                "\n### Knowledge Base: {} (`{}`)\n",
                kb.name, kb.id
            ));
            if !kb.description.trim().is_empty() {
                out.push_str(kb.description.trim());
                out.push('\n');
            }
            let files: Vec<KnowledgeFile> = self
                .list_files(id)
                .into_iter()
                .filter(|f| !f.is_dir)
                .collect();
            if files.is_empty() {
                out.push_str("(no files)\n");
                continue;
            }
            for file in files {
                if out.len() >= total_limit {
                    out.push_str("\n… knowledge context truncated\n");
                    return out;
                }
                out.push_str(&format!("\n#### File: {}\n", file.path));
                match self.read_file(id, &file.path) {
                    Ok(text) => {
                        let remaining = total_limit.saturating_sub(out.len());
                        let budget = per_file.min(remaining);
                        let snippet: String = text.chars().take(budget).collect();
                        out.push_str(&snippet);
                        if !snippet.ends_with('\n') {
                            out.push('\n');
                        }
                    }
                    Err(e) => out.push_str(&format!("(unable to read: {e})\n")),
                }
            }
        }
        out.trim_end().to_string()
    }
}

fn collect_tree(base: &Path, dir: &Path, out: &mut Vec<KnowledgeFile>) {
    KnowledgeBaseStore::collect_tree(base, dir, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knowledge_base_crud_and_file_tree() {
        let dir = tempfile::tempdir().unwrap();
        let store = KnowledgeBaseStore::new(dir.path().join("kb"));
        let kb = store.create("Product Docs", "Docs for product").unwrap();
        assert_eq!(kb.name, "Product Docs");
        assert!(store.create("Product Docs", "").is_err());
        store
            .add_file(&kb.id, "guides/start.md", "# Start\nHello KB")
            .unwrap();
        store.add_file(&kb.id, "README.md", "root notes").unwrap();
        let files = store.list_files(&kb.id);
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, vec!["README.md", "guides", "guides/start.md"]);
        assert_eq!(
            store.read_file(&kb.id, "guides/start.md").unwrap(),
            "# Start\nHello KB"
        );
        assert!(store.add_file(&kb.id, "../escape.txt", "x").is_err());
        assert!(store.delete_file(&kb.id, "../escape.txt").is_err());
        store.delete_file(&kb.id, "README.md").unwrap();
        let list = store.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].file_count, 1);
        let context = store.context_section(std::slice::from_ref(&kb.id), 2000, 5000);
        assert!(context.contains("guides/start.md"));
        assert!(context.contains("Hello KB"));
        store.delete(&kb.id).unwrap();
        assert!(store.list().is_empty());
        assert!(store.get(&kb.id).is_err());
    }

    #[test]
    fn rejects_invalid_paths() {
        assert!(KnowledgeBaseStore::normalize_rel_path("").is_err());
        assert!(KnowledgeBaseStore::normalize_rel_path("/abs").is_err());
        assert!(KnowledgeBaseStore::normalize_rel_path("../x").is_err());
        assert_eq!(
            KnowledgeBaseStore::normalize_rel_path("a\\b\\c.txt").unwrap(),
            "a/b/c.txt"
        );
    }
}
