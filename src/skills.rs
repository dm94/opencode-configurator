use crate::i18n::{Lang, f};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillInfo {
    /// Path-derived ID (directory name or file stem).
    pub id: String,
    pub name: String,
    pub description: String,
    pub autoinvoke: bool,
    pub path: PathBuf,
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillDoc {
    pub name: String,
    pub description: String,
    pub body: String,
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let inner = &s[1..s.len() - 1];
        let mut out = String::new();
        let mut escape = false;
        for c in inner.chars() {
            if escape {
                match c {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else {
                out.push(c);
            }
        }
        out
    } else if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        s[1..s.len() - 1].replace("''", "'")
    } else {
        s.to_string()
    }
}

fn yaml_scalar(s: &str) -> String {
    let needs_quotes = s.is_empty()
        || s.starts_with(' ')
        || s.ends_with(' ')
        || s.chars().any(|c| ":#{}[],&*?|-<>=!%@`'\"\n\r".contains(c));
    if needs_quotes {
        let mut out = String::from("\"");
        for c in s.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                other => out.push(other),
            }
        }
        out.push('"');
        out
    } else {
        s.to_string()
    }
}

/// Parse a SKILL.md file (frontmatter + body). Also returns the autoinvoke flag.
pub fn parse_skill(content: &str) -> (SkillDoc, bool) {
    let normalized = content.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut doc = SkillDoc::default();
    let mut autoinvoke = true;
    let mut body_start = 0;
    if lines.first().map(|l| l.trim()) == Some("---")
        && let Some(end) = lines.iter().skip(1).position(|l| l.trim() == "---")
    {
        let end = end + 1;
        for line in &lines[1..end] {
            let t = line.trim();
            if let Some(v) = t.strip_prefix("name:") {
                doc.name = unquote(v);
            } else if let Some(v) = t.strip_prefix("description:") {
                doc.description = unquote(v);
            } else if let Some((_, v)) = t.split_once("opencode/autoinvoke:") {
                autoinvoke = v.trim() != "false";
            } else if let Some(v) = t.strip_prefix("disable-model-invocation:") {
                autoinvoke = v.trim() != "true";
            }
        }
        body_start = end + 1;
    }
    let body = if body_start < lines.len() {
        lines[body_start..].join("\n")
    } else {
        String::new()
    };
    doc.body = body.trim_start_matches('\n').trim_end().to_string();
    (doc, autoinvoke)
}

pub fn render_skill(doc: &SkillDoc, autoinvoke: bool) -> String {
    let mut out = String::from("---\n");
    out.push_str(&format!("name: {}\n", yaml_scalar(doc.name.trim())));
    out.push_str(&format!(
        "description: {}\n",
        yaml_scalar(doc.description.trim())
    ));
    if !autoinvoke {
        out.push_str("disable-model-invocation: true\n");
    }
    out.push_str("---\n\n");
    out.push_str(doc.body.trim_start_matches('\n').trim_end());
    out.push('\n');
    out
}

#[cfg(test)]
pub fn read_skill(path: &Path, lang: Lang) -> Result<(SkillDoc, bool), String> {
    let (doc, autoinvoke, _) = read_skill_raw(path, lang)?;
    Ok((doc, autoinvoke))
}

/// Read a skill file and also return its exact text.
pub fn read_skill_raw(path: &Path, lang: Lang) -> Result<(SkillDoc, bool, String), String> {
    let raw = fs::read_to_string(path).map_err(|e| {
        f(
            lang,
            "err.read",
            &[&path.display().to_string(), &e.to_string()],
        )
    })?;
    let (doc, autoinvoke) = parse_skill(&raw);
    Ok((doc, autoinvoke, raw))
}

pub fn resolve_source(base_dir: &Path, source: &str) -> Option<PathBuf> {
    let s = source.trim();
    if s.is_empty() || s.starts_with("http://") || s.starts_with("https://") {
        return None;
    }
    if let Some(rest) = s.strip_prefix("~/") {
        return Some(crate::model::home_dir().join(rest));
    }
    let p = PathBuf::from(s);
    if p.is_absolute() {
        Some(p)
    } else {
        Some(base_dir.join(p))
    }
}

fn scan_dir(dir: &Path, source: &str, depth: usize, out: &mut BTreeMap<String, SkillInfo>) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        if path.is_dir() {
            let skill_md = path.join("SKILL.md");
            if skill_md.is_file() {
                let id = name.clone();
                insert_skill(&id, &skill_md, source, out);
            } else {
                scan_dir(&path, source, depth + 1, out);
            }
        } else if path.is_file()
            && path.extension().and_then(|e| e.to_str()) == Some("md")
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            insert_skill(stem, &path, source, out);
        }
    }
}

fn insert_skill(id: &str, path: &Path, source: &str, out: &mut BTreeMap<String, SkillInfo>) {
    let (doc, autoinvoke) = fs::read_to_string(path)
        .map(|raw| parse_skill(&raw))
        .unwrap_or_default();
    let name = if doc.name.is_empty() {
        id.to_string()
    } else {
        doc.name
    };
    out.insert(
        id.to_string(),
        SkillInfo {
            id: id.to_string(),
            name,
            description: doc.description,
            autoinvoke,
            path: path.to_path_buf(),
            source: source.to_string(),
        },
    );
}

/// Find skills in the global dir, the project `.opencode/skills` dir and the config `skills` entries.
/// Later sources override earlier ones with the same ID.
pub fn discover_skills(
    base_dir: &Path,
    global_dir: &Path,
    extra_sources: &[String],
) -> Vec<SkillInfo> {
    let mut map: BTreeMap<String, SkillInfo> = BTreeMap::new();
    scan_dir(&global_dir.join("skills"), "global", 0, &mut map);
    scan_dir(
        &base_dir.join(".opencode").join("skills"),
        "proyecto",
        0,
        &mut map,
    );
    for src in extra_sources {
        if let Some(path) = resolve_source(base_dir, src) {
            scan_dir(&path, src.trim(), 0, &mut map);
        }
    }
    map.into_values().collect()
}

/// Validate a skill ID: lowercase kebab-case, 1-64 chars.
pub fn valid_skill_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
}

/// Create `.opencode/skills/<id>/SKILL.md` under base_dir. Fails if it already exists.
pub fn create_skill(
    base_dir: &Path,
    id: &str,
    doc: &SkillDoc,
    autoinvoke: bool,
    lang: Lang,
) -> Result<PathBuf, String> {
    if !valid_skill_id(id) {
        return Err(f(lang, "err.skill_id", &[]));
    }
    let dir = base_dir.join(".opencode").join("skills").join(id);
    let path = dir.join("SKILL.md");
    if path.exists() {
        return Err(f(
            lang,
            "err.skill_exists",
            &[id, &path.display().to_string()],
        ));
    }
    fs::create_dir_all(&dir).map_err(|e| {
        f(
            lang,
            "err.create_dir",
            &[&dir.display().to_string(), &e.to_string()],
        )
    })?;
    crate::fsutil::atomic_write(&path, &render_skill(doc, autoinvoke), lang)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter_and_body() {
        let raw = "---\nname: Git Release\ndescription: Prepare release notes\n---\n\n## Workflow\n\n1. Do it\n";
        let (doc, autoinvoke) = parse_skill(raw);
        assert_eq!(doc.name, "Git Release");
        assert_eq!(doc.description, "Prepare release notes");
        assert_eq!(doc.body, "## Workflow\n\n1. Do it");
        assert!(autoinvoke);
    }

    #[test]
    fn parses_quoted_values_and_autoinvoke_flags() {
        let raw = "---\nname: \"A: B\"\ndescription: 'Don''t fail'\nmetadata:\n  opencode/autoinvoke: false\n---\nBody";
        let (doc, autoinvoke) = parse_skill(raw);
        assert_eq!(doc.name, "A: B");
        assert_eq!(doc.description, "Don't fail");
        assert!(!autoinvoke);
        assert_eq!(doc.body, "Body");

        let (_, autoinvoke) = parse_skill("---\ndisable-model-invocation: true\n---\nBody");
        assert!(!autoinvoke);
        // opencode/autoinvoke wins over disable-model-invocation.
        let (_, autoinvoke) = parse_skill(
            "---\ndisable-model-invocation: true\nmetadata:\n  opencode/autoinvoke: true\n---\n",
        );
        assert!(autoinvoke);
    }

    #[test]
    fn render_roundtrips() {
        let doc = SkillDoc {
            name: "Git Release".into(),
            description: "Prepare: release notes".into(),
            body: "## Workflow\n\n1. Do it".into(),
        };
        for autoinvoke in [true, false] {
            let text = render_skill(&doc, autoinvoke);
            let (back, flag) = parse_skill(&text);
            assert_eq!(back.name, doc.name);
            assert_eq!(back.description, doc.description);
            assert_eq!(back.body.trim_end(), doc.body.trim_end());
            assert_eq!(flag, autoinvoke);
            // Saving the parsed result again gives the same file.
            assert_eq!(render_skill(&back, flag), text);
        }
        // No frontmatter: body is the whole file.
        let (doc, _) = parse_skill("Just text");
        assert_eq!(doc.body, "Just text");
    }

    #[test]
    fn discovers_project_and_extra_skills() {
        let root = std::env::temp_dir().join(format!("occ-skills-{}", std::process::id()));
        let base = root.join("proj");
        let global = root.join("global");
        let skills = base.join(".opencode").join("skills");
        fs::create_dir_all(skills.join("git-release")).unwrap();
        fs::create_dir_all(skills.join("teams").join("deploy")).unwrap();
        fs::create_dir_all(global.join("skills").join("git-release")).unwrap();
        fs::create_dir_all(base.join("team-skills")).unwrap();
        fs::write(
            skills.join("git-release").join("SKILL.md"),
            "---\nname: Git Release\ndescription: Project version\n---\nBody",
        )
        .unwrap();
        fs::write(
            skills.join("review.md"),
            "---\ndescription: Review code\n---\nBody",
        )
        .unwrap();
        fs::write(
            skills.join("teams").join("deploy").join("SKILL.md"),
            "---\ndescription: Deploy app\n---\nBody",
        )
        .unwrap();
        fs::write(
            global.join("skills").join("git-release").join("SKILL.md"),
            "---\ndescription: Global version\n---\nBody",
        )
        .unwrap();
        fs::write(
            base.join("team-skills").join("extra.md"),
            "---\ndescription: Extra\n---\n",
        )
        .unwrap();

        let found = discover_skills(
            &base,
            &global,
            &[
                "./team-skills".to_string(),
                "https://example.com/skills/".to_string(),
            ],
        );
        let ids: Vec<&str> = found.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["deploy", "extra", "git-release", "review"]);
        let git = found.iter().find(|s| s.id == "git-release").unwrap();
        assert_eq!(git.description, "Project version");
        assert_eq!(git.source, "proyecto");
        assert_eq!(git.name, "Git Release");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn validates_and_creates_skill() {
        assert!(valid_skill_id("git-release"));
        assert!(!valid_skill_id("Git Release"));
        assert!(!valid_skill_id("-bad"));
        let root = std::env::temp_dir().join(format!("occ-create-{}", std::process::id()));
        let doc = SkillDoc {
            name: "Demo".into(),
            description: "Demo skill".into(),
            body: "Do it".into(),
        };
        let lang = Lang::from_system();
        let path = create_skill(&root, "demo", &doc, true, lang).unwrap();
        assert!(path.exists());
        assert!(path.ends_with("SKILL.md"));
        assert_eq!(path.parent().unwrap().file_name().unwrap(), "demo");
        let (back, _) = read_skill(&path, lang).unwrap();
        assert_eq!(back, doc);
        assert!(create_skill(&root, "demo", &doc, true, lang).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
