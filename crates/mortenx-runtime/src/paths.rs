use std::path::{Path, PathBuf};

use mortenx_core::{MortenxError, Result};

/// Filesystem layout for runtime-managed data.
#[derive(Debug, Clone)]
pub struct RuntimePaths {
    home: PathBuf,
    workspace_root: PathBuf,
    project_root: PathBuf,
}

impl RuntimePaths {
    pub fn new(project_root: impl AsRef<Path>, workspace_root: impl Into<PathBuf>) -> Self {
        let project_root = project_root.as_ref().to_path_buf();
        let home = project_root.join(".mortenx");
        Self {
            home,
            workspace_root: workspace_root.into(),
            project_root,
        }
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    pub fn workspace_root(&self) -> &Path {
        &self.workspace_root
    }

    /// Validate that an id is safe to use as a path segment.
    pub fn sanitize_id(id: &str) -> Result<String> {
        if id.is_empty()
            || id.len() > 128
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(MortenxError::InvalidInput(format!("invalid id: `{id}`")));
        }
        Ok(id.to_string())
    }

    pub fn thread_dir(&self, thread_id: &str) -> Result<PathBuf> {
        let id = Self::sanitize_id(thread_id)?;
        Ok(self.home.join("threads").join(id))
    }

    /// Per-thread agent workspace (cwd for file/shell tools).
    pub fn thread_workspace(&self, thread_id: &str) -> Result<PathBuf> {
        let id = Self::sanitize_id(thread_id)?;
        Ok(self.workspace_root.join(id))
    }

    pub fn thread_uploads(&self, thread_id: &str) -> Result<PathBuf> {
        Ok(self.thread_dir(thread_id)?.join("uploads"))
    }

    pub fn thread_outputs(&self, thread_id: &str) -> Result<PathBuf> {
        Ok(self.thread_dir(thread_id)?.join("outputs"))
    }

    pub fn project_dir(&self, project_id: &str) -> Result<PathBuf> {
        let id = Self::sanitize_id(project_id)?;
        Ok(self.home.join("projects").join(id))
    }

    /// Shared workspace for all threads assigned to a project.
    pub fn project_workspace(&self, project_id: &str) -> Result<PathBuf> {
        Ok(self.project_dir(project_id)?.join("workspace"))
    }

    /// Cross-conversation public data area exposed as `shared/` inside the
    /// project workspace.
    pub fn project_shared(&self, project_id: &str) -> Result<PathBuf> {
        Ok(self.project_workspace(project_id)?.join("shared"))
    }

    pub fn ensure_project_dirs(&self, project_id: &str) -> Result<(PathBuf, PathBuf)> {
        let ws = self.project_workspace(project_id)?;
        let shared = self.project_shared(project_id)?;
        std::fs::create_dir_all(&shared)?;
        Ok((ws, shared))
    }

    /// Remove all on-disk data for a project.
    pub fn delete_project_dir(&self, project_id: &str) -> Result<()> {
        let dir = self.project_dir(project_id)?;
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn ensure_thread_dirs(&self, thread_id: &str) -> Result<(PathBuf, PathBuf, PathBuf)> {
        let ws = self.thread_workspace(thread_id)?;
        let uploads = self.thread_uploads(thread_id)?;
        let outputs = self.thread_outputs(thread_id)?;
        std::fs::create_dir_all(&ws)?;
        std::fs::create_dir_all(&uploads)?;
        std::fs::create_dir_all(&outputs)?;
        Ok((ws, uploads, outputs))
    }

    /// Remove all on-disk data for a thread.
    pub fn delete_thread_dir(&self, thread_id: &str) -> Result<()> {
        let dir = self.thread_dir(thread_id)?;
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
        let ws = self.thread_workspace(thread_id)?;
        if ws.exists() {
            std::fs::remove_dir_all(ws)?;
        }
        Ok(())
    }

    pub fn skills_dir(&self) -> PathBuf {
        self.project_root.join("skills")
    }
}
