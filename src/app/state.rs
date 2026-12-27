use crate::agents::AgentFile;
use crate::skills::{SkillDoc, SkillInfo};
use std::path::PathBuf;

use super::AgentKey;

/// Editing state of the Agents and Subagents tabs.
pub(super) struct AgentsState {
    pub(super) files: Vec<AgentFile>,
    pub(super) selected: Option<AgentKey>,
    pub(super) new_agent: String,
    pub(super) new_rule_action: String,
    pub(super) new_rule_resource: String,
    pub(super) new_rule_effect: String,
}

/// Editing buffers of the MCPs tab.
pub(super) struct McpState {
    pub(super) selected: Option<String>,
    pub(super) new_mcp: String,
    pub(super) command_text: String,
    /// Command line the text field was loaded with. The command array is only replaced
    /// when the user changes this text.
    pub(super) command_loaded: String,
    pub(super) env_text: String,
    pub(super) headers_text: String,
    pub(super) oauth_enabled: bool,
    pub(super) loaded: Option<String>,
}

/// Editing state of the Skills tab.
pub(super) struct SkillsState {
    pub(super) list: Vec<SkillInfo>,
    pub(super) selected: Option<String>,
    pub(super) doc: SkillDoc,
    pub(super) autoinvoke: bool,
    pub(super) loaded: Option<PathBuf>,
    /// Editor values when the skill was loaded or saved.
    pub(super) saved: Option<(SkillDoc, bool)>,
    /// Exact file text when the skill was loaded or saved, to detect external changes.
    pub(super) disk_raw: Option<String>,
    pub(super) new_id: String,
    pub(super) new_source: String,
}
