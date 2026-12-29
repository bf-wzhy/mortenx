use std::path::{Component, Path, PathBuf};

use mortenx_core::{MortenxError, Result};

/// Workspace-scoped filesystem sandbox.
///
/// All paths passed to tools are relative to `root`; `..` components, absolute
/// paths and symlink escapes are rejected.
#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
    allow_symlinks: bool,
}

impl Workspace {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        std::fs::create_dir_all(root)?;
        let root = root.canonicalize()?;
        Ok(Self {
            root,
            allow_symlinks: false,
        })
    }

    pub fn with_allow_symlinks(mut self, allow: bool) -> Self {
        self.allow_symlinks = allow;
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn allow_symlinks_flag(&self) -> bool {
        self.allow_symlinks
    }

    /// Validate that `rel` is a relative path with no parent-dir components.
    fn relative_path(rel: &str) -> Result<PathBuf> {
        if rel.contains('\0') {
            return Err(MortenxError::Sandbox("path contains NUL byte".into()));
        }
        let path = Path::new(rel);
        if path.is_absolute() {
            return Err(MortenxError::Sandbox(format!(
                "absolute paths are not allowed: {rel}"
            )));
        }
        let mut clean = PathBuf::new();
        for comp in path.components() {
            match comp {
                Component::Normal(c) => clean.push(c),
                Component::CurDir => {}
                Component::ParentDir => {
                    return Err(MortenxError::Sandbox(format!(
                        "path escapes workspace: {rel}"
                    )))
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(MortenxError::Sandbox(format!(
                        "absolute paths are not allowed: {rel}"
                    )))
                }
            }
        }
        Ok(clean)
    }

    /// Resolve an existing path inside the workspace, rejecting escapes.
    pub fn resolve_existing(&self, rel: &str) -> Result<PathBuf> {
        let clean = Self::relative_path(rel)?;
        let joined = self.root.join(&clean);
        let canonical = joined
            .canonicalize()
            .map_err(|e| MortenxError::NotFound(format!("{rel}: {e}")))?;
        if !canonical.starts_with(&self.root) {
            return Err(MortenxError::Sandbox(format!(
                "path escapes workspace via symlink: {rel}"
            )));
        }
        if !self.allow_symlinks {
            // Reject any symlink component within the workspace.
            let mut cursor = self.root.clone();
            for comp in clean.components() {
                cursor.push(comp);
                if let Ok(meta) = std::fs::symlink_metadata(&cursor) {
                    if meta.file_type().is_symlink() {
                        return Err(MortenxError::Sandbox(format!(
                            "symlinks are not allowed: {rel}"
                        )));
                    }
                }
            }
        }
        Ok(canonical)
    }

    /// Resolve a path for writing, creating parent directories as needed.
    pub fn resolve_for_write(&self, rel: &str) -> Result<PathBuf> {
        let clean = Self::relative_path(rel)?;
        if clean.as_os_str().is_empty() {
            return Err(MortenxError::Sandbox("empty path".into()));
        }
        let joined = self.root.join(&clean);
        // Check existing prefix components for symlink escapes before creating.
        let mut cursor = self.root.clone();
        for comp in clean.components() {
            cursor.push(comp);
            match std::fs::symlink_metadata(&cursor) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() && !self.allow_symlinks {
                        return Err(MortenxError::Sandbox(format!(
                            "symlinks are not allowed: {rel}"
                        )));
                    }
                    let canon = cursor
                        .canonicalize()
                        .map_err(|e| MortenxError::Sandbox(e.to_string()))?;
                    if !canon.starts_with(&self.root) {
                        return Err(MortenxError::Sandbox(format!(
                            "path escapes workspace via symlink: {rel}"
                        )));
                    }
                }
                Err(_) => {
                    // Remaining path does not exist yet: safe to create parents.
                    if let Some(parent) = joined.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    break;
                }
            }
        }
        Ok(joined)
    }

    /// Join and lexically validate a relative path without touching the filesystem.
    pub fn lexical_path(&self, rel: &str) -> Result<PathBuf> {
        Ok(self.root.join(Self::relative_path(rel)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::new(dir.path()).unwrap();
        (dir, ws)
    }

    #[test]
    fn resolves_relative_path() {
        let (_d, ws) = ws();
        std::fs::write(ws.root().join("a.txt"), "hi").unwrap();
        let p = ws.resolve_existing("a.txt").unwrap();
        assert!(p.starts_with(ws.root()));
    }

    #[test]
    fn rejects_parent_traversal() {
        let (_d, ws) = ws();
        assert!(ws.resolve_existing("../etc/passwd").is_err());
        assert!(ws.resolve_for_write("a/../../b").is_err());
    }

    #[test]
    fn rejects_absolute_paths() {
        let (_d, ws) = ws();
        assert!(ws.resolve_existing("/etc/passwd").is_err());
        assert!(ws.resolve_for_write("/tmp/x").is_err());
    }

    #[test]
    fn rejects_symlink_escape() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "secret").unwrap();
        let link = dir.path().join("link");
        #[cfg(unix)]
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        #[cfg(windows)]
        {
            // Prefer a real symlink; fall back to a directory junction which does
            // not require Developer Mode / elevation on Windows.
            if std::os::windows::fs::symlink_dir(outside.path(), &link).is_err() {
                let status = std::process::Command::new("cmd")
                    .args(["/C", "mklink", "/J"])
                    .arg(&link)
                    .arg(outside.path())
                    .status()
                    .expect("run mklink");
                assert!(status.success(), "failed to create test symlink/junction");
            }
        }
        let ws = Workspace::new(dir.path()).unwrap();
        let err = ws.resolve_existing("link/secret.txt").unwrap_err();
        assert!(err.to_string().contains("symlink") || err.to_string().contains("escapes"));
        assert!(ws.resolve_for_write("link/new.txt").is_err());
    }

    #[test]
    fn write_creates_parent_dirs() {
        let (_d, ws) = ws();
        let p = ws.resolve_for_write("nested/dir/file.txt").unwrap();
        assert!(p.parent().unwrap().exists());
        assert!(p.starts_with(ws.root()));
    }

    #[test]
    fn lexically_rejects_escape() {
        let (_d, ws) = ws();
        assert!(ws.lexical_path("../x").is_err());
        assert!(ws.lexical_path("a/b").is_ok());
    }
}
