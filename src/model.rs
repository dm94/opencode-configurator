use crate::i18n::{f, Lang};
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
    pub fn new(action: impl Into<String>, resource: impl Into<String>, effect: impl Into<String>) -> Self {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
        let raw = fs::read_to_string(path)
            .map_err(|e| f(lang, "err.read", &[&path.display().to_string(), &e.to_string()]))?;
        let clean = strip_jsonc(&raw);
        if clean.trim().is_empty() {
            return Ok(Config::new());
        }
        let mut cfg: Config = serde_json::from_str(&clean)
            .map_err(|e| f(lang, "err.json", &[&path.display().to_string(), &e.to_string()]))?;
        cfg.migrate_legacy_mcp();
        Ok(cfg)
    }

    /// Move V1 servers (`mcp.<name>`) into `mcp.servers` and map `enabled` to `disabled`.
    pub fn migrate_legacy_mcp(&mut self) {
        let keys: Vec<String> = self.mcp.extra.keys().cloned().collect();
        for key in keys {
            let Some(v) = self.mcp.extra.get(&key) else { continue };
            let is_server = v
                .as_object()
                .is_some_and(|o| matches!(o.get("type").and_then(Value::as_str), Some("local" | "remote")));
            if !is_server {
                continue;
            }
            let Ok(mut srv) = serde_json::from_value::<McpServer>(v.clone()) else { continue };
            if let Some(enabled) = srv.extra.remove("enabled") {
                if enabled == Value::Bool(false) && srv.disabled.is_none() {
                    srv.disabled = Some(true);
                }
            }
            self.mcp.extra.remove(&key);
            self.mcp.servers.entry(key).or_insert(srv);
        }
    }

    pub fn save(&self, path: &Path, lang: Lang) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| f(lang, "err.create_dir", &[&parent.display().to_string(), &e.to_string()]))?;
            }
        }
        let mut text = serde_json::to_string_pretty(self)
            .map_err(|e| f(lang, "err.serialize", &[&e.to_string()]))?;
        text.push('\n');
        fs::write(path, text)
            .map_err(|e| f(lang, "err.write", &[&path.display().to_string(), &e.to_string()]))
    }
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
        if c == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Whole-value wildcard match: `*` = any run of characters, `?` = one character.
pub fn wildcard_match(pattern: &str, value: &str) -> bool {
    // opencode: a shell pattern ending in " *" also matches the bare command.
    if let Some(prefix) = pattern.strip_suffix(" *") {
        if value == prefix {
            return true;
        }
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
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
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
                || a.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '\\');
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
    map.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(effective_effect(&rules, "subagent", "reviewer").as_deref(), Some("allow"));
        assert_eq!(effective_effect(&rules, "subagent", "explore").as_deref(), Some("deny"));
        assert_eq!(effective_effect(&rules, "read", "file").as_deref(), Some("allow"));
        assert_eq!(effective_effect(&rules, "skill", "x"), Some("allow".to_string()));
    }

    #[test]
    fn set_rule_replaces_and_appends() {
        let mut rules = vec![Rule::new("skill", "git-release", "deny"), Rule::new("skill", "*", "allow")];
        set_rule(&mut rules, "skill", "git-release", Some("allow"));
        assert_eq!(rules.len(), 2);
        assert_eq!(rules.last().unwrap().effect, "allow");
        assert_eq!(effective_effect(&rules, "skill", "git-release").as_deref(), Some("allow"));
        set_rule(&mut rules, "skill", "git-release", None);
        assert_eq!(rules.len(), 1);
        assert_eq!(effective_effect(&rules, "skill", "git-release").as_deref(), Some("allow"));
    }

    #[test]
    fn mcp_permissions_per_agent() {
        let mut agent = Agent::default();
        assert!(agent_can_use_mcp(&agent, "context7"));
        set_rule(&mut agent.permissions, &mcp_action("context7"), "*", Some("deny"));
        assert!(!agent_can_use_mcp(&agent, "context7"));
        assert!(agent_can_use_mcp(&agent, "github"));
        // A server with a dot must match its normalized tool names.
        set_rule(&mut agent.permissions, &mcp_action("my.server"), "*", Some("deny"));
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
        assert_eq!(back["agents"]["reviewer"]["permissions"][0]["action"], "edit");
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
        assert_eq!(back["mcp"]["servers"]["darkbot"]["url"], "http://127.0.0.1:9876/mcp");
    }

    #[test]
    fn splits_command_with_quotes() {
        assert_eq!(split_command("npx -y @playwright/mcp"), vec!["npx", "-y", "@playwright/mcp"]);
        assert_eq!(split_command("tool --flag \"a b\" 'c d'"), vec!["tool", "--flag", "a b", "c d"]);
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
        assert_eq!(join_command(&["npx".into(), "-y".into(), "demo".into()]), "npx -y demo");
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
        let mut agent = Agent::default();
        agent.mode = Some("subagent".into());
        cfg.agents.insert("reviewer".into(), agent);
        let en = Lang::from_system();
        cfg.save(&path, en).unwrap();
        let loaded = Config::load(&path, en).unwrap();
        assert_eq!(loaded.agents["reviewer"].mode.as_deref(), Some("subagent"));
        assert_eq!(loaded.schema.as_deref(), Some(DEFAULT_SCHEMA));
        let _ = fs::remove_dir_all(&dir);
    }
}
