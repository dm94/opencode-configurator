use crate::agents;
use crate::fsutil;
use crate::i18n::{Lang, f};
use crate::model::{self, Agent, Config};
use crate::skills::{self, SkillDoc};
use std::fs;
use std::path::{Path, PathBuf};

use super::{AgentEntry, AgentKey, App, Conflict, ConflictKind, StatusKind};

/// Disk operations and the helpers that load data from disk into the editing state.
impl App {
    pub(super) fn is_dirty(&self) -> bool {
        self.config != self.saved_config
    }

    /// True when the skill editor has changes that were not written to disk.
    pub(super) fn skill_dirty(&self) -> bool {
        let (Some(_), Some((doc, autoinvoke))) = (&self.skill_edit.loaded, &self.skill_edit.saved)
        else {
            return false;
        };
        self.skill_edit.doc != *doc || self.skill_edit.autoinvoke != *autoinvoke
    }

    /// True when the config or the skill editor has unsaved changes.
    pub(super) fn has_unsaved(&self) -> bool {
        self.is_dirty() || self.skill_dirty()
    }

    /// Drop pending edits without writing them to disk.
    pub(super) fn discard_changes(&mut self) {
        self.saved_config = self.config.clone();
        self.skill_edit.saved = Some((self.skill_edit.doc.clone(), self.skill_edit.autoinvoke));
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

    pub(super) fn load_path(&mut self, path: PathBuf, keep_skill: bool) {
        match Config::load(&path, self.lang) {
            Ok(config) => {
                self.saved_config = config.clone();
                self.config = config;
                self.loaded_path = Some(path.clone());
                self.path_input = path.to_string_lossy().to_string();
                self.status = f(self.lang, "status.loaded", &[&path.display().to_string()]);
                self.status_kind = StatusKind::Ok;
                self.pending_delete = None;
                self.agent_edit.selected = None;
                self.mcp_edit.selected = None;
                self.mcp_edit.loaded = None;
                if !keep_skill {
                    self.skill_edit.selected = None;
                    self.skill_edit.loaded = None;
                    self.skill_edit.saved = None;
                    self.skill_edit.disk_raw = None;
                }
                self.refresh_agents();
                if !keep_skill {
                    self.refresh_skills();
                }
            }
            Err(e) => {
                // Keep the previous config and loaded path. The failed file is never written to.
                self.set_status(StatusKind::Err, e);
            }
        }
    }

    /// Ask before writing: shows the differences between disk and the new content.
    pub(super) fn request_save(&mut self, skill_only: bool, after: Option<super::PendingChange>) {
        self.skill_only = skill_only;
        self.after_save = after;
        if !skill_only && self.is_dirty() && self.loaded_path.is_none() {
            self.set_status(
                StatusKind::Err,
                crate::i18n::t(self.lang, "status.save_blocked"),
            );
            return;
        }
        if !self.has_unsaved() {
            return;
        }
        let mut diff = String::new();
        if !skill_only
            && self.is_dirty()
            && let Some(p) = &self.loaded_path
        {
            let old = fs::read_to_string(p).unwrap_or_default();
            let new = self.config.render(self.lang).unwrap_or_default();
            diff.push_str(&format!("{}\n", p.display()));
            if old != new {
                diff.push_str(&model::diff_lines(&old, &new));
            }
        }
        if self.skill_dirty()
            && let Some(p) = &self.skill_edit.loaded
        {
            let old = fs::read_to_string(p).unwrap_or_default();
            let new = skills::render_skill(&self.skill_edit.doc, self.skill_edit.autoinvoke);
            diff.push_str(&format!("{}\n", p.display()));
            if old != new {
                diff.push_str(&model::diff_lines(&old, &new));
            }
        }
        if diff.trim().is_empty() {
            return;
        }
        self.save_preview = Some(diff);
    }

    fn check_disk(&mut self, path: &Path, kind: ConflictKind, approval: Option<&Conflict>) -> bool {
        let current = match fs::read_to_string(path) {
            Ok(raw) => Some(raw),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                self.set_status(
                    StatusKind::Err,
                    f(
                        self.lang,
                        "err.read",
                        &[&path.display().to_string(), &e.to_string()],
                    ),
                );
                return false;
            }
        };
        let expected = match kind {
            ConflictKind::Config => &self.config.disk_raw,
            ConflictKind::Skill => &self.skill_edit.disk_raw,
        };
        if expected == &current
            || approval.is_some_and(|a| a.kind == kind && a.disk == current && a.path == path)
        {
            return true;
        }
        let editor = match kind {
            ConflictKind::Config => self.config.render(self.lang).unwrap_or_default(),
            ConflictKind::Skill => {
                skills::render_skill(&self.skill_edit.doc, self.skill_edit.autoinvoke)
            }
        };
        self.conflict = Some(Conflict {
            path: path.to_owned(),
            kind,
            disk: current,
            editor,
        });
        false
    }

    fn save_current(&mut self, approval: Option<&Conflict>) -> bool {
        let lang = self.lang;
        let Some(p) = self.loaded_path.clone() else {
            return false;
        };
        if !self.check_disk(&p, ConflictKind::Config, approval) {
            return false;
        }
        match self.config.save(&p, lang) {
            Ok(()) => {
                self.saved_config = self.config.clone();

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
    pub(super) fn save_current_skill(&mut self, approval: Option<&Conflict>) -> bool {
        let lang = self.lang;
        let Some(path) = self.skill_edit.loaded.clone() else {
            return true;
        };
        if !self.check_disk(&path, ConflictKind::Skill, approval) {
            return false;
        }
        let text = skills::render_skill(&self.skill_edit.doc, self.skill_edit.autoinvoke);
        match write_skill_file(&path, &text, lang) {
            Ok(()) => {
                self.skill_edit.saved =
                    Some((self.skill_edit.doc.clone(), self.skill_edit.autoinvoke));
                self.skill_edit.disk_raw = Some(text);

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

    /// Reload the edited skill from disk, discarding the editor values.
    pub(super) fn reload_current_skill(&mut self) {
        let lang = self.lang;
        let Some(path) = self.skill_edit.loaded.clone() else {
            return;
        };
        match skills::read_skill_raw(&path, lang) {
            Ok((doc, autoinvoke, raw)) => {
                self.skill_edit.doc = doc.clone();
                self.skill_edit.autoinvoke = autoinvoke;
                self.skill_edit.saved = Some((doc, autoinvoke));
                self.skill_edit.disk_raw = Some(raw);
            }
            Err(e) => self.set_status(StatusKind::Err, e),
        }
    }

    pub(super) fn preview_restore(&mut self, text: String) {
        let Some(p) = &self.loaded_path else { return };
        let current = match fs::read_to_string(p) {
            Ok(raw) => Some(raw),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                self.set_status(
                    StatusKind::Err,
                    f(
                        self.lang,
                        "err.read",
                        &[&p.display().to_string(), &e.to_string()],
                    ),
                );
                return;
            }
        };
        self.save_preview = Some(format!(
            "{}\n{}",
            p.display(),
            model::diff_lines(current.as_deref().unwrap_or_default(), &text)
        ));
        self.restore_preview = Some((current, text));
    }

    pub(super) fn restore_loaded_backup(&mut self, expected: Option<String>, text: String) {
        let Some(p) = self.loaded_path.clone() else {
            return;
        };
        if fs::read_to_string(&p).ok() != expected {
            self.preview_restore(text);
            return;
        }
        match fsutil::restore_backup(&text, &p, self.lang) {
            Ok(()) => {
                self.conflict = None;
                self.save_preview = None;
                self.load_path(p.clone(), false);
                if self.status_kind == StatusKind::Err {
                    return;
                }
                self.set_status(
                    StatusKind::Ok,
                    f(self.lang, "top.restored", &[&p.display().to_string()]),
                );
            }
            Err(e) => self.set_status(StatusKind::Err, e),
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
                self.skill_edit.disk_raw = None;
                self.refresh_skills();
            }
            Err(e) => self.set_status(StatusKind::Err, e),
        }
    }

    /// Save the config and the skill editor when they have pending edits.
    pub(super) fn save_all(&mut self, approval: Option<&Conflict>) -> bool {
        let mut ok = true;
        if !self.skill_only && self.is_dirty() {
            ok = self.save_current(approval);
        }
        if ok && self.skill_dirty() {
            ok = self.save_current_skill(approval);
        }
        ok
    }

    pub(super) fn refresh_agents(&mut self) {
        self.agent_edit.files =
            agents::discover_agent_files(&self.base_dir, &model::global_config_dir());
        if let Some(AgentKey::File(p)) = &self.agent_edit.selected
            && !self.agent_edit.files.iter().any(|f| &f.path == p)
        {
            self.agent_edit.selected = None;
        }
        if let Some(AgentKey::Config(id)) = &self.agent_edit.selected
            && !self.config.agents.contains_key(id)
        {
            self.agent_edit.selected = None;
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
                        if let Some(file) =
                            self.agent_edit.files.iter_mut().find(|f| &f.path == path)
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
        if let Some(sel) = &self.skill_edit.selected
            && !self.skill_edit.list.iter().any(|s| &s.id == sel)
        {
            self.skill_edit.selected = None;
            self.skill_edit.loaded = None;
        }
    }
}

/// Write a skill file to disk atomically, keeping a backup.
pub(super) fn write_skill_file(path: &Path, text: &str, lang: Lang) -> Result<(), String> {
    fsutil::backup_file(path, lang)?;
    fsutil::atomic_write(path, text, lang)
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
