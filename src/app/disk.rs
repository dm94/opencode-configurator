use crate::agents;
use crate::i18n::{f, Lang};
use crate::model::{self, Agent, Config};
use crate::skills::{self, SkillDoc};
use std::fs;
use std::path::{Path, PathBuf};

use super::{AgentEntry, AgentKey, App, StatusKind};

/// Disk operations and the helpers that load data from disk into the editing state.
impl App {
    pub(super) fn snapshot(config: &Config) -> String {
        serde_json::to_string(config).unwrap_or_default()
    }

    pub(super) fn is_dirty(&self) -> bool {
        Self::config_changed(&self.config, &self.saved_json)
    }

    pub(super) fn skill_snapshot(doc: &SkillDoc, autoinvoke: bool) -> String {
        format!(
            "{:?}\u{1}{:?}\u{1}{:?}\u{1}{autoinvoke}",
            doc.name, doc.description, doc.body
        )
    }

    /// True when the skill editor has changes that were not written to disk.
    pub(super) fn skill_dirty(&self) -> bool {
        let (Some(_), Some(saved)) = (&self.skill_edit.loaded, &self.skill_edit.saved) else {
            return false;
        };
        Self::skill_snapshot(&self.skill_edit.doc, self.skill_edit.autoinvoke) != *saved
    }

    /// True when the config or the skill editor has unsaved changes.
    pub(super) fn has_unsaved(&self) -> bool {
        self.is_dirty() || self.skill_dirty()
    }

    /// Drop pending edits without writing them to disk.
    pub(super) fn discard_changes(&mut self) {
        self.saved_json = Self::snapshot(&self.config);
        self.skill_edit.saved = Some(Self::skill_snapshot(
            &self.skill_edit.doc,
            self.skill_edit.autoinvoke,
        ));
    }

    pub(super) fn config_changed(config: &Config, saved_json: &str) -> bool {
        Self::snapshot(config) != saved_json
    }

    pub(super) fn load_config(path: &Path, lang: Lang) -> (Config, String, StatusKind) {
        match Config::load(path, lang) {
            Ok(c) => (
                c,
                f(lang, "status.loaded", &[&path.display().to_string()]),
                StatusKind::Ok,
            ),
            Err(e) => (Config::new(), e, StatusKind::Err),
        }
    }

    pub(super) fn load_path(&mut self, path: PathBuf) {
        match Config::load(&path, self.lang) {
            Ok(config) => {
                self.saved_json = Self::snapshot(&config);
                self.config = config;
                self.loaded_path = Some(path.clone());
                self.path_input = path.to_string_lossy().to_string();
                self.status = f(self.lang, "status.loaded", &[&path.display().to_string()]);
                self.status_kind = StatusKind::Ok;
                self.pending_delete = None;
                self.agent_edit.selected = None;
                self.mcp_edit.selected = None;
                self.mcp_edit.loaded = None;
                self.skill_edit.selected = None;
                self.skill_edit.loaded = None;
                self.skill_edit.saved = None;
                self.refresh_agents();
                self.refresh_skills();
            }
            Err(e) => {
                // Keep the previous config and loaded path. The failed file is never written to.
                self.set_status(StatusKind::Err, e);
            }
        }
    }

    pub(super) fn save_current(&mut self) -> bool {
        let lang = self.lang;
        let Some(p) = self.loaded_path.clone() else {
            self.set_status(StatusKind::Err, crate::i18n::t(lang, "status.save_blocked"));
            return false;
        };
        match self.config.save(&p, lang) {
            Ok(()) => {
                self.saved_json = Self::snapshot(&self.config);
                self.set_status(
                    StatusKind::Ok,
                    f(lang, "status.saved", &[&p.display().to_string()]),
                );
                true
            }
            Err(e) => {
                self.set_status(StatusKind::Err, e);
                false
            }
        }
    }

    /// Write the edited skill to disk. Returns false and keeps the editor open on error.
    pub(super) fn save_current_skill(&mut self) -> bool {
        let lang = self.lang;
        let Some(path) = self.skill_edit.loaded.clone() else {
            return true;
        };
        match write_skill_file(&path, &self.skill_edit.doc, self.skill_edit.autoinvoke, lang) {
            Ok(()) => {
                self.skill_edit.saved = Some(Self::skill_snapshot(
                    &self.skill_edit.doc,
                    self.skill_edit.autoinvoke,
                ));
                self.set_status(
                    StatusKind::Ok,
                    f(lang, "skills.saved", &[&path.display().to_string()]),
                );
                true
            }
            Err(e) => {
                self.set_status(StatusKind::Err, e);
                false
            }
        }
    }

    /// Create a new skill in the project and select it.
    pub(super) fn create_skill_now(&mut self, id: &str) {
        let lang = self.lang;
        let id = id.trim().to_string();
        let doc = SkillDoc {
            name: id.clone(),
            description: String::new(),
            body: String::new(),
        };
        match skills::create_skill(&self.base_dir, &id, &doc, true, lang) {
            Ok(path) => {
                self.set_status(
                    StatusKind::Ok,
                    f(lang, "skills.created", &[&path.display().to_string()]),
                );
                self.skill_edit.new_id.clear();
                self.skill_edit.selected = Some(id);
                self.skill_edit.loaded = None;
                self.skill_edit.saved = None;
                self.refresh_skills();
            }
            Err(e) => self.set_status(StatusKind::Err, e),
        }
    }

    /// Save the config and the skill editor when they have pending edits.
    pub(super) fn save_all(&mut self) -> bool {
        let mut ok = true;
        if self.is_dirty() {
            ok = self.save_current();
        }
        if ok && self.skill_dirty() {
            ok = self.save_current_skill();
        }
        ok
    }

    pub(super) fn refresh_agents(&mut self) {
        self.agent_edit.files =
            agents::discover_agent_files(&self.base_dir, &model::global_config_dir());
        if let Some(AgentKey::File(p)) = &self.agent_edit.selected {
            if !self.agent_edit.files.iter().any(|f| &f.path == p) {
                self.agent_edit.selected = None;
            }
        }
        if let Some(AgentKey::Config(id)) = &self.agent_edit.selected {
            if !self.config.agents.contains_key(id) {
                self.agent_edit.selected = None;
            }
        }
    }

    pub(super) fn agent_entries(&self) -> Vec<AgentEntry> {
        let mut out = Vec::new();
        for (id, a) in &self.config.agents {
            out.push(AgentEntry {
                key: AgentKey::Config(id.clone()),
                label: id.clone(),
                id: id.clone(),
                agent: a.clone(),
            });
        }
        for f in &self.agent_edit.files {
            let label = if self.config.agents.contains_key(&f.id) {
                format!("{} (md)", f.id)
            } else {
                f.id.clone()
            };
            out.push(AgentEntry {
                key: AgentKey::File(f.path.clone()),
                label,
                id: f.id.clone(),
                agent: f.agent.clone(),
            });
        }
        out
    }

    pub(super) fn find_agent(&self, key: &AgentKey) -> Option<Agent> {
        match key {
            AgentKey::Config(id) => self.config.agents.get(id).cloned(),
            AgentKey::File(p) => self
                .agent_edit
                .files
                .iter()
                .find(|f| &f.path == p)
                .map(|f| f.agent.clone()),
        }
    }

    pub(super) fn commit_agent(&mut self, key: &AgentKey, agent: Agent) {
        let lang = self.lang;
        match key {
            AgentKey::Config(id) => {
                if self.config.agents.contains_key(id) {
                    self.config.agents.insert(id.clone(), agent);
                }
            }
            AgentKey::File(path) => {
                let Some(mut candidate) = self
                    .agent_edit
                    .files
                    .iter()
                    .find(|f| &f.path == path)
                    .cloned()
                else {
                    return;
                };
                candidate.agent = agent;
                match agents::write_agent_file(&candidate, lang) {
                    Ok(written) => {
                        let rendered = agents::render_agent_md(&candidate);
                        if let Some(file) = self
                            .agent_edit
                            .files
                            .iter_mut()
                            .find(|f| &f.path == path)
                        {
                            file.agent = candidate.agent;
                            file.set_raw(rendered);
                        }
                        if written {
                            let msg = f(lang, "status.saved", &[&path.display().to_string()]);
                            self.set_status(StatusKind::Ok, msg);
                        }
                    }
                    Err(e) => self.set_status(StatusKind::Err, e),
                }
            }
        }
    }

    pub(super) fn refresh_skills(&mut self) {
        self.skill_edit.list = skills::discover_skills(
            &self.base_dir,
            &model::global_config_dir(),
            &self.config.skills,
        );
        if let Some(sel) = &self.skill_edit.selected {
            if !self.skill_edit.list.iter().any(|s| &s.id == sel) {
                self.skill_edit.selected = None;
                self.skill_edit.loaded = None;
            }
        }
    }
}

/// Write a skill file to disk.
pub(super) fn write_skill_file(
    path: &Path,
    doc: &SkillDoc,
    autoinvoke: bool,
    lang: Lang,
) -> Result<(), String> {
    let text = skills::render_skill(doc, autoinvoke);
    fs::write(path, text)
        .map_err(|e| f(lang, "skills.save_err", &[&e.to_string()]))
}

/// Remove a Markdown agent file from disk.
pub(super) fn delete_agent_file(path: &Path, lang: Lang) -> Result<(), String> {
    fs::remove_file(path).map_err(|e| {
        f(
            lang,
            "err.write",
            &[&path.display().to_string(), &e.to_string()],
        )
    })
}
