use std::path::{Path, PathBuf};

use mortenx_core::{MortenxError, Result};
use serde::{Deserialize, Serialize};

use crate::sandbox::Workspace;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DirEntryInfo {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GrepMatch {
    pub path: String,
    pub line: usize,
    pub text: String,
}

/// Read a workspace file. `offset` is a 1-based starting line, `limit` max lines.
pub fn read_file(
    ws: &Workspace,
    rel: &str,
    offset: Option<usize>,
    limit: Option<usize>,
) -> Result<String> {
    let path = ws.resolve_existing(rel)?;
    if path.is_dir() {
        return Err(MortenxError::Tool(format!("{rel} is a directory")));
    }
    let content = std::fs::read_to_string(&path)
        .map_err(|e| MortenxError::Tool(format!("failed to read {rel}: {e}")))?;
    let lines: Vec<&str> = content.lines().collect();
    let start = offset.unwrap_or(1).max(1) - 1;
    if start >= lines.len() {
        return Ok(String::new());
    }
    let end = match limit {
        Some(l) => (start + l).min(lines.len()),
        None => lines.len(),
    };
    Ok(lines[start..end].join("\n"))
}

/// Write (or append) content to a workspace file. Returns bytes written.
pub fn write_file(ws: &Workspace, rel: &str, content: &str, append: bool) -> Result<usize> {
    let path = ws.resolve_for_write(rel)?;
    if path.is_dir() {
        return Err(MortenxError::Tool(format!("{rel} is a directory")));
    }
    if append {
        let existing = std::fs::read_to_string(&path).unwrap_or_default();
        let combined = format!("{existing}{content}");
        std::fs::write(&path, &combined)
            .map_err(|e| MortenxError::Tool(format!("failed to write {rel}: {e}")))?;
        Ok(combined.len())
    } else {
        std::fs::write(&path, content)
            .map_err(|e| MortenxError::Tool(format!("failed to write {rel}: {e}")))?;
        Ok(content.len())
    }
}

/// Replace text in a file. When `replace_all` is false, `old` must occur exactly once.
pub fn edit_file(
    ws: &Workspace,
    rel: &str,
    old: &str,
    new: &str,
    replace_all: bool,
) -> Result<usize> {
    if old.is_empty() {
        return Err(MortenxError::Tool("old string must not be empty".into()));
    }
    let path = ws.resolve_existing(rel)?;
    let content = std::fs::read_to_string(&path)
        .map_err(|e| MortenxError::Tool(format!("failed to read {rel}: {e}")))?;
    let count = content.matches(old).count();
    if count == 0 {
        return Err(MortenxError::Tool(format!("old string not found in {rel}")));
    }
    if count > 1 && !replace_all {
        return Err(MortenxError::Tool(format!(
            "old string occurs {count} times in {rel}; set replace_all or provide more context"
        )));
    }
    let updated = if replace_all {
        content.replace(old, new)
    } else {
        content.replacen(old, new, 1)
    };
    std::fs::write(&path, updated)
        .map_err(|e| MortenxError::Tool(format!("failed to write {rel}: {e}")))?;
    Ok(count)
}

/// List directory entries, optionally recursively.
pub fn list_dir(ws: &Workspace, rel: &str, recursive: bool) -> Result<Vec<DirEntryInfo>> {
    let base = if rel.trim().is_empty() || rel == "." {
        ws.root().to_path_buf()
    } else {
        ws.resolve_existing(rel)?
    };
    if !base.is_dir() {
        return Err(MortenxError::Tool(format!("{rel} is not a directory")));
    }
    let mut out = Vec::new();
    collect_dir(ws, &base, recursive, &mut out)?;
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

fn collect_dir(
    ws: &Workspace,
    dir: &Path,
    recursive: bool,
    out: &mut Vec<DirEntryInfo>,
) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let rel = path
            .strip_prefix(ws.root())
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() && !ws.allow_symlinks_flag() {
            continue;
        }
        out.push(DirEntryInfo {
            path: rel,
            is_dir: meta.is_dir(),
            size: if meta.is_file() { meta.len() } else { 0 },
        });
        if recursive && meta.is_dir() {
            collect_dir(ws, &path, true, out)?;
        }
    }
    Ok(())
}

/// Find files matching a glob pattern relative to the workspace root.
pub fn glob_files(ws: &Workspace, pattern: &str, max_results: usize) -> Result<Vec<String>> {
    if Path::new(pattern).is_absolute() || pattern.contains("..") {
        return Err(MortenxError::Sandbox(format!(
            "invalid glob pattern: {pattern}"
        )));
    }
    let full = ws.root().join(pattern).to_string_lossy().to_string();
    let mut out = Vec::new();
    let paths = glob::glob(&full).map_err(|e| MortenxError::Tool(format!("invalid glob: {e}")))?;
    for entry in paths {
        let path = match entry {
            Ok(p) => p,
            Err(_) => continue,
        };
        if path.is_dir() {
            continue;
        }
        if !path.starts_with(ws.root()) {
            continue;
        }
        let rel = path
            .strip_prefix(ws.root())
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push(rel);
        if out.len() >= max_results {
            break;
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Search file contents with a regular expression.
pub fn grep_files(
    ws: &Workspace,
    pattern: &str,
    rel: Option<&str>,
    case_insensitive: bool,
    max_results: usize,
) -> Result<Vec<GrepMatch>> {
    let regex_str = if case_insensitive {
        format!("(?i){pattern}")
    } else {
        pattern.to_string()
    };
    let re = regex::Regex::new(&regex_str)
        .map_err(|e| MortenxError::Tool(format!("invalid regex: {e}")))?;
    let base = match rel {
        Some(p) if !p.is_empty() && p != "." => ws.resolve_existing(p)?,
        _ => ws.root().to_path_buf(),
    };
    let mut files = Vec::new();
    if base.is_file() {
        files.push(base);
    } else {
        collect_files(ws, &base, &mut files)?;
    }
    files.sort();
    let mut out = Vec::new();
    for file in files {
        let Ok(content) = std::fs::read_to_string(&file) else {
            continue;
        };
        let rel = file
            .strip_prefix(ws.root())
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        for (i, line) in content.lines().enumerate() {
            if re.is_match(line) {
                out.push(GrepMatch {
                    path: rel.clone(),
                    line: i + 1,
                    text: line.chars().take(400).collect(),
                });
                if out.len() >= max_results {
                    return Ok(out);
                }
            }
        }
    }
    Ok(out)
}

fn collect_files(ws: &Workspace, dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() && !ws.allow_symlinks_flag() {
            continue;
        }
        if meta.is_dir() {
            collect_files(ws, &path, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::new(dir.path()).unwrap();
        (dir, ws)
    }

    #[test]
    fn write_read_and_append() {
        let (_d, ws) = setup();
        assert_eq!(write_file(&ws, "a.txt", "hello\n", false).unwrap(), 6);
        write_file(&ws, "a.txt", "world\n", true).unwrap();
        assert_eq!(read_file(&ws, "a.txt", None, None).unwrap(), "hello\nworld");
        assert_eq!(read_file(&ws, "a.txt", Some(2), Some(1)).unwrap(), "world");
    }

    #[test]
    fn edit_requires_unique_match_unless_replace_all() {
        let (_d, ws) = setup();
        write_file(&ws, "a.txt", "foo foo bar", false).unwrap();
        assert!(edit_file(&ws, "a.txt", "foo", "baz", false).is_err());
        assert_eq!(edit_file(&ws, "a.txt", "foo", "baz", true).unwrap(), 2);
        assert_eq!(read_file(&ws, "a.txt", None, None).unwrap(), "baz baz bar");
        assert!(edit_file(&ws, "a.txt", "missing", "x", true).is_err());
    }

    #[test]
    fn list_dir_flat_and_recursive() {
        let (_d, ws) = setup();
        write_file(&ws, "a.txt", "1", false).unwrap();
        write_file(&ws, "sub/b.txt", "22", false).unwrap();
        let flat = list_dir(&ws, ".", false).unwrap();
        assert_eq!(
            flat.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
            vec!["a.txt", "sub"]
        );
        let rec = list_dir(&ws, ".", true).unwrap();
        let names: Vec<_> = rec.iter().map(|e| e.path.as_str()).collect();
        assert!(names.contains(&"sub/b.txt"));
        assert_eq!(rec.iter().find(|e| e.path == "sub/b.txt").unwrap().size, 2);
    }

    #[test]
    fn glob_and_grep() {
        let (_d, ws) = setup();
        write_file(
            &ws,
            "src/main.rs",
            "fn main() { println!(\"Hello\"); }",
            false,
        )
        .unwrap();
        write_file(&ws, "src/lib.rs", "pub fn hello() {}", false).unwrap();
        write_file(&ws, "README.md", "hello world", false).unwrap();
        let rs = glob_files(&ws, "**/*.rs", 100).unwrap();
        assert_eq!(rs, vec!["src/lib.rs", "src/main.rs"]);
        assert!(glob_files(&ws, "../*.rs", 10).is_err());
        let hits = grep_files(&ws, "hello", Some("src"), true, 100).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].path, "src/lib.rs");
        assert_eq!(hits[1].line, 1);
        let hits = grep_files(&ws, "Hello", None, false, 100).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "src/main.rs");
    }
}
