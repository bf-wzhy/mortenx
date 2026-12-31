use std::path::{Path, PathBuf};

use mortenx_core::config::SkillsConfig;
use mortenx_core::{MortenxError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A skill defined by a `SKILL.md` file with YAML frontmatter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub allowed_tools: Vec<String>,
    /// Optional license identifier/name from the standard SKILL.md frontmatter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Optional compatibility/environment note from SKILL.md frontmatter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<String>,
    /// Additional frontmatter metadata (e.g. version, author or nested metadata map).
    #[serde(default)]
    pub metadata: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
}

/// Validate and normalize a skill name (lowercase letters, digits, hyphens).
pub fn normalize_skill_name(name: &str) -> Result<String> {
    let normalized = name.trim().to_ascii_lowercase().replace('_', "-");
    if normalized.is_empty() || normalized.len() > 64 {
        return Err(MortenxError::InvalidInput(
            "skill name must be 1-64 characters".into(),
        ));
    }
    if !normalized
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(MortenxError::InvalidInput(format!(
            "invalid skill name `{name}`: use letters, digits and hyphens"
        )));
    }
    if normalized.starts_with('-') || normalized.ends_with('-') || normalized.contains("--") {
        return Err(MortenxError::InvalidInput(format!(
            "invalid skill name `{name}`: cannot start/end with hyphen or contain `--`"
        )));
    }
    Ok(normalized)
}

/// Parse a `SKILL.md` document (YAML frontmatter + markdown body).
///
/// The frontmatter follows the common Agent Skill convention:
/// `name` and `description` are required; `license`, `compatibility`,
/// `allowed-tools` and `metadata` are optional.
pub fn parse_skill(content: &str) -> Result<Skill> {
    let trimmed = content.strip_prefix('\u{feff}').unwrap_or(content);
    let normalized = trimmed.replace("\r\n", "\n");
    let mut lines = normalized.lines().peekable();
    let first = lines.peek().copied().unwrap_or("").trim();
    if first != "---" {
        return Err(MortenxError::InvalidInput(
            "SKILL.md must start with YAML frontmatter (`---`)".into(),
        ));
    }
    lines.next();
    let mut front = String::new();
    let mut closed = false;
    for line in lines.by_ref() {
        if line.trim() == "---" {
            closed = true;
            break;
        }
        front.push_str(line);
        front.push('\n');
    }
    if !closed {
        return Err(MortenxError::InvalidInput(
            "unterminated SKILL.md frontmatter".into(),
        ));
    }
    let body: String = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    let fm: serde_yaml::Value = serde_yaml::from_str(&front)
        .map_err(|e| MortenxError::InvalidInput(format!("invalid skill frontmatter: {e}")))?;
    let fm_json = serde_json::to_value(&fm).unwrap_or(Value::Null);
    let name_raw = fm_json
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| MortenxError::InvalidInput("skill frontmatter requires `name`".into()))?;
    let name = normalize_skill_name(name_raw)?;
    let description = fm_json
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if description.is_empty() {
        return Err(MortenxError::InvalidInput(
            "skill frontmatter requires a non-empty `description`".into(),
        ));
    }
    let allowed_tools = match fm_json.get("allowed-tools") {
        Some(Value::String(s)) => s
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(String::from))
            .collect(),
        _ => Vec::new(),
    };
    let opt_string = |key: &str| {
        fm_json
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(String::from)
    };
    let license = opt_string("license");
    let compatibility = opt_string("compatibility");
    let mut metadata = Value::Object(Default::default());
    // Merge structured metadata map first, then unknown top-level fields.
    if let Some(Value::Object(map)) = fm_json.get("metadata") {
        if let Some(dst) = metadata.as_object_mut() {
            for (k, v) in map {
                dst.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(dst) = metadata.as_object_mut() {
        if let Some(obj) = fm_json.as_object() {
            for (k, v) in obj {
                if matches!(
                    k.as_str(),
                    "name"
                        | "description"
                        | "allowed-tools"
                        | "license"
                        | "compatibility"
                        | "metadata"
                ) {
                    continue;
                }
                dst.insert(k.clone(), v.clone());
            }
        }
    }
    Ok(Skill {
        name,
        description,
        body,
        allowed_tools,
        license,
        compatibility,
        metadata,
        path: None,
    })
}

/// Render a skill back to canonical `SKILL.md` format (YAML frontmatter + Markdown).
pub fn render_skill(skill: &Skill) -> String {
    let mut doc = serde_yaml::Mapping::new();
    doc.insert(
        serde_yaml::Value::String("name".into()),
        serde_yaml::Value::String(skill.name.clone()),
    );
    doc.insert(
        serde_yaml::Value::String("description".into()),
        serde_yaml::Value::String(skill.description.clone()),
    );
    if let Some(license) = skill.license.as_deref().filter(|s| !s.trim().is_empty()) {
        doc.insert(
            serde_yaml::Value::String("license".into()),
            serde_yaml::Value::String(license.trim().to_string()),
        );
    }
    if let Some(compat) = skill
        .compatibility
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        doc.insert(
            serde_yaml::Value::String("compatibility".into()),
            serde_yaml::Value::String(compat.trim().to_string()),
        );
    }
    if !skill.allowed_tools.is_empty() {
        doc.insert(
            serde_yaml::Value::String("allowed-tools".into()),
            serde_yaml::Value::String(skill.allowed_tools.join(", ")),
        );
    }
    if let Some(obj) = skill.metadata.as_object() {
        if !obj.is_empty() {
            let mut meta = serde_yaml::Mapping::new();
            for (k, v) in obj {
                let yv = serde_yaml::to_value(v).unwrap_or(serde_yaml::Value::Null);
                meta.insert(serde_yaml::Value::String(k.clone()), yv);
            }
            doc.insert(
                serde_yaml::Value::String("metadata".into()),
                serde_yaml::Value::Mapping(meta),
            );
        }
    }
    let mut yaml = serde_yaml::to_string(&serde_yaml::Value::Mapping(doc))
        .unwrap_or_else(|_| format!("name: {}\n", skill.name));
    if let Some(stripped) = yaml.strip_prefix("---\n") {
        yaml = stripped.to_string();
    }
    let mut out = String::from("---\n");
    out.push_str(&yaml);
    if !yaml.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("---\n\n");
    out.push_str(skill.body.trim());
    out.push('\n');
    out
}

/// Discovers and manages skills on disk.
#[derive(Debug, Clone)]
pub struct SkillStore {
    dirs: Vec<PathBuf>,
}

impl SkillStore {
    pub fn new(dirs: Vec<PathBuf>) -> Self {
        Self { dirs }
    }

    pub fn from_config(config: &SkillsConfig, project_root: &Path) -> Self {
        let dirs = config
            .dirs
            .iter()
            .map(|d| {
                let p = PathBuf::from(d);
                if p.is_absolute() {
                    p
                } else {
                    project_root.join(p)
                }
            })
            .collect();
        Self::new(dirs)
    }

    pub fn dirs(&self) -> &[PathBuf] {
        &self.dirs
    }

    fn primary_dir(&self) -> Result<&PathBuf> {
        self.dirs
            .first()
            .ok_or_else(|| MortenxError::Config("no skills directory configured".into()))
    }

    /// Discover all skills, sorted by name (first directory wins on duplicate names).
    pub fn discover(&self) -> Vec<Skill> {
        let mut found = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for dir in &self.dirs {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut paths: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
            paths.sort();
            for path in paths {
                let skill_file = if path.is_dir() {
                    path.join("SKILL.md")
                } else if path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md") {
                    path.clone()
                } else {
                    continue;
                };
                if !skill_file.is_file() {
                    continue;
                }
                let Ok(content) = std::fs::read_to_string(&skill_file) else {
                    continue;
                };
                match parse_skill(&content) {
                    Ok(mut skill) => {
                        skill.path = Some(skill_file.clone());
                        if seen.insert(skill.name.clone()) {
                            found.push(skill);
                        }
                    }
                    Err(e) => {
                        tracing::warn!(path = %skill_file.display(), error = %e, "skipping invalid skill");
                    }
                }
            }
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }

    pub fn list(&self) -> Vec<Skill> {
        self.discover()
    }

    pub fn get(&self, name: &str) -> Option<Skill> {
        let normalized = normalize_skill_name(name).ok()?;
        self.discover().into_iter().find(|s| s.name == normalized)
    }

    /// Create a new skill in the primary skills directory. Rejects existing names.
    pub fn create(&self, skill: &Skill) -> Result<Skill> {
        let name = normalize_skill_name(&skill.name)?;
        if self.get(&name).is_some() {
            return Err(MortenxError::Conflict(format!(
                "skill `{name}` already exists"
            )));
        }
        if skill.description.trim().is_empty() {
            return Err(MortenxError::InvalidInput(
                "skill description must not be empty".into(),
            ));
        }
        let dir = self.primary_dir()?.join(&name);
        std::fs::create_dir_all(&dir)?;
        let mut s = skill.clone();
        s.name = name;
        s.path = Some(dir.join("SKILL.md"));
        std::fs::write(dir.join("SKILL.md"), render_skill(&s))?;
        Ok(s)
    }

    /// Update an existing skill in place (or create if missing when `upsert`).
    pub fn save(&self, skill: &Skill) -> Result<Skill> {
        let name = normalize_skill_name(&skill.name)?;
        let mut s = skill.clone();
        s.name = name.clone();
        let target = if let Some(existing) = self.get(&name) {
            existing
                .path
                .ok_or_else(|| MortenxError::Internal("skill path missing".into()))?
        } else {
            self.primary_dir()?.join(&name).join("SKILL.md")
        };
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&target, render_skill(&s))?;
        s.path = Some(target);
        Ok(s)
    }

    /// Update an existing skill, optionally renaming it.
    pub fn update(&self, original_name: &str, skill: &Skill) -> Result<Skill> {
        let old_name = normalize_skill_name(original_name)?;
        let existing = self
            .get(&old_name)
            .ok_or_else(|| MortenxError::NotFound(format!("skill `{original_name}`")))?;
        let new_name = normalize_skill_name(&skill.name)?;
        let mut updated = skill.clone();
        updated.name = new_name.clone();
        if new_name == old_name {
            let target = existing
                .path
                .ok_or_else(|| MortenxError::Internal("skill path missing".into()))?;
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if updated.description.trim().is_empty() {
                return Err(MortenxError::InvalidInput(
                    "skill description must not be empty".into(),
                ));
            }
            std::fs::write(&target, render_skill(&updated))?;
            updated.path = Some(target);
            return Ok(updated);
        }
        if self.get(&new_name).is_some() {
            return Err(MortenxError::Conflict(format!(
                "skill `{new_name}` already exists"
            )));
        }
        if updated.description.trim().is_empty() {
            return Err(MortenxError::InvalidInput(
                "skill description must not be empty".into(),
            ));
        }
        let new_dir = self.primary_dir()?.join(&new_name);
        std::fs::create_dir_all(&new_dir)?;
        let new_path = new_dir.join("SKILL.md");
        std::fs::write(&new_path, render_skill(&updated))?;
        if let Some(old_path) = existing.path {
            if let Some(dir) = old_path.parent() {
                if dir.file_name().and_then(|n| n.to_str()) == Some(old_name.as_str()) {
                    let _ = std::fs::remove_dir_all(dir);
                } else {
                    let _ = std::fs::remove_file(&old_path);
                }
            }
        }
        updated.path = Some(new_path);
        Ok(updated)
    }

    /// Catalog section optionally restricted to a selected set of skill names.
    pub fn catalog_section_for(&self, selected: Option<&[String]>) -> String {
        let skills: Vec<Skill> = self
            .discover()
            .into_iter()
            .filter(|s| {
                selected
                    .map(|names| names.iter().any(|n| n == &s.name))
                    .unwrap_or(true)
            })
            .collect();
        if skills.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "## Skills\nYou can activate a skill by starting your message with `/skill-name`:\n",
        );
        for s in skills {
            out.push_str(&format!("- `{}`: {}\n", s.name, s.description));
        }
        out.trim_end().to_string()
    }

    /// Delete a skill by name.
    pub fn delete(&self, name: &str) -> Result<()> {
        let normalized = normalize_skill_name(name)?;
        let Some(skill) = self.get(&normalized) else {
            return Err(MortenxError::NotFound(format!("skill `{name}`")));
        };
        let Some(path) = skill.path else {
            return Err(MortenxError::Internal("skill path missing".into()));
        };
        if let Some(dir) = path.parent() {
            if dir.file_name().and_then(|n| n.to_str()) == Some(normalized.as_str()) {
                std::fs::remove_dir_all(dir)?;
            } else {
                std::fs::remove_file(&path)?;
            }
        }
        Ok(())
    }

    /// Catalog section injected into the system prompt.
    pub fn catalog_section(&self) -> String {
        self.catalog_section_for(None)
    }

    /// Return the skill referenced by a leading `/name` slash command, if any.
    pub fn active_from_query(&self, query: &str) -> Option<Skill> {
        let trimmed = query.trim_start();
        let rest = trimmed.strip_prefix('/')?;
        let name = rest.split(|c: char| c.is_whitespace()).next().unwrap_or("");
        if name.is_empty() {
            return None;
        }
        self.get(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "---\nname: Code-Review\ndescription: Review code quality\nallowed-tools: read_file, grep\nversion: 2\n---\n\n# Review\nCheck bugs.\n";

    #[test]
    fn parses_frontmatter_and_body() {
        let s = parse_skill(SAMPLE).unwrap();
        assert_eq!(s.name, "code-review");
        assert_eq!(s.description, "Review code quality");
        assert_eq!(s.allowed_tools, vec!["read_file", "grep"]);
        assert!(s.body.contains("# Review"));
        assert_eq!(s.metadata["version"], 2);
    }

    #[test]
    fn rejects_invalid_skill_documents() {
        assert!(parse_skill("no frontmatter").is_err());
        assert!(parse_skill("---\nname: ../evil\n---\nbody").is_err());
        assert!(parse_skill("---\nname: ok\n").is_err());
        assert!(parse_skill("---\ndescription: no name\n---\n").is_err());
        assert!(normalize_skill_name("a--b").is_err());
        assert_eq!(normalize_skill_name("My_Skill").unwrap(), "my-skill");
    }

    #[test]
    fn render_parse_roundtrip() {
        let s = parse_skill(SAMPLE).unwrap();
        let rendered = render_skill(&s);
        let again = parse_skill(&rendered).unwrap();
        assert_eq!(again.name, s.name);
        assert_eq!(again.description, s.description);
        assert_eq!(again.body, s.body);
        assert_eq!(again.allowed_tools, s.allowed_tools);
        assert_eq!(again.metadata["version"], 2);
    }

    #[test]
    fn store_crud_and_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let store = SkillStore::new(vec![dir.path().join("skills")]);
        assert!(store.discover().is_empty());
        let skill = Skill {
            name: "research".into(),
            description: "Do research".into(),
            body: "Steps...".into(),
            allowed_tools: vec![],
            license: None,
            compatibility: None,
            metadata: serde_json::json!({}),
            path: None,
        };
        store.create(&skill).unwrap();
        assert!(store.create(&skill).is_err()); // duplicate
        assert_eq!(store.list().len(), 1);
        assert_eq!(store.get("research").unwrap().body, "Steps...");
        assert!(store.catalog_section().contains("research"));
        assert!(store.active_from_query("/research find x").is_some());
        assert!(store.active_from_query("/unknown x").is_none());
        assert!(store.active_from_query("plain text").is_none());

        let mut updated = skill.clone();
        updated.description = "Updated".into();
        store.save(&updated).unwrap();
        assert_eq!(store.get("research").unwrap().description, "Updated");
        store.delete("research").unwrap();
        assert!(store.get("research").is_none());
        assert!(store.delete("research").is_err());
    }

    #[test]
    fn standard_frontmatter_fields_and_filtered_catalog() {
        let doc = r#"---
name: release-helper
description: Help prepare releases
license: MIT
compatibility: mortenx >= 0.1
allowed-tools: read_file, grep
metadata:
  author: team
version: 3
---

# Steps
1. Run tests.
"#;
        let skill = parse_skill(doc).unwrap();
        assert_eq!(skill.license.as_deref(), Some("MIT"));
        assert_eq!(skill.compatibility.as_deref(), Some("mortenx >= 0.1"));
        assert_eq!(skill.metadata["author"], "team");
        assert_eq!(skill.metadata["version"], 3);
        let rendered = render_skill(&skill);
        let again = parse_skill(&rendered).unwrap();
        assert_eq!(again, skill);

        let dir = tempfile::tempdir().unwrap();
        let store = SkillStore::new(vec![dir.path().join("skills")]);
        store.create(&skill).unwrap();
        let mut other = skill.clone();
        other.name = "other-skill".into();
        other.description = "Other".into();
        store.create(&other).unwrap();
        let catalog = store.catalog_section_for(Some(&["release-helper".to_string()]));
        assert!(catalog.contains("release-helper"));
        assert!(!catalog.contains("other-skill"));

        let mut renamed = skill.clone();
        renamed.name = "release-v2".into();
        renamed.description = "Updated".into();
        store.update("release-helper", &renamed).unwrap();
        assert!(store.get("release-helper").is_none());
        let saved = store.get("release-v2").unwrap();
        assert_eq!(saved.description, "Updated");
        assert_eq!(saved.license.as_deref(), Some("MIT"));
        assert!(store
            .create(&Skill {
                name: "no-desc".into(),
                description: "".into(),
                body: "x".into(),
                allowed_tools: vec![],
                license: None,
                compatibility: None,
                metadata: serde_json::json!({}),
                path: None,
            })
            .is_err());
    }
}
