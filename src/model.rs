use crate::i18n::{Lang, f};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_SCHEMA: &str = "https://opencode.ai/config.json";

/// One ordered permission rule: action + resource + effect (allow / ask / deny).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub action: String,
    pub resource: String,
    pub effect: String,
}

impl Rule {
    pub fn new(
        action: impl Into<String>,
        resource: impl Into<String>,
        effect: impl Into<String>,
    ) -> Self {
        Rule {
            action: action.into(),
            resource: resource.into(),
            effect: effect.into(),
        }
    }

    pub fn matches(&self, action: &str, resource: &str) -> bool {
        wildcard_match(&self.action, action) && wildcard_match(&self.resource, resource)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Agent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServer {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub environment: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codemode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for McpServer {
    fn default() -> Self {
        McpServer {
            kind: "local".into(),
            command: None,
            cwd: None,
            environment: BTreeMap::new(),
            url: None,
            headers: BTreeMap::new(),
            oauth: None,
            disabled: None,
            codemode: None,
            protocol: None,
            pool: None,
            timeout: None,
            extra: Map::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct McpConfig {
    #[serde(default)]
    pub servers: BTreeMap<String, McpServer>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl McpConfig {
    pub fn is_empty(&self) -> bool {
        self.servers.is_empty() && self.extra.is_empty()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(rename = "$schema", default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub agents: BTreeMap<String, Agent>,
    #[serde(default, skip_serializing_if = "McpConfig::is_empty")]
    pub mcp: McpConfig,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_agent: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// Exact file text that was loaded from disk (or `None` if the file did not exist).
    #[serde(skip)]
    pub disk_raw: Option<String>,
}

/// Equality of the edited configuration. Disk bookkeeping fields are ignored.
impl PartialEq for Config {
    fn eq(&self, other: &Self) -> bool {
        self.schema == other.schema
            && self.agents == other.agents
            && self.mcp == other.mcp
            && self.skills == other.skills
            && self.permissions == other.permissions
            && self.default_agent == other.default_agent
            && self.extra == other.extra
    }
}

impl Config {
    pub fn new() -> Self {
        Config {
            schema: Some(DEFAULT_SCHEMA.into()),
            ..Default::default()
        }
    }

    /// Load an opencode.json / opencode.jsonc file. A missing file gives a new config.
    pub fn load(path: &Path, lang: Lang) -> Result<Config, String> {
        if !path.exists() {
            return Ok(Config::new());
        }
        let raw = fs::read_to_string(path).map_err(|e| {
            f(
                lang,
                "err.read",
                &[&path.display().to_string(), &e.to_string()],
            )
        })?;
        let clean = strip_jsonc(&raw);
        if clean.trim().is_empty() {
            let mut cfg = Config::new();
            cfg.disk_raw = Some(raw);
            return Ok(cfg);
        }
        let mut cfg: Config = serde_json::from_str(&clean).map_err(|e| {
            f(
                lang,
                "err.json",
                &[&path.display().to_string(), &e.to_string()],
            )
        })?;
        cfg.migrate_legacy_mcp();
        cfg.disk_raw = Some(raw);
        Ok(cfg)
    }

    /// Move V1 servers (`mcp.<name>`) into `mcp.servers` and map `enabled` to `disabled`.
    pub fn migrate_legacy_mcp(&mut self) {
        let keys: Vec<String> = self.mcp.extra.keys().cloned().collect();
        for key in keys {
            let Some(v) = self.mcp.extra.get(&key) else {
                continue;
            };
            let is_server = v.as_object().is_some_and(|o| {
                matches!(
                    o.get("type").and_then(Value::as_str),
                    Some("local" | "remote")
                )
            });
            if !is_server {
                continue;
            }
            let Ok(mut srv) = serde_json::from_value::<McpServer>(v.clone()) else {
                continue;
            };
            if let Some(enabled) = srv.extra.remove("enabled")
                && enabled == Value::Bool(false)
                && srv.disabled.is_none()
            {
                srv.disabled = Some(true);
            }
            self.mcp.extra.remove(&key);
            self.mcp.servers.entry(key).or_insert(srv);
        }
    }

    /// Preserve existing JSONC tokens when editing nested values.
    pub fn render(&self, lang: Lang) -> Result<String, String> {
        let value =
            serde_json::to_value(self).map_err(|e| f(lang, "err.serialize", &[&e.to_string()]))?;
        if let Some(original) = &self.disk_raw
            && let Some(merged) = merge_jsonc(original, &value)
        {
            return Ok(merged);
        }
        let mut text = serde_json::to_string_pretty(&value)
            .map_err(|e| f(lang, "err.serialize", &[&e.to_string()]))?;
        text.push('\n');
        if let Some(raw) = &self.disk_raw
            && strip_jsonc(raw).trim().is_empty()
            && !raw.is_empty()
        {
            return Ok(format!("{raw}\n{text}"));
        }
        Ok(text)
    }

    pub fn save(&mut self, path: &Path, lang: Lang) -> Result<(), String> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| {
                f(
                    lang,
                    "err.create_dir",
                    &[&parent.display().to_string(), &e.to_string()],
                )
            })?;
        }
        let text = self.render(lang)?;
        crate::fsutil::backup_file(path, lang)?;
        crate::fsutil::atomic_write(path, &text, lang)?;
        self.disk_raw = Some(text);
        Ok(())
    }

    /// Check fields against the rules of the current OpenCode schema.
    /// Returns `(field path, localized message)` pairs.
    pub fn validate(&self, lang: Lang) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        if let Some(schema) = &self.schema
            && !(schema.starts_with("https://") || schema.starts_with("http://"))
        {
            out.push(("$schema".into(), f(lang, "validation.schema", &[])));
        }
        for (id, a) in &self.agents {
            if let Some(mode) = &a.mode
                && !matches!(mode.as_str(), "primary" | "subagent" | "all")
            {
                let path = format!("agents.{id}.mode");
                out.push((path, f(lang, "validation.mode", &[id, mode])));
            }
            if let Some(steps) = a.steps
                && (steps == 0 || steps > 200)
            {
                let path = format!("agents.{id}.steps");
                out.push((path, f(lang, "validation.steps", &[id])));
            }
            for (i, r) in a.permissions.iter().enumerate() {
                let path = format!("agents.{id}.permissions[{i}]");
                if !matches!(r.effect.as_str(), "allow" | "ask" | "deny") {
                    out.push((
                        path.clone(),
                        f(lang, "validation.rule_effect", &[id, &r.effect]),
                    ));
                }
                if r.action.trim().is_empty() || r.resource.trim().is_empty() {
                    out.push((path, f(lang, "validation.rule_action", &[id])));
                }
            }
        }
        for (name, s) in &self.mcp.servers {
            if !matches!(s.kind.as_str(), "local" | "remote") {
                let path = format!("mcp.servers.{name}.type");
                out.push((path, f(lang, "validation.mcp_kind", &[name, &s.kind])));
            } else if s.kind == "local" {
                let empty = s
                    .command
                    .as_ref()
                    .is_none_or(|c| c.is_empty() || c[0].trim().is_empty());
                if empty {
                    let path = format!("mcp.servers.{name}.command");
                    out.push((path, f(lang, "validation.mcp_command", &[name])));
                }
            } else if s.url.as_deref().is_none_or(|u| {
                !(u.starts_with("https://") || u.starts_with("http://")) || u.len() <= 8
            }) {
                let path = format!("mcp.servers.{name}.url");
                out.push((path, f(lang, "validation.mcp_url", &[name])));
            }
        }
        for (i, src) in self.skills.iter().enumerate() {
            let t = src.trim();
            let url = t.starts_with("https://") || t.starts_with("http://");
            if t.is_empty() || (url && t.len() <= 8) {
                let path = format!("skills[{i}]");
                out.push((path, f(lang, "validation.skill_source", &[&i.to_string()])));
            }
        }
        if let Some(d) = &self.default_agent {
            let builtin = matches!(d.as_str(), "build" | "plan" | "general" | "explore");
            if !builtin && !self.agents.contains_key(d) {
                out.push((
                    "default_agent".into(),
                    f(lang, "validation.default_agent", &[d]),
                ));
            }
        }
        static SCHEMA: std::sync::LazyLock<jsonschema::Validator> =
            std::sync::LazyLock::new(|| {
                let schema: Value = serde_json::from_str(include_str!("opencode.schema.json"))
                    .expect("OpenCode schema");
                jsonschema::options()
                    .with_resource(
                        "https://models.dev/model-schema.json",
                        jsonschema::Resource::from_contents(
                            serde_json::from_str(include_str!("model.schema.json")).unwrap(),
                        )
                        .unwrap(),
                    )
                    .build(&schema)
                    .expect("valid OpenCode schema")
            });
        if let Ok(value) = serde_json::to_value(self) {
            for error in SCHEMA.iter_errors(&value) {
                out.push((error.instance_path.to_string(), error.to_string()));
            }
        }
        out
    }
}

pub fn merge_jsonc(original: &str, new_value: &Value) -> Option<String> {
    let start = skip_trivia(original, 0)?;
    let (body, end) = rewrite_value(original, start, Some(new_value))?;
    let result = format!("{}{}{}", &original[..start], body, &original[end..]);
    let parsed: Value = serde_json::from_str(&strip_jsonc(&result)).ok()?;
    (parsed == *new_value).then_some(result)
}

// Copy trivia and untouched tokens verbatim, replacing only changed values.
fn rewrite_value(s: &str, start: usize, new: Option<&Value>) -> Option<(String, usize)> {
    let bytes = s.as_bytes();
    let first = *bytes.get(start)?;
    let object = first == b'{';
    if !object && first != b'[' {
        let end = if first == b'"' {
            scan_string(s, start)?
        } else {
            start + s[start..].find([',', '}', ']', '/', ' ', '\r', '\n', '\t'])?
        };
        let raw = &s[start..end];
        let text = match new {
            Some(v) if serde_json::from_str::<Value>(raw).ok().as_ref() == Some(v) => {
                raw.to_owned()
            }
            Some(v) => v.to_string(),
            None => String::new(),
        };
        return Some((text, end));
    }
    let close = if object { b'}' } else { b']' };
    let mut pos = start + 1;
    let mut out = String::from(first as char);
    let mut seen = std::collections::BTreeSet::new();
    let mut index = 0;
    let mut kept = false;
    let mut comma = false;
    let mut last_separator = None;
    let mut removed_tail = false;
    loop {
        let token = skip_trivia(s, pos)?;
        out.push_str(&s[pos..token]);
        if *bytes.get(token)? == close {
            pos = token;
            break;
        }
        let (value_start, child) = if object {
            let end = scan_string(s, token)?;
            let key: String = serde_json::from_str(&s[token..end]).ok()?;
            let colon = skip_trivia(s, end)?;
            if *bytes.get(colon)? != b':' {
                return None;
            }
            let child = new.and_then(|v| v.get(&key));
            seen.insert(key);
            (skip_trivia(s, colon + 1)?, child)
        } else {
            (token, new.and_then(|v| v.get(index)))
        };
        let (text, end) = rewrite_value(s, value_start, child)?;
        let sep = skip_trivia(s, end)?;
        let has_comma = *bytes.get(sep)? == b',';
        removed_tail = child.is_none();
        if child.is_some() {
            out.push_str(&s[token..value_start]);
            out.push_str(&text);
            kept = true;
            comma = has_comma;
        }
        out.push_str(&s[end..sep]);
        if has_comma && child.is_some() {
            last_separator = Some(out.len());
            out.push(',')
        }
        pos = sep + usize::from(has_comma);
        index += 1;
    }
    let mut additions = Vec::new();
    match new {
        Some(Value::Object(map)) if object => {
            for (key, value) in map {
                if !seen.contains(key) {
                    additions.push(format!("{}: {}", serde_json::to_string(key).ok()?, value));
                }
            }
        }
        Some(Value::Array(items)) if !object => {
            additions.extend(items.iter().skip(index).map(Value::to_string))
        }
        Some(v) => return Some((v.to_string(), pos + 1)),
        None => return Some((String::new(), pos + 1)),
    }
    if additions.is_empty()
        && removed_tail
        && let Some(i) = last_separator
    {
        out.remove(i);
    }
    if !additions.is_empty() {
        if kept && !comma {
            out.push(',')
        }
        out.push_str(&additions.join(", "));
    }
    out.push(close as char);
    Some((out, pos + 1))
}

fn scan_string(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// Skip whitespace and comments from `pos`.
fn skip_trivia(s: &str, mut pos: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    loop {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos + 1 < bytes.len() && bytes[pos] == b'/' && bytes[pos + 1] == b'/' {
            while pos < bytes.len() && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if pos + 1 < bytes.len() && bytes[pos] == b'/' && bytes[pos + 1] == b'*' {
            pos += 2;
            let mut closed = false;
            while pos + 1 < bytes.len() {
                if bytes[pos] == b'*' && bytes[pos + 1] == b'/' {
                    pos += 2;
                    closed = true;
                    break;
                }
                pos += 1;
            }
            if !closed {
                return None;
            }
            continue;
        }
        return Some(pos);
    }
}

/// Line diff between two texts: unchanged lines start with two spaces, removed with `- `,
/// added with `+ `.
pub fn diff_lines(old: &str, new: &str) -> String {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let (n, m) = (a.len(), b.len());
    // Simple LCS table; configurations are small.
    if n.saturating_mul(m) > 4_000_000 {
        let mut out = String::new();
        for l in &a {
            out.push_str("- ");
            out.push_str(l);
            out.push('\n');
        }
        for l in &b {
            out.push_str("+ ");
            out.push_str(l);
            out.push('\n');
        }
        return out;
    }
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if a[i] == b[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut out = String::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push_str("  ");
            out.push_str(a[i]);
            out.push('\n');
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            out.push_str("- ");
            out.push_str(a[i]);
            out.push('\n');
            i += 1;
        } else {
            out.push_str("+ ");
            out.push_str(b[j]);
            out.push('\n');
            j += 1;
        }
    }
    while i < n {
        out.push_str("- ");
        out.push_str(a[i]);
        out.push('\n');
        i += 1;
    }
    while j < m {
        out.push_str("+ ");
        out.push_str(b[j]);
        out.push('\n');
        j += 1;
    }
    out
}

/// Strip `//` and `/* */` comments and trailing commas, keeping strings intact.
pub fn strip_jsonc(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escape = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        if matches!(c, '}' | ']')
            && let Some(prefix) = out.trim_end().strip_suffix(',')
        {
            out.truncate(prefix.len());
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Whole-value wildcard match: `*` = any run of characters, `?` = one character.
pub fn wildcard_match(pattern: &str, value: &str) -> bool {
    // opencode: a shell pattern ending in " *" also matches the bare command.
    if let Some(prefix) = pattern.strip_suffix(" *")
        && value == prefix
    {
        return true;
    }
    let p: Vec<char> = pattern.chars().collect();
    let v: Vec<char> = value.chars().collect();
    let (mut pi, mut vi) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while vi < v.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == v[vi]) {
            pi += 1;
            vi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some((pi, vi));
            pi += 1;
        } else if let Some((sp, sv)) = star {
            pi = sp + 1;
            vi = sv + 1;
            star = Some((sp, sv + 1));
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// The effect of the last rule that matches action + resource, if any.
pub fn effective_effect(rules: &[Rule], action: &str, resource: &str) -> Option<String> {
    rules
        .iter()
        .rev()
        .find(|r| r.matches(action, resource))
        .map(|r| r.effect.clone())
}

/// Remove exact rules for action+resource, then append the new effect (if any).
/// Appending keeps the "last matching rule wins" order intact.
pub fn set_rule(rules: &mut Vec<Rule>, action: &str, resource: &str, effect: Option<&str>) {
    rules.retain(|r| !(r.action == action && r.resource == resource));
    if let Some(effect) = effect {
        rules.push(Rule::new(action, resource, effect));
    }
}

/// opencode turns every character other than letters, digits, `_` and `-` into `_`.
pub fn normalize_server_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Permission action pattern that covers every tool of an MCP server.
pub fn mcp_action(server: &str) -> String {
    format!("{}_*", normalize_server_name(server))
}

/// True unless the agent has a matching rule that denies the MCP server.
pub fn agent_can_use_mcp(agent: &Agent, server: &str) -> bool {
    !matches!(
        effective_effect(&agent.permissions, &mcp_action(server), "*").as_deref(),
        Some("deny")
    )
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn global_config_dir() -> PathBuf {
    home_dir().join(".config").join("opencode")
}

/// Split a command line into arguments, honouring single and double quotes.
pub fn split_command(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut has_token = false;
    let mut quote: Option<char> = None;
    let mut escape = false;
    for c in input.chars() {
        if escape {
            cur.push(c);
            escape = false;
            continue;
        }
        match quote {
            Some(q) => {
                if c == '\\' && q == '"' {
                    escape = true;
                } else if c == q {
                    quote = None;
                } else {
                    cur.push(c);
                }
            }
            None => {
                if c == '"' || c == '\'' {
                    quote = Some(c);
                    has_token = true;
                } else if c.is_whitespace() {
                    if has_token {
                        args.push(std::mem::take(&mut cur));
                        has_token = false;
                    }
                } else {
                    cur.push(c);
                    has_token = true;
                }
            }
        }
    }
    if has_token {
        args.push(cur);
    }
    args
}

/// Build a command line from arguments. Arguments with spaces, quotes, backslashes or
/// an empty argument are double-quoted so `split_command` gives the same list back.
pub fn join_command(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            let needs_quotes = a.is_empty()
                || a.chars()
                    .any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '\\');
            if needs_quotes {
                let escaped = a.replace('\\', "\\\\").replace('"', "\\\"");
                format!("\"{escaped}\"")
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parse `KEY=VALUE` lines into a map. Blank lines and `#` comments are skipped.
pub fn parse_kv(input: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in input.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            if !k.is_empty() {
                map.insert(k.to_string(), v.trim().to_string());
            }
        }
    }
    map
}

pub fn format_kv(map: &BTreeMap<String, String>) -> String {
    map.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_last_key_keeps_strict_json() {
        let value = serde_json::json!({"a":[1]});
        let text = merge_jsonc(r#"{"a":[1,2],"b":true}"#, &value).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), value);
    }

    #[test]
    fn preserves_nested_jsonc() {
        let old = "{\r\n  \"z\": { /*nested*/ \"x\": 1, \"list\": [true, // item\r\n 2,], }, \"a\": 4 // end\r\n}";
        let new = serde_json::json!({"z":{"x":3,"list":[true,5]},"a":4});
        assert_eq!(
            merge_jsonc(old, &new).unwrap(),
            old.replace(": 1,", ": 3,").replace(" 2,", " 5,")
        );
        let changed = serde_json::json!({"z":{"list":[false],"added":1}});
        assert!(merge_jsonc(old, &changed).unwrap().contains("// item"));
    }

    #[test]
    fn checks_official_schema() {
        let mut cfg = Config::new();
        cfg.extra.insert("shell".into(), Value::Bool(true));
        assert!(
            cfg.validate(Lang::all()[0])
                .iter()
                .any(|(path, _)| path == "/shell")
        );
    }

    #[test]
    fn strips_comments_and_trailing_commas() {
        let input = r#"{
            // line comment
            "a": "http://example.com/*not a comment*/",
            /* block */
            "b": [1, 2,],
        }"#;
        let clean = strip_jsonc(input);
        let v: Value = serde_json::from_str(&clean).unwrap();
        assert_eq!(v["a"], "http://example.com/*not a comment*/");
        assert_eq!(v["b"][1], 2);
    }

    #[test]
    fn wildcard_matches() {
        assert!(wildcard_match("*", "anything"));
        assert!(wildcard_match("internal-*", "internal-docs"));
        assert!(!wildcard_match("internal-*", "docs"));
        assert!(wildcard_match("git status *", "git status --short"));
        assert!(wildcard_match("git status *", "git status"));
        assert!(wildcard_match("context7_*", "context7_resolve_library_id"));
        assert!(wildcard_match("mcp-atlassian_*", "mcp-atlassian_get"));
        assert!(!wildcard_match("context7_*", "context8_get"));
        assert!(wildcard_match("a?c", "abc"));
    }

    #[test]
    fn last_matching_rule_wins() {
        let rules = vec![
            Rule::new("*", "*", "allow"),
            Rule::new("subagent", "*", "deny"),
            Rule::new("subagent", "reviewer", "allow"),
        ];
        assert_eq!(
            effective_effect(&rules, "subagent", "reviewer").as_deref(),
            Some("allow")
        );
        assert_eq!(
            effective_effect(&rules, "subagent", "explore").as_deref(),
            Some("deny")
        );
        assert_eq!(
            effective_effect(&rules, "read", "file").as_deref(),
            Some("allow")
        );
        assert_eq!(
            effective_effect(&rules, "skill", "x"),
            Some("allow".to_string())
        );
    }

    #[test]
    fn set_rule_replaces_and_appends() {
        let mut rules = vec![
            Rule::new("skill", "git-release", "deny"),
            Rule::new("skill", "*", "allow"),
        ];
        set_rule(&mut rules, "skill", "git-release", Some("allow"));
        assert_eq!(rules.len(), 2);
        assert_eq!(rules.last().unwrap().effect, "allow");
        assert_eq!(
            effective_effect(&rules, "skill", "git-release").as_deref(),
            Some("allow")
        );
        set_rule(&mut rules, "skill", "git-release", None);
        assert_eq!(rules.len(), 1);
        assert_eq!(
            effective_effect(&rules, "skill", "git-release").as_deref(),
            Some("allow")
        );
    }

    #[test]
    fn mcp_permissions_per_agent() {
        let mut agent = Agent::default();
        assert!(agent_can_use_mcp(&agent, "context7"));
        set_rule(
            &mut agent.permissions,
            &mcp_action("context7"),
            "*",
            Some("deny"),
        );
        assert!(!agent_can_use_mcp(&agent, "context7"));
        assert!(agent_can_use_mcp(&agent, "github"));
        // A server with a dot must match its normalized tool names.
        set_rule(
            &mut agent.permissions,
            &mcp_action("my.server"),
            "*",
            Some("deny"),
        );
        assert!(!agent_can_use_mcp(&agent, "my.server"));
        assert_eq!(mcp_action("my.server"), "my_server_*");
    }

    #[test]
    fn config_roundtrip_preserves_unknown_fields() {
        let raw = r#"{
          "$schema": "https://opencode.ai/config.json",
          "theme": "dark",
          "agents": {
            "reviewer": {
              "description": "Reviews changes",
              "mode": "subagent",
              "model": "anthropic/claude-sonnet-5-5#high",
              "permissions": [{ "action": "edit", "resource": "*", "effect": "deny" }],
              "custom_flag": true
            }
          },
          "mcp": {
            "timeout": { "startup": 45000 },
            "servers": {
              "context7": { "type": "remote", "url": "https://mcp.context7.com/mcp", "oauth": false },
              "demo": { "type": "local", "command": ["npx", "-y", "demo"], "environment": { "A": "1" } }
            }
          },
          "skills": ["./team-skills"]
        }"#;
        let cfg: Config = serde_json::from_str(raw).unwrap();
        let back = serde_json::to_value(&cfg).unwrap();
        assert_eq!(back["theme"], "dark");
        assert_eq!(back["agents"]["reviewer"]["custom_flag"], true);
        assert_eq!(
            back["agents"]["reviewer"]["permissions"][0]["action"],
            "edit"
        );
        assert_eq!(back["mcp"]["timeout"]["startup"], 45000);
        assert_eq!(back["mcp"]["servers"]["context7"]["oauth"], false);
        assert_eq!(back["mcp"]["servers"]["demo"]["command"][0], "npx");
        assert_eq!(back["skills"][0], "./team-skills");
    }

    #[test]
    fn migrates_v1_mcp_servers() {
        let raw = r#"{
          "mcp": {
            "darkbot": { "type": "remote", "url": "http://127.0.0.1:9876/mcp", "enabled": true },
            "rea": { "type": "local", "command": ["node", "rea.mjs", "mcp"], "enabled": false },
            "timeout": { "startup": 5000 }
          }
        }"#;
        let mut cfg: Config = serde_json::from_str(raw).unwrap();
        assert!(cfg.mcp.servers.is_empty());
        cfg.migrate_legacy_mcp();
        assert!(cfg.mcp.servers.contains_key("darkbot"));
        assert_eq!(cfg.mcp.servers["rea"].disabled, Some(true));
        assert!(!cfg.mcp.servers["darkbot"].extra.contains_key("enabled"));
        assert_eq!(cfg.mcp.extra["timeout"]["startup"], 5000);
        let back = serde_json::to_value(&cfg).unwrap();
        assert!(back["mcp"].get("darkbot").is_none());
        assert_eq!(
            back["mcp"]["servers"]["darkbot"]["url"],
            "http://127.0.0.1:9876/mcp"
        );
    }

    #[test]
    fn splits_command_with_quotes() {
        assert_eq!(
            split_command("npx -y @playwright/mcp"),
            vec!["npx", "-y", "@playwright/mcp"]
        );
        assert_eq!(
            split_command("tool --flag \"a b\" 'c d'"),
            vec!["tool", "--flag", "a b", "c d"]
        );
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn joins_command_reversibly() {
        let args = vec![
            "C:\\Program Files\\server.exe".to_string(),
            "--flag".to_string(),
            "a \"quoted\" value".to_string(),
            String::new(),
            "it's".to_string(),
            "end\\".to_string(),
        ];
        let line = join_command(&args);
        assert_eq!(split_command(&line), args);
        assert_eq!(
            join_command(&["npx".into(), "-y".into(), "demo".into()]),
            "npx -y demo"
        );
    }

    #[test]
    fn kv_roundtrip() {
        let map = parse_kv("A=1\n# comment\n\nB=Bearer {env:X}=y");
        assert_eq!(map.get("A").map(String::as_str), Some("1"));
        assert_eq!(map.get("B").map(String::as_str), Some("Bearer {env:X}=y"));
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn save_and_load_file() {
        let dir = std::env::temp_dir().join(format!("occ-test-{}", std::process::id()));
        let path = dir.join("opencode.jsonc");
        let mut cfg = Config::new();
        let agent = Agent {
            mode: Some("subagent".into()),
            ..Default::default()
        };
        cfg.agents.insert("reviewer".into(), agent);
        let en = Lang::from_system();
        cfg.save(&path, en).unwrap();
        let loaded = Config::load(&path, en).unwrap();
        assert_eq!(loaded.agents["reviewer"].mode.as_deref(), Some("subagent"));
        assert_eq!(loaded.schema.as_deref(), Some(DEFAULT_SCHEMA));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_preserves_jsonc_comments_of_unchanged_keys() {
        let dir = std::env::temp_dir().join(format!("occ-jsonc-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("opencode.jsonc");
        let raw = r#"{
  // schema comment
  "$schema": "https://opencode.ai/config.json",
  /* agents block */
  "agents": {
    "reviewer": { "mode": "subagent" }
  },
  "theme": "dark", // keep me
  "skills": ["./team"]
}
"#;
        fs::write(&path, raw).unwrap();
        let en = Lang::all()[0];
        let mut cfg = Config::load(&path, en).unwrap();
        cfg.agents.get_mut("reviewer").unwrap().description = Some("New".into());
        cfg.save(&path, en).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("// schema comment"), "{saved}");
        assert!(saved.contains("/* agents block */"), "{saved}");
        assert!(saved.contains("// keep me"), "{saved}");
        let reloaded = Config::load(&path, en).unwrap();
        assert_eq!(
            reloaded.agents["reviewer"].description.as_deref(),
            Some("New")
        );
        assert_eq!(reloaded.extra["theme"], "dark");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_creates_a_backup_before_overwriting() {
        let dir = std::env::temp_dir().join(format!("occ-backup-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("opencode.json");
        let en = Lang::all()[0];
        let mut cfg = Config::new();
        cfg.save(&path, en).unwrap();
        cfg.default_agent = Some("build".into());
        cfg.save(&path, en).unwrap();
        let backups = crate::fsutil::list_backups(&path);
        assert!(!backups.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn validates_fields() {
        let en = Lang::all()[0];
        let mut cfg = Config::new();
        cfg.agents.insert(
            "bad".into(),
            Agent {
                mode: Some("weird".into()),
                permissions: vec![Rule::new("shell", "*", "maybe")],
                ..Default::default()
            },
        );
        cfg.mcp.servers.insert("local".into(), McpServer::default());
        cfg.mcp.servers.insert(
            "remote".into(),
            McpServer {
                kind: "remote".into(),
                url: Some("ftp://x".into()),
                ..Default::default()
            },
        );
        cfg.default_agent = Some("missing".into());
        let issues = cfg.validate(en);
        let paths: Vec<&str> = issues.iter().map(|(p, _)| p.as_str()).collect();
        assert!(paths.contains(&"agents.bad.mode"));
        assert!(paths.contains(&"agents.bad.permissions[0]"));
        assert!(paths.contains(&"mcp.servers.local.command"));
        assert!(paths.contains(&"mcp.servers.remote.url"));
        assert!(paths.contains(&"default_agent"));
        assert!(Config::new().validate(en).is_empty());
    }

    #[test]
    fn diff_shows_added_and_removed_lines() {
        let d = diff_lines("a\nb\n", "a\nc\n");
        assert!(d.contains("- b"));
        assert!(d.contains("+ c"));
        assert!(d.contains("  a"));
    }
}
