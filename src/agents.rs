use crate::i18n::{f, Lang};
use crate::model::{Agent, Rule};
use serde_json::Value;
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
    /// Exact file content read from disk when the file was loaded.
    raw: String,
}

impl AgentFile {
    /// Update the known on-disk content after this app writes the file.
    pub fn set_raw(&mut self, raw: String) {
        self.raw = raw;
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
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '/'));
    if safe {
        s.to_string()
    } else {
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

fn split_kv(line: &str) -> Option<(String, String)> {
    let (k, v) = line.split_once(':')?;
    let k = k.trim();
    if k.is_empty() {
        return None;
    }
    Some((unquote(k), unquote(v.trim())))
}

fn parse_permissions_v2(lines: &[&str]) -> Vec<Rule> {
    let mut rules: Vec<Rule> = Vec::new();
    let mut cur: Option<(String, String, String)> = None;
    let flush = |cur: &mut Option<(String, String, String)>, rules: &mut Vec<Rule>| {
        if let Some((a, r, e)) = cur.take() {
            if !a.is_empty() && matches!(e.as_str(), "allow" | "ask" | "deny") {
                rules.push(Rule::new(map_action(&a), if r.is_empty() { "*".into() } else { r }, e));
            }
        }
    };
    for raw in lines {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        let t = match t.strip_prefix("- ") {
            Some(rest) => {
                flush(&mut cur, &mut rules);
                cur = Some((String::new(), String::new(), String::new()));
                rest.trim()
            }
            None => t,
        };
        // Inline flow map: { action: shell, resource: "*", effect: deny }
        if t.starts_with('{') && t.ends_with('}') {
            for part in t[1..t.len() - 1].split(',') {
                if let Some((k, v)) = split_kv(part) {
                    if let Some((a, r, e)) = cur.as_mut() {
                        match k.as_str() {
                            "action" => *a = v,
                            "resource" => *r = v,
                            "effect" => *e = v,
                            _ => {}
                        }
                    }
                }
            }
            continue;
        }
        if let Some((k, v)) = split_kv(t) {
            if let Some((a, r, e)) = cur.as_mut() {
                match k.as_str() {
                    "action" => *a = v,
                    "resource" => *r = v,
                    "effect" => *e = v,
                    _ => {}
                }
            }
        }
    }
    flush(&mut cur, &mut rules);
    rules
}

fn parse_permission_v1(lines: &[&str]) -> Vec<Rule> {
    let mut rules: Vec<Rule> = Vec::new();
    let mut action = String::new();
    for raw in lines {
        if raw.trim().is_empty() {
            continue;
        }
        let Some((k, v)) = split_kv(raw.trim()) else { continue };
        let indent = raw.len() - raw.trim_start().len();
        if v.is_empty() {
            // `bash:` opens a resource map
            action = k;
        } else if indent <= 2 {
            // `edit: deny` is a direct effect
            if matches!(v.as_str(), "allow" | "ask" | "deny") {
                rules.push(Rule::new(map_action(&k), "*", v));
                action.clear();
            } else {
                action = k;
            }
        } else if !action.is_empty() && matches!(v.as_str(), "allow" | "ask" | "deny") {
            rules.push(Rule::new(map_action(&action), if k.is_empty() { "*".into() } else { k }, v));
        }
    }
    rules
}

/// Parse a Markdown agent file into the shared `Agent` model plus preserved frontmatter lines and body.
pub fn parse_agent_md(content: &str) -> (Agent, Vec<String>, String) {
    let normalized = content.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut agent = Agent::default();
    let mut extra_lines: Vec<String> = Vec::new();
    let mut body_start = 0;

    if lines.first().map(|l| l.trim()) == Some("---") {
        if let Some(pos) = lines.iter().skip(1).position(|l| l.trim() == "---") {
            let end = pos + 1;
            let fm = &lines[1..end];
            body_start = end + 1;

            // Group top-level keys with their indented blocks.
            let mut blocks: Vec<(String, Vec<&str>)> = Vec::new();
            for line in fm {
                let is_top = !line.is_empty() && !line.starts_with(' ') && !line.starts_with('\t') && !line.starts_with('-');
                if is_top && line.contains(':') {
                    let key = line.split_once(':').map(|(k, _)| unquote(k)).unwrap_or_default();
                    blocks.push((key, vec![*line]));
                } else if let Some(last) = blocks.last_mut() {
                    last.1.push(*line);
                }
            }

            for (key, block) in blocks {
                let first_val = block[0].split_once(':').map(|(_, v)| unquote(v.trim())).unwrap_or_default();
                match key.as_str() {
                    "description" if !first_val.is_empty() => agent.description = Some(first_val),
                    "mode" if !first_val.is_empty() => agent.mode = Some(first_val),
                    "model" if !first_val.is_empty() => agent.model = Some(parse_model(&first_val)),
                    "color" if !first_val.is_empty() => agent.color = Some(first_val),
                    "system" if !first_val.is_empty() => agent.system = Some(first_val),
                    "steps" => agent.steps = first_val.parse::<u32>().ok(),
                    "hidden" => agent.hidden = parse_bool(&first_val),
                    "disabled" => agent.disabled = parse_bool(&first_val),
                    "permission" => {
                        let rest: Vec<&str> = block[1..].to_vec();
                        let rules = parse_permission_v1(&rest);
                        agent.permissions.extend(rules);
                    }
                    "permissions" => {
                        let rest: Vec<&str> = block[1..].to_vec();
                        let rules = parse_permissions_v2(&rest);
                        agent.permissions.extend(rules);
                    }
                    _ => {
                        for l in &block {
                            extra_lines.push((*l).trim_end().to_string());
                        }
                    }
                }
            }
        }
    }

    let body = if body_start < lines.len() {
        lines[body_start..].join("\n")
    } else {
        String::new()
    };
    agent.system = Some(body.trim_start_matches('\n').trim_end().to_string()).filter(|s| !s.is_empty());
    (agent, extra_lines, body.trim_start_matches('\n').trim_end().to_string())
}

fn parse_model(v: &str) -> Value {
    // `provider/model#variant` stays a string; numbers and objects are not expected.
    Value::String(v.to_string())
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim() {
        "true" | "yes" => Some(true),
        "false" | "no" => Some(false),
        _ => None,
    }
}

/// Render an `AgentFile` back to Markdown (frontmatter + body). Preserved unknown keys go first.
pub fn render_agent_md(file: &AgentFile) -> String {
    let a = &file.agent;
    let mut fm: Vec<String> = Vec::new();
    for l in &file.extra_lines {
        fm.push(l.clone());
    }
    if let Some(v) = &a.description {
        fm.push(format!("description: {}", yaml_str(v)));
    }
    if let Some(v) = &a.mode {
        fm.push(format!("mode: {}", yaml_str(v)));
    }
    if let Some(v) = &a.model {
        let text = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        fm.push(format!("model: {}", yaml_str(&text)));
    }
    if let Some(v) = &a.color {
        fm.push(format!("color: {}", yaml_str(v)));
    }
    if let Some(v) = a.steps {
        fm.push(format!("steps: {v}"));
    }
    if a.hidden == Some(true) {
        fm.push("hidden: true".into());
    }
    if a.disabled == Some(true) {
        fm.push("disabled: true".into());
    }
    if !a.permissions.is_empty() {
        fm.push("permissions:".into());
        for r in &a.permissions {
            fm.push(format!("  - action: {}", yaml_str(&r.action)));
            fm.push(format!("    resource: {}", yaml_str(&r.resource)));
            fm.push(format!("    effect: {}", yaml_str(&r.effect)));
        }
    }
    let body = a.system.clone().unwrap_or_default();
    let mut out = String::from("---\n");
    for l in fm {
        out.push_str(&l);
        out.push('\n');
    }
    out.push_str("---\n");
    let body = body.trim_start_matches('\n').trim_end();
    if !body.is_empty() {
        out.push('\n');
        out.push_str(body);
        out.push('\n');
    }
    out
}

pub fn read_agent_file(path: &Path, path_id: &str, source: &str) -> Option<AgentFile> {
    let raw = fs::read_to_string(path).ok()?;
    let (agent, extra_lines, _) = parse_agent_md(&raw);
    // A frontmatter `name` overrides the path-derived ID (opencode v2).
    let name_id = extra_lines
        .iter()
        .find_map(|l| l.strip_prefix("name:").map(|v| unquote(v.trim())))
        .filter(|s| !s.trim().is_empty());
    let id = name_id.unwrap_or_else(|| path_id.to_string());
    Some(AgentFile {
        id,
        path_id: path_id.to_string(),
        path: path.to_path_buf(),
        source: source.to_string(),
        agent,
        extra_lines,
        raw,
    })
}

/// Write the agent Markdown file. Returns `true` only when the file content changed.
/// Fails when the file on disk changed since it was loaded, so external edits are not overwritten.
pub fn write_agent_file(file: &AgentFile, lang: Lang) -> Result<bool, String> {
    let path = &file.path;
    let current = fs::read_to_string(path)
        .map_err(|e| f(lang, "err.read", &[&path.display().to_string(), &e.to_string()]))?;
    let text = render_agent_md(file);
    if current == text || current.replace("\r\n", "\n") == text {
        return Ok(false);
    }
    if current != file.raw {
        return Err(f(lang, "agents.err_changed", &[&path.display().to_string()]));
    }
    fs::write(path, text)
        .map_err(|e| f(lang, "err.write", &[&path.display().to_string(), &e.to_string()]))?;
    Ok(true)
}

fn scan_agent_dir(root: &Path, dir: &Path, source: &str, out: &mut BTreeMap<String, AgentFile>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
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
            let Ok(rel) = path.strip_prefix(root) else { continue };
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
        let (a, extra, _) = parse_agent_md(raw);
        assert_eq!(a.description.as_deref(), Some("Reviews: code"));
        assert_eq!(a.model, Some(Value::String("anthropic/claude#high".into())));
        assert_eq!(a.steps, Some(12));
        assert_eq!(a.hidden, Some(true));
        assert_eq!(a.permissions.len(), 2);
        assert_eq!(a.permissions[1], Rule::new("shell", "git status *", "allow"));

        let file = AgentFile {
            id: "reviewer".into(),
            path_id: "reviewer".into(),
            path: PathBuf::from("reviewer.md"),
            source: "global".into(),
            agent: a,
            extra_lines: extra,
            raw: String::new(),
        };
        let text = render_agent_md(&file);
        let (back, _, body) = parse_agent_md(&text);
        assert_eq!(back.permissions, file.agent.permissions);
        assert_eq!(back.description, file.agent.description);
        assert_eq!(back.mode, file.agent.mode);
        assert_eq!(body, "Body");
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
                f.id, f.path_id, f.source, f.agent.mode, f.agent.permissions.len(), f.agent.description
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
        assert_eq!(rev.extra_lines, vec!["name: CodeReviewer", "temperature: 0.1"]);
        assert_eq!(rev.agent.permissions, vec![Rule::new("subagent", "contextscout", "allow")]);
        let helper = found.iter().find(|f| f.id == "helper").unwrap();
        assert_eq!(helper.source, "proyecto");
        let _ = fs::remove_dir_all(&root);
    }
}
