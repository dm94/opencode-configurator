use crate::i18n::{Lang, f};
use crate::model::{Agent, Rule};
use serde_json::Value;
use serde_yaml_ng::Value as Yaml;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// A Markdown agent file (`agent(s)/**/*.md`) read from the global or project config.
#[derive(Debug, Clone)]
pub struct AgentFile {
    /// ID used by opencode: frontmatter `name` if present, else the path under agent(s)/ without `.md`.
    pub id: String,
    /// ID derived from the file path alone.
    pub path_id: String,
    pub path: PathBuf,
    /// "global" or "proyecto".
    pub source: String,
    pub agent: Agent,
    /// Frontmatter keys we do not edit (name, temperature, request, ...) kept as raw lines.
    pub extra_lines: Vec<String>,
    /// Top-level frontmatter blocks (key + raw text) in file order, so untoched fields keep their exact YAML.
    blocks: Vec<RawBlock>,
    /// Agent values parsed from the file, used to detect which fields were edited.
    baseline: Agent,
    /// Frontmatter keys that cannot be edited without losing data.
    warnings: Vec<String>,
    /// Exact body text read from disk (normalized line endings).
    body_raw: String,
    /// Exact file content read from disk when the file was loaded.
    raw: String,
}

#[derive(Debug, Clone)]
struct RawBlock {
    /// Top-level key name, empty for comments and blank lines.
    key: String,
    /// Original lines of this block joined with `\n`.
    text: String,
}

const KNOWN_KEYS: [&str; 10] = [
    "description",
    "mode",
    "model",
    "color",
    "system",
    "steps",
    "hidden",
    "disabled",
    "permission",
    "permissions",
];

fn is_known_key(key: &str) -> bool {
    KNOWN_KEYS.contains(&key)
}

impl AgentFile {
    /// Update the known on-disk content after this app writes the file.
    pub fn set_raw(&mut self, raw: String) {
        let parsed = parse_md(&raw);
        self.agent = parsed.agent.clone();
        self.extra_lines = parsed.extra_lines;
        self.blocks = parsed.blocks;
        self.baseline = parsed.agent;
        self.warnings = parsed.warnings;
        self.body_raw = parsed.body_raw;
        self.raw = raw;
    }

    /// Frontmatter keys that cannot be represented in the editor without loss.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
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
                    'r' => out.push('\r'),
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

fn yaml_str(s: &str) -> String {
    let safe = !s.is_empty()
        && !s.starts_with(' ')
        && !s.ends_with(' ')
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '/'));
    if safe {
        s.to_string()
    } else {
        let mut out = String::from("\"");
        for c in s.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                other => out.push(other),
            }
        }
        out.push('"');
        out
    }
}

/// V1 action names mapped to V2 (`bash` -> `shell`, `task` -> `subagent`, `write`/`patch` -> `edit`).
fn map_action(action: &str) -> String {
    match action.trim() {
        "bash" => "shell".into(),
        "task" => "subagent".into(),
        "write" | "patch" | "apply_patch" => "edit".into(),
        other => other.to_string(),
    }
}

fn add_warning(warnings: &mut Vec<String>, key: &str) {
    if !warnings.iter().any(|w| w == key) {
        warnings.push(key.to_string());
    }
}

fn unwrap_tag(v: &Yaml) -> &Yaml {
    match v {
        Yaml::Tagged(t) => unwrap_tag(&t.value),
        other => other,
    }
}

fn is_effect(s: &str) -> bool {
    matches!(s, "allow" | "ask" | "deny")
}

fn yaml_string(v: &Yaml, key: &str, warnings: &mut Vec<String>) -> Option<String> {
    match unwrap_tag(v) {
        Yaml::Null => None,
        Yaml::String(s) => Some(s.clone()),
        _ => {
            add_warning(warnings, key);
            None
        }
    }
}

fn yaml_v1_permissions(v: &Yaml, rules: &mut Vec<Rule>, warnings: &mut Vec<String>) {
    let Yaml::Mapping(map) = unwrap_tag(v) else {
        if !matches!(v, Yaml::Null) {
            add_warning(warnings, "permission");
        }
        return;
    };
    for (k, val) in map {
        let Some(action) = k.as_str() else {
            add_warning(warnings, "permission");
            continue;
        };
        let val = unwrap_tag(val);
        match val {
            Yaml::String(effect) if is_effect(effect) => {
                rules.push(Rule::new(map_action(action), "*", effect.clone()));
            }
            Yaml::Mapping(resources) => {
                for (rk, rv) in resources {
                    let resource = rk.as_str();
                    let effect = match unwrap_tag(rv) {
                        Yaml::String(e) if is_effect(e) => Some(e.clone()),
                        _ => None,
                    };
                    match (resource, effect) {
                        (Some(res), Some(effect)) => {
                            rules.push(Rule::new(map_action(action), res, effect));
                        }
                        _ => add_warning(warnings, "permission"),
                    }
                }
            }
            _ => add_warning(warnings, "permission"),
        }
    }
}

fn yaml_v2_permissions(v: &Yaml, rules: &mut Vec<Rule>, warnings: &mut Vec<String>) {
    let Yaml::Sequence(items) = unwrap_tag(v) else {
        if !matches!(v, Yaml::Null) {
            add_warning(warnings, "permissions");
        }
        return;
    };
    for item in items {
        let Yaml::Mapping(map) = unwrap_tag(item) else {
            add_warning(warnings, "permissions");
            continue;
        };
        let mut action: Option<String> = None;
        let mut resource: Option<String> = None;
        let mut effect: Option<String> = None;
        let mut lossy = false;
        for (k, val) in map {
            let Some(field) = k.as_str() else {
                lossy = true;
                continue;
            };
            let text = match unwrap_tag(val) {
                Yaml::String(s) => Some(s.clone()),
                _ => None,
            };
            match field {
                "action" => match text {
                    Some(s) => action = Some(s),
                    None => lossy = true,
                },
                "resource" => match text {
                    Some(s) => resource = Some(s),
                    None => lossy = true,
                },
                "effect" => match text {
                    Some(s) if is_effect(&s) => effect = Some(s),
                    _ => lossy = true,
                },
                _ => lossy = true,
            }
        }
        match (action, effect) {
            (Some(a), Some(e)) => {
                let res = resource.unwrap_or_else(|| "*".into());
                rules.push(Rule::new(a, res, e));
                if lossy {
                    add_warning(warnings, "permissions");
                }
            }
            _ => add_warning(warnings, "permissions"),
        }
    }
}

/// Parse the YAML frontmatter into `Agent` values and list the fields that can lose data when edited.
fn parse_yaml_frontmatter(fm: &str, blocks: &[RawBlock]) -> (Agent, Vec<String>) {
    let mut agent = Agent::default();
    let mut warnings: Vec<String> = Vec::new();
    let root: Yaml = match serde_yaml_ng::from_str(fm) {
        Ok(v) => v,
        Err(_) => {
            if blocks.iter().any(|b| !b.key.is_empty()) {
                add_warning(&mut warnings, "frontmatter");
            }
            return (agent, warnings);
        }
    };
    let map = match unwrap_tag(&root) {
        Yaml::Null => return (agent, warnings),
        Yaml::Mapping(m) => m,
        _ => {
            if blocks.iter().any(|b| !b.key.is_empty()) {
                add_warning(&mut warnings, "frontmatter");
            }
            return (agent, warnings);
        }
    };
    for (k, v) in map {
        let Some(key) = k.as_str() else { continue };
        match key {
            "description" => {
                agent.description = yaml_string(v, "description", &mut warnings);
                if agent
                    .description
                    .as_deref()
                    .is_some_and(|s| s.contains('\n'))
                {
                    add_warning(&mut warnings, "description");
                }
            }
            "mode" => {
                agent.mode = yaml_string(v, "mode", &mut warnings);
                if agent.mode.as_deref().is_some_and(|s| s.contains('\n')) {
                    add_warning(&mut warnings, "mode");
                }
            }
            "color" => {
                agent.color = yaml_string(v, "color", &mut warnings);
                if agent.color.as_deref().is_some_and(|s| s.contains('\n')) {
                    add_warning(&mut warnings, "color");
                }
            }
            "system" => {
                agent.system = yaml_string(v, "system", &mut warnings);
            }
            "model" => match unwrap_tag(v) {
                Yaml::Null => {}
                Yaml::String(s) => agent.model = Some(Value::String(s.clone())),
                _ => add_warning(&mut warnings, "model"),
            },
            "steps" => match unwrap_tag(v) {
                Yaml::Null => {}
                Yaml::Number(n) => match n.as_u64().and_then(|v| u32::try_from(v).ok()) {
                    Some(v) => agent.steps = Some(v),
                    None => add_warning(&mut warnings, "steps"),
                },
                _ => add_warning(&mut warnings, "steps"),
            },
            "hidden" => match unwrap_tag(v) {
                Yaml::Null => {}
                Yaml::Bool(b) => agent.hidden = Some(*b),
                _ => add_warning(&mut warnings, "hidden"),
            },
            "disabled" => match unwrap_tag(v) {
                Yaml::Null => {}
                Yaml::Bool(b) => agent.disabled = Some(*b),
                _ => add_warning(&mut warnings, "disabled"),
            },
            "permission" => yaml_v1_permissions(v, &mut agent.permissions, &mut warnings),
            "permissions" => yaml_v2_permissions(v, &mut agent.permissions, &mut warnings),
            _ => {}
        }
    }
    (agent, warnings)
}

/// Top-level key of a frontmatter line, if the line starts a new mapping key.
fn top_level_key(line: &str) -> Option<String> {
    let first = line.chars().next()?;
    if matches!(first, ' ' | '\t' | '-' | '#') {
        return None;
    }
    if first == '"' || first == '\'' {
        let mut escape = false;
        for (idx, c) in line.char_indices().skip(1) {
            if escape {
                escape = false;
                continue;
            }
            if c == '\\' && first == '"' {
                escape = true;
                continue;
            }
            if c == first {
                let end = idx + c.len_utf8();
                if line[end..].starts_with(':') {
                    return Some(unquote(&line[..end]));
                }
                return None;
            }
        }
        return None;
    }
    let (k, _) = line.split_once(':')?;
    let k = k.trim();
    if k.is_empty() { None } else { Some(unquote(k)) }
}

fn split_blocks(fm: &[&str]) -> Vec<RawBlock> {
    let mut blocks: Vec<RawBlock> = Vec::new();
    for line in fm {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            blocks.push(RawBlock {
                key: String::new(),
                text: line.to_string(),
            });
            continue;
        }
        if let Some(key) = top_level_key(line) {
            blocks.push(RawBlock {
                key,
                text: line.to_string(),
            });
        } else if let Some(last) = blocks.last_mut() {
            last.text.push('\n');
            last.text.push_str(line);
        } else {
            blocks.push(RawBlock {
                key: String::new(),
                text: line.to_string(),
            });
        }
    }
    blocks
}

struct ParsedMd {
    agent: Agent,
    extra_lines: Vec<String>,
    blocks: Vec<RawBlock>,
    warnings: Vec<String>,
    body_raw: String,
}

fn parse_md(content: &str) -> ParsedMd {
    let normalized = content.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut agent = Agent::default();
    let mut extra_lines: Vec<String> = Vec::new();
    let mut blocks: Vec<RawBlock> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut body_start = 0;

    if lines.first().map(|l| l.trim()) == Some("---")
        && let Some(pos) = lines.iter().skip(1).position(|l| l.trim() == "---")
    {
        let end = pos + 1;
        let fm = &lines[1..end];
        body_start = end + 1;
        blocks = split_blocks(fm);
        let (parsed_agent, parsed_warnings) = parse_yaml_frontmatter(&fm.join("\n"), &blocks);
        agent = parsed_agent;
        warnings = parsed_warnings;
        for b in &blocks {
            if !b.key.is_empty() && !is_known_key(&b.key) {
                for l in b.text.split('\n') {
                    extra_lines.push(l.to_string());
                }
            }
        }
    }

    let body_raw = if body_start < lines.len() {
        lines[body_start..].join("\n")
    } else {
        String::new()
    };
    let body = body_raw.trim_start_matches('\n').trim_end().to_string();
    if !body.is_empty() {
        agent.system = Some(body);
    }
    ParsedMd {
        agent,
        extra_lines,
        blocks,
        warnings,
        body_raw,
    }
}

/// Parse a Markdown agent file into the shared `Agent` model plus preserved frontmatter lines and body.
#[cfg(test)]
pub fn parse_agent_md(content: &str) -> (Agent, Vec<String>, String) {
    let parsed = parse_md(content);
    let body = parsed
        .body_raw
        .trim_start_matches('\n')
        .trim_end()
        .to_string();
    (parsed.agent, parsed.extra_lines, body)
}

fn emit_str_field(
    fm: &mut Vec<String>,
    key: &str,
    cur: &Option<String>,
    base: &Option<String>,
    raw: &str,
    seen: &mut Vec<String>,
) {
    if seen.iter().any(|s| s == key) {
        return;
    }
    seen.push(key.to_string());
    if cur == base {
        fm.push(raw.to_string());
    } else if let Some(v) = cur {
        fm.push(format!("{key}: {}", yaml_str(v)));
    }
}

fn emit_new_str(
    fm: &mut Vec<String>,
    seen: &[String],
    key: &str,
    cur: &Option<String>,
    base: &Option<String>,
) {
    if seen.iter().any(|s| s == key) || cur == base {
        return;
    }
    if let Some(v) = cur {
        fm.push(format!("{key}: {}", yaml_str(v)));
    }
}

fn emit_permissions(fm: &mut Vec<String>, rules: &[Rule]) {
    if rules.is_empty() {
        return;
    }
    fm.push("permissions:".into());
    for r in rules {
        fm.push(format!("  - action: {}", yaml_str(&r.action)));
        fm.push(format!("    resource: {}", yaml_str(&r.resource)));
        fm.push(format!("    effect: {}", yaml_str(&r.effect)));
    }
}

/// Render an `AgentFile` back to Markdown (frontmatter + body). Untouched fields keep their original YAML.
pub fn render_agent_md(file: &AgentFile) -> String {
    let a = &file.agent;
    let b = &file.baseline;
    let mut fm: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let perms_changed = a.permissions != b.permissions;
    let mut perms_emitted = false;

    for block in &file.blocks {
        let key = block.key.as_str();
        match key {
            "description" => emit_str_field(
                &mut fm,
                key,
                &a.description,
                &b.description,
                &block.text,
                &mut seen,
            ),
            "mode" => emit_str_field(&mut fm, key, &a.mode, &b.mode, &block.text, &mut seen),
            "model" => {
                if seen.iter().any(|s| s == "model") {
                    continue;
                }
                seen.push("model".to_string());
                if a.model == b.model {
                    fm.push(block.text.clone());
                } else if let Some(v) = &a.model {
                    let text = match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    fm.push(format!("model: {}", yaml_str(&text)));
                }
            }
            "color" => emit_str_field(&mut fm, key, &a.color, &b.color, &block.text, &mut seen),
            "steps" => {
                if seen.iter().any(|s| s == "steps") {
                    continue;
                }
                seen.push("steps".to_string());
                if a.steps == b.steps {
                    fm.push(block.text.clone());
                } else if let Some(v) = a.steps {
                    fm.push(format!("steps: {v}"));
                }
            }
            "hidden" => {
                if seen.iter().any(|s| s == "hidden") {
                    continue;
                }
                seen.push("hidden".to_string());
                if a.hidden == b.hidden {
                    fm.push(block.text.clone());
                } else if let Some(v) = a.hidden {
                    fm.push(format!("hidden: {v}"));
                }
            }
            "disabled" => {
                if seen.iter().any(|s| s == "disabled") {
                    continue;
                }
                seen.push("disabled".to_string());
                if a.disabled == b.disabled {
                    fm.push(block.text.clone());
                } else if let Some(v) = a.disabled {
                    fm.push(format!("disabled: {v}"));
                }
            }
            "permission" | "permissions" => {
                if !perms_changed {
                    fm.push(block.text.clone());
                } else if !perms_emitted {
                    emit_permissions(&mut fm, &a.permissions);
                    perms_emitted = true;
                }
            }
            _ => fm.push(block.text.clone()),
        }
    }

    emit_new_str(
        &mut fm,
        &seen,
        "description",
        &a.description,
        &b.description,
    );
    emit_new_str(&mut fm, &seen, "mode", &a.mode, &b.mode);
    if !seen.iter().any(|s| s == "model")
        && a.model != b.model
        && let Some(v) = &a.model
    {
        let text = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        fm.push(format!("model: {}", yaml_str(&text)));
    }
    emit_new_str(&mut fm, &seen, "color", &a.color, &b.color);
    if !seen.iter().any(|s| s == "steps")
        && a.steps != b.steps
        && let Some(v) = a.steps
    {
        fm.push(format!("steps: {v}"));
    }
    if !seen.iter().any(|s| s == "hidden")
        && a.hidden != b.hidden
        && let Some(v) = a.hidden
    {
        fm.push(format!("hidden: {v}"));
    }
    if !seen.iter().any(|s| s == "disabled")
        && a.disabled != b.disabled
        && let Some(v) = a.disabled
    {
        fm.push(format!("disabled: {v}"));
    }
    let has_perm_block = file
        .blocks
        .iter()
        .any(|blk| blk.key == "permission" || blk.key == "permissions");
    if !has_perm_block && perms_changed {
        emit_permissions(&mut fm, &a.permissions);
    }

    let mut out = String::from("---\n");
    for l in &fm {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str("---\n");
    if a.system == b.system {
        out.push_str(&file.body_raw);
    } else {
        let body = a
            .system
            .as_deref()
            .unwrap_or("")
            .trim_start_matches('\n')
            .trim_end();
        if !body.is_empty() {
            out.push('\n');
            out.push_str(body);
            out.push('\n');
        }
    }
    out
}

pub fn read_agent_file(path: &Path, path_id: &str, source: &str) -> Option<AgentFile> {
    let raw = fs::read_to_string(path).ok()?;
    let parsed = parse_md(&raw);
    // A frontmatter `name` overrides the path-derived ID (opencode v2).
    let name_id = parsed
        .extra_lines
        .iter()
        .find_map(|l| l.strip_prefix("name:").map(|v| unquote(v.trim())))
        .filter(|s| !s.trim().is_empty());
    let id = name_id.unwrap_or_else(|| path_id.to_string());
    Some(AgentFile {
        id,
        path_id: path_id.to_string(),
        path: path.to_path_buf(),
        source: source.to_string(),
        baseline: parsed.agent.clone(),
        agent: parsed.agent,
        extra_lines: parsed.extra_lines,
        blocks: parsed.blocks,
        warnings: parsed.warnings,
        body_raw: parsed.body_raw,
        raw,
    })
}

/// Write the agent Markdown file. Returns `true` only when the file content changed.
/// Fails when the file on disk changed since it was loaded, so external edits are not overwritten.
pub fn write_agent_file(file: &AgentFile, lang: Lang) -> Result<bool, String> {
    let path = &file.path;
    let current = fs::read_to_string(path).map_err(|e| {
        f(
            lang,
            "err.read",
            &[&path.display().to_string(), &e.to_string()],
        )
    })?;
    let text = render_agent_md(file);
    if current == text || current.replace("\r\n", "\n") == text {
        return Ok(false);
    }
    if current != file.raw {
        return Err(f(
            lang,
            "agents.err_changed",
            &[&path.display().to_string()],
        ));
    }
    crate::fsutil::backup_file(path, lang)?;
    crate::fsutil::atomic_write(path, &text, lang)?;
    Ok(true)
}

fn scan_agent_dir(root: &Path, dir: &Path, source: &str, out: &mut BTreeMap<String, AgentFile>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            scan_agent_dir(root, &path, source, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel = rel.with_extension("");
            let path_id = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/");
            if let Some(file) = read_agent_file(&path, &path_id, source) {
                out.insert(file.id.clone(), file);
            }
        }
    }
}

/// Find Markdown agents in `~/.config/opencode/agent(s)` and `.opencode/agent(s)`.
/// Also reads the V1 `mode(s)` directories. Project files override global ones with the same ID.
pub fn discover_agent_files(base_dir: &Path, global_dir: &Path) -> Vec<AgentFile> {
    let mut map: BTreeMap<String, AgentFile> = BTreeMap::new();
    let roots = [
        (global_dir.to_path_buf(), "global"),
        (base_dir.join(".opencode"), "proyecto"),
    ];
    for (root, source) in roots {
        for sub in ["agents", "agent", "modes", "mode"] {
            let dir = root.join(sub);
            if dir.is_dir() {
                scan_agent_dir(&dir, &dir, source, &mut map);
            }
        }
    }
    map.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent_file_from(raw: &str) -> AgentFile {
        let parsed = parse_md(raw);
        AgentFile {
            id: "test".into(),
            path_id: "test".into(),
            path: PathBuf::from("test.md"),
            source: "global".into(),
            baseline: parsed.agent.clone(),
            agent: parsed.agent,
            extra_lines: parsed.extra_lines,
            blocks: parsed.blocks,
            warnings: parsed.warnings,
            body_raw: parsed.body_raw,
            raw: raw.to_string(),
        }
    }

    #[test]
    fn parses_v1_frontmatter() {
        let raw = "---\nname: CodeReviewer\ndescription: Code review agent\nmode: subagent\ntemperature: 0.1\npermission:\n  bash:\n    \"*\": \"deny\"\n  edit: \"allow\"\n  task:\n    contextscout: \"allow\"\n---\n\n# Reviewer\n\nBody text\n";
        let (a, extra, body) = parse_agent_md(raw);
        assert_eq!(a.description.as_deref(), Some("Code review agent"));
        assert_eq!(a.mode.as_deref(), Some("subagent"));
        assert_eq!(a.steps, None);
        assert_eq!(extra, vec!["name: CodeReviewer", "temperature: 0.1"]);
        assert_eq!(body, "# Reviewer\n\nBody text");
        assert_eq!(a.system.as_deref(), Some("# Reviewer\n\nBody text"));
        assert_eq!(
            a.permissions,
            vec![
                Rule::new("shell", "*", "deny"),
                Rule::new("edit", "*", "allow"),
                Rule::new("subagent", "contextscout", "allow"),
            ]
        );
    }

    #[test]
    fn parses_v2_permissions_and_roundtrips() {
        let raw = "---\ndescription: \"Reviews: code\"\nmode: subagent\nmodel: anthropic/claude#high\nsteps: 12\nhidden: true\npermissions:\n  - action: edit\n    resource: \"*\"\n    effect: deny\n  - action: shell\n    resource: \"git status *\"\n    effect: allow\n---\nBody\n";
        let file = agent_file_from(raw);
        let a = &file.agent;
        assert_eq!(a.description.as_deref(), Some("Reviews: code"));
        assert_eq!(a.model, Some(Value::String("anthropic/claude#high".into())));
        assert_eq!(a.steps, Some(12));
        assert_eq!(a.hidden, Some(true));
        assert_eq!(a.permissions.len(), 2);
        assert_eq!(
            a.permissions[1],
            Rule::new("shell", "git status *", "allow")
        );

        let text = render_agent_md(&file);
        let back = agent_file_from(&text);
        assert_eq!(back.agent.permissions, file.agent.permissions);
        assert_eq!(back.agent.description, file.agent.description);
        assert_eq!(back.agent.mode, file.agent.mode);
        assert_eq!(back.agent.system.as_deref(), Some("Body"));
        assert_eq!(text, raw);
    }

    #[test]
    fn preserves_multiline_and_nested_metadata_when_editing_model() {
        let raw = "---\nname: reviewer\ndescription: |\n  Reviews code\n  with details\nmode: subagent\nmodel: old/model\nsteps: 5\ntools:\n  bash: false\n  nested:\n    - one\n    - two\npermission:\n  bash:\n    \"*\": \"deny\"\n  edit:\n    \"src/**\": \"allow\"\n---\n\nBody line\n";
        let mut file = agent_file_from(raw);
        assert_eq!(
            file.agent.description.as_deref(),
            Some("Reviews code\nwith details\n")
        );
        assert_eq!(
            file.agent.permissions,
            vec![
                Rule::new("shell", "*", "deny"),
                Rule::new("edit", "src/**", "allow"),
            ]
        );
        assert!(file.warnings().iter().any(|w| w == "description"));

        file.agent.model = Some(Value::String("new/model".into()));
        let text = render_agent_md(&file);
        assert!(
            text.contains("description: |\n  Reviews code\n  with details\n"),
            "{text}"
        );
        assert!(
            text.contains("tools:\n  bash: false\n  nested:\n    - one\n    - two\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "permission:\n  bash:\n    \"*\": \"deny\"\n  edit:\n    \"src/**\": \"allow\"\n"
            ),
            "{text}"
        );
        assert!(text.contains("model: new/model\n"), "{text}");
        assert!(text.contains("steps: 5\n"), "{text}");
        assert!(text.ends_with("---\n\nBody line\n"), "{text}");

        let back = agent_file_from(&text);
        assert_eq!(back.agent.description, file.agent.description);
        assert_eq!(back.agent.permissions, file.agent.permissions);
        assert_eq!(back.agent.model, file.agent.model);
        assert_eq!(back.agent.steps, file.agent.steps);
        assert_eq!(back.extra_lines, file.extra_lines);
    }

    #[test]
    fn warns_on_lossy_permissions_and_preserves_them() {
        let raw = "---\ndescription: x\npermissions:\n  - action: shell\n    resource: \"*\"\n    effect: deny\n    custom: 1\n---\nBody\n";
        let mut file = agent_file_from(raw);
        assert!(file.warnings().iter().any(|w| w == "permissions"));
        assert_eq!(
            file.agent.permissions,
            vec![Rule::new("shell", "*", "deny")]
        );

        file.agent.description = Some("y".into());
        let text = render_agent_md(&file);
        assert_eq!(
            text,
            "---\ndescription: y\npermissions:\n  - action: shell\n    resource: \"*\"\n    effect: deny\n    custom: 1\n---\nBody\n"
        );
    }

    #[test]
    fn invalid_yaml_frontmatter_is_preserved() {
        let raw = "---\ndescription: Review\nmode: : bad\n---\nBody\n";
        let mut file = agent_file_from(raw);
        assert!(file.warnings().iter().any(|w| w == "frontmatter"));
        file.agent.description = Some("New".into());
        let text = render_agent_md(&file);
        assert_eq!(text, "---\ndescription: New\nmode: : bad\n---\nBody\n");
    }

    #[test]
    #[ignore]
    fn prints_real_global_agents() {
        let global = crate::model::global_config_dir();
        let base = std::env::current_dir().unwrap();
        let found = discover_agent_files(&base, &global);
        for f in &found {
            println!(
                "id={} path_id={} src={} mode={:?} rules={} desc={:?}",
                f.id,
                f.path_id,
                f.source,
                f.agent.mode,
                f.agent.permissions.len(),
                f.agent.description
            );
        }
        assert!(!found.is_empty());
    }

    #[test]
    fn write_agent_file_skips_unchanged_crlf_file() {
        let root = std::env::temp_dir().join(format!("occ-agent-write-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("reviewer.md");
        let raw = "---\r\ndescription: Review\r\nmode: subagent\r\n---\r\n\r\nBody\r\n";
        fs::write(&path, raw).unwrap();
        let file = read_agent_file(&path, "reviewer", "global").unwrap();
        assert_eq!(write_agent_file(&file, Lang::all()[0]), Ok(false));
        assert_eq!(fs::read(&path).unwrap(), raw.as_bytes());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn write_agent_file_rejects_external_change() {
        let root = std::env::temp_dir().join(format!("occ-agent-ext-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("reviewer.md");
        let raw = "---\ndescription: Review\nmode: subagent\n---\n\nBody\n";
        fs::write(&path, raw).unwrap();
        let mut file = read_agent_file(&path, "reviewer", "global").unwrap();
        let external = "---\ndescription: Edited outside\nmode: subagent\n---\n\nBody\n";
        fs::write(&path, external).unwrap();
        file.agent.description = Some("Changed in app".into());
        assert!(write_agent_file(&file, Lang::all()[0]).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), external);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn discovers_nested_agent_files() {
        let root = std::env::temp_dir().join(format!("occ-agents-{}", std::process::id()));
        let base = root.join("proj");
        let global = root.join("global");
        fs::create_dir_all(global.join("agent").join("subagents").join("code")).unwrap();
        fs::create_dir_all(base.join(".opencode").join("agents")).unwrap();
        fs::write(
            global.join("agent").join("subagents").join("code").join("reviewer.md"),
            "---\nname: CodeReviewer\ndescription: Review\nmode: subagent\ntemperature: 0.1\npermission:\n  task:\n    contextscout: \"allow\"\n---\nBody",
        )
        .unwrap();
        fs::write(
            base.join(".opencode").join("agents").join("helper.md"),
            "---\ndescription: Helper\nmode: subagent\n---\nHelp",
        )
        .unwrap();
        let found = discover_agent_files(&base, &global);
        let ids: Vec<&str> = found.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, vec!["CodeReviewer", "helper"]);
        let rev = found.iter().find(|f| f.id == "CodeReviewer").unwrap();
        assert_eq!(rev.path_id, "subagents/code/reviewer");
        assert_eq!(rev.source, "global");
        assert_eq!(
            rev.extra_lines,
            vec!["name: CodeReviewer", "temperature: 0.1"]
        );
        assert_eq!(
            rev.agent.permissions,
            vec![Rule::new("subagent", "contextscout", "allow")]
        );
        let helper = found.iter().find(|f| f.id == "helper").unwrap();
        assert_eq!(helper.source, "proyecto");
        let _ = fs::remove_dir_all(&root);
    }
}
