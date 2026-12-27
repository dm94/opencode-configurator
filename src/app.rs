use crate::agents::{self, AgentFile};
use crate::i18n::{f, t, Lang};
use crate::model::{self, Agent, Config, McpServer, Rule};
use crate::skills::{self, SkillDoc, SkillInfo};
use eframe::egui;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq, Eq)]
enum AgentKey {
    Config(String),
    File(PathBuf),
}

struct AgentEntry {
    key: AgentKey,
    label: String,
    id: String,
    agent: Agent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Agents,
    Mcps,
    Skills,
    Subagents,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusKind {
    Info,
    Ok,
    Err,
}

const BUILTINS: [(&str, &str); 4] = [
    ("build", "primary"),
    ("plan", "primary"),
    ("general", "subagent"),
    ("explore", "subagent"),
];

/// Built-in opencode v2 permission actions. Plugins and MCP servers can add more.
const RULE_ACTIONS: [&str; 15] = [
    "read",
    "edit",
    "glob",
    "grep",
    "shell",
    "subagent",
    "skill",
    "question",
    "webfetch",
    "websearch",
    "external_directory",
    "generate_image",
    "execute",
    "opencode_list_mcp_resources",
    "opencode_read_mcp_resource",
];

const OK_COLOR: egui::Color32 = egui::Color32::from_rgb(120, 200, 135);
const WARN_COLOR: egui::Color32 = egui::Color32::from_rgb(240, 190, 90);
const ERR_COLOR: egui::Color32 = egui::Color32::from_rgb(240, 120, 110);

pub struct App {
    base_dir: PathBuf,
    // Path typed in the advanced form field.
    path_input: String,
    // Path of the config that was actually loaded or created. `None` when the last load failed.
    loaded_path: Option<PathBuf>,
    config: Config,
    saved_json: String,
    status: String,
    status_kind: StatusKind,
    tab: Tab,
    lang: Lang,
    // Confirmation of a delete action, keyed by "agent:<id>", "file:<path>" or "mcp:<name>"
    pending_delete: Option<String>,
    // Agents
    agent_files: Vec<AgentFile>,
    selected_agent: Option<AgentKey>,
    new_agent: String,
    new_rule_action: String,
    new_rule_resource: String,
    new_rule_effect: String,
    // MCPs
    selected_mcp: Option<String>,
    new_mcp: String,
    command_text: String,
    // Command line the text field was loaded with. The command array is only replaced
    // when the user changes this text.
    command_loaded: String,
    env_text: String,
    headers_text: String,
    oauth_enabled: bool,
    mcp_loaded: Option<String>,
    // Skills
    skills: Vec<SkillInfo>,
    selected_skill: Option<String>,
    skill_doc: SkillDoc,
    skill_autoinvoke: bool,
    skill_loaded: Option<PathBuf>,
    new_skill_id: String,
    new_source: String,
}

fn mode_label(lang: Lang, mode: &str) -> String {
    match mode {
        "primary" => t(lang, "agents.mode.primary").to_string(),
        "subagent" => t(lang, "agents.mode.subagent").to_string(),
        "all" => t(lang, "agents.mode.all").to_string(),
        other => other.to_string(),
    }
}

fn mcp_kind_label(lang: Lang, kind: &str) -> String {
    match kind {
        "remote" => t(lang, "mcp.kind.remote").to_string(),
        "local" => t(lang, "mcp.kind.local").to_string(),
        other => other.to_string(),
    }
}

fn rule_action_label(lang: Lang, action: &str) -> String {
    match action {
        "" => t(lang, "agents.rule_action_pick").to_string(),
        "*" => t(lang, "agents.rule_action_any").to_string(),
        other => other.to_string(),
    }
}

/// Options of the action dropdown: wildcard, built-in actions, then one per MCP server.
fn rule_action_options(servers: &[String]) -> Vec<String> {
    let mut actions: Vec<String> = vec!["*".to_string()];
    for act in RULE_ACTIONS {
        actions.push(act.to_string());
    }
    for srv in servers {
        let act = model::mcp_action(srv);
        if !actions.contains(&act) {
            actions.push(act);
        }
    }
    actions
}

/// Build a rule from the inputs of the "Add rule" row.
/// The action must be one of the dropdown options and the resource cannot be empty.
fn build_new_rule(
    action: &str,
    resource: &str,
    effect: &str,
    options: &[String],
) -> Result<Rule, ()> {
    let action = action.trim();
    let resource = resource.trim();
    if action.is_empty() || resource.is_empty() || !options.iter().any(|o| o == action) {
        return Err(());
    }
    Ok(Rule::new(action, resource, effect))
}

fn effect_combo(ui: &mut egui::Ui, id: &str, value: &mut Option<String>, lang: Lang) -> bool {
    let before = value.clone();
    let label = match value.as_deref() {
        None => t(lang, "opt.inherit"),
        Some("allow") => t(lang, "opt.allow"),
        Some("ask") => t(lang, "opt.ask"),
        Some("deny") => t(lang, "opt.deny"),
        Some(other) => other,
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(118.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, t(lang, "opt.inherit"));
            ui.selectable_value(value, Some("allow".to_string()), t(lang, "opt.allow"));
            ui.selectable_value(value, Some("ask".to_string()), t(lang, "opt.ask"));
            ui.selectable_value(value, Some("deny".to_string()), t(lang, "opt.deny"));
        });
    *value != before
}

fn opt_bool_combo(ui: &mut egui::Ui, id: &str, value: &mut Option<bool>, lang: Lang) {
    let label = match value {
        None => t(lang, "opt.default"),
        Some(true) => t(lang, "opt.yes"),
        Some(false) => t(lang, "opt.no"),
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(118.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, t(lang, "opt.default"));
            ui.selectable_value(value, Some(true), t(lang, "opt.yes"));
            ui.selectable_value(value, Some(false), t(lang, "opt.no"));
        });
}

fn opt_str_combo(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut Option<String>,
    options: &[&str],
    lang: Lang,
) {
    let label = value
        .clone()
        .unwrap_or_else(|| t(lang, "opt.default").to_string());
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(118.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, t(lang, "opt.default"));
            for o in options {
                ui.selectable_value(value, Some(o.to_string()), *o);
            }
        });
}

fn opt_text(ui: &mut egui::Ui, value: &mut Option<String>, hint: &str, width: f32) -> bool {
    let mut s = value.clone().unwrap_or_default();
    let resp = ui.add(egui::TextEdit::singleline(&mut s).hint_text(hint).desired_width(width));
    if resp.changed() {
        *value = if s.trim().is_empty() { None } else { Some(s) };
        true
    } else {
        false
    }
}

fn opt_multiline(ui: &mut egui::Ui, value: &mut Option<String>, rows: usize, hint: &str) {
    let mut s = value.clone().unwrap_or_default();
    let resp = ui.add(
        egui::TextEdit::multiline(&mut s)
            .hint_text(hint)
            .desired_rows(rows)
            .desired_width(f32::INFINITY),
    );
    if resp.changed() {
        *value = if s.is_empty() { None } else { Some(s) };
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        cc.egui_ctx.set_style(style);

        let lang = Lang::from_system();
        let base_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let (path, config, status, status_kind, loaded_path) = if base_dir.join("opencode.jsonc").exists() {
            let p = base_dir.join("opencode.jsonc");
            let (c, s, k) = Self::load_config(&p, lang);
            let loaded = if k == StatusKind::Ok { Some(p.clone()) } else { None };
            (p, c, s, k, loaded)
        } else if base_dir.join("opencode.json").exists() {
            let p = base_dir.join("opencode.json");
            let (c, s, k) = Self::load_config(&p, lang);
            let loaded = if k == StatusKind::Ok { Some(p.clone()) } else { None };
            (p, c, s, k, loaded)
        } else {
            let p = base_dir.join("opencode.jsonc");
            (
                p.clone(),
                Config::new(),
                t(lang, "status.no_file").to_string(),
                StatusKind::Info,
                Some(p),
            )
        };
        let saved_json = Self::snapshot(&config);
        let mut app = App {
            base_dir,
            path_input: path.to_string_lossy().to_string(),
            loaded_path,
            config,
            saved_json,
            status,
            status_kind,
            tab: Tab::Agents,
            lang,
            pending_delete: None,
            agent_files: Vec::new(),
            selected_agent: None,
            new_agent: String::new(),
            new_rule_action: String::new(),
            new_rule_resource: "*".into(),
            new_rule_effect: "allow".into(),
            selected_mcp: None,
            new_mcp: String::new(),
            command_text: String::new(),
            command_loaded: String::new(),
            env_text: String::new(),
            headers_text: String::new(),
            oauth_enabled: true,
            mcp_loaded: None,
            skills: Vec::new(),
            selected_skill: None,
            skill_doc: SkillDoc::default(),
            skill_autoinvoke: true,
            skill_loaded: None,
            new_skill_id: String::new(),
            new_source: String::new(),
        };
        app.refresh_agents();
        app.refresh_skills();
        app
    }

    fn snapshot(config: &Config) -> String {
        serde_json::to_string(config).unwrap_or_default()
    }

    fn is_dirty(&self) -> bool {
        Self::config_changed(&self.config, &self.saved_json)
    }

    fn config_changed(config: &Config, saved_json: &str) -> bool {
        Self::snapshot(config) != saved_json
    }

    fn set_status(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status = text.into();
        self.status_kind = kind;
    }

    fn load_config(path: &Path, lang: Lang) -> (Config, String, StatusKind) {
        match Config::load(path, lang) {
            Ok(c) => (
                c,
                f(lang, "status.loaded", &[&path.display().to_string()]),
                StatusKind::Ok,
            ),
            Err(e) => (Config::new(), e, StatusKind::Err),
        }
    }

    fn load_path(&mut self, path: PathBuf) {
        match Config::load(&path, self.lang) {
            Ok(config) => {
                self.saved_json = Self::snapshot(&config);
                self.config = config;
                self.loaded_path = Some(path.clone());
                self.path_input = path.to_string_lossy().to_string();
                self.status = f(self.lang, "status.loaded", &[&path.display().to_string()]);
                self.status_kind = StatusKind::Ok;
                self.pending_delete = None;
                self.selected_agent = None;
                self.selected_mcp = None;
                self.mcp_loaded = None;
                self.selected_skill = None;
                self.skill_loaded = None;
                self.refresh_agents();
                self.refresh_skills();
            }
            Err(e) => {
                // Keep the previous config and loaded path. The failed file is never written to.
                self.set_status(StatusKind::Err, e);
            }
        }
    }

    fn save_current(&mut self) {
        let lang = self.lang;
        let Some(p) = self.loaded_path.clone() else {
            self.set_status(StatusKind::Err, t(lang, "status.save_blocked"));
            return;
        };
        match self.config.save(&p, lang) {
            Ok(()) => {
                self.saved_json = Self::snapshot(&self.config);
                self.set_status(
                    StatusKind::Ok,
                    f(lang, "status.saved", &[&p.display().to_string()]),
                );
            }
            Err(e) => self.set_status(StatusKind::Err, e),
        }
    }

    fn refresh_agents(&mut self) {
        self.agent_files = agents::discover_agent_files(&self.base_dir, &model::global_config_dir());
        if let Some(AgentKey::File(p)) = &self.selected_agent {
            if !self.agent_files.iter().any(|f| &f.path == p) {
                self.selected_agent = None;
            }
        }
        if let Some(AgentKey::Config(id)) = &self.selected_agent {
            if !self.config.agents.contains_key(id) {
                self.selected_agent = None;
            }
        }
    }

    fn agent_entries(&self) -> Vec<AgentEntry> {
        let mut out = Vec::new();
        for (id, a) in &self.config.agents {
            out.push(AgentEntry {
                key: AgentKey::Config(id.clone()),
                label: id.clone(),
                id: id.clone(),
                agent: a.clone(),
            });
        }
        for f in &self.agent_files {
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

    fn find_agent(&self, key: &AgentKey) -> Option<Agent> {
        match key {
            AgentKey::Config(id) => self.config.agents.get(id).cloned(),
            AgentKey::File(p) => self
                .agent_files
                .iter()
                .find(|f| &f.path == p)
                .map(|f| f.agent.clone()),
        }
    }

    fn commit_agent(&mut self, key: &AgentKey, agent: Agent) {
        let lang = self.lang;
        match key {
            AgentKey::Config(id) => {
                if self.config.agents.contains_key(id) {
                    self.config.agents.insert(id.clone(), agent);
                }
            }
            AgentKey::File(path) => {
                let Some(mut candidate) = self
                    .agent_files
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
                        if let Some(file) = self.agent_files.iter_mut().find(|f| &f.path == path) {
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

    fn refresh_skills(&mut self) {
        self.skills = skills::discover_skills(&self.base_dir, &model::global_config_dir(), &self.config.skills);
        if let Some(sel) = &self.selected_skill {
            if !self.skills.iter().any(|s| &s.id == sel) {
                self.selected_skill = None;
                self.skill_loaded = None;
            }
        }
    }

    fn sync_mcp_buffers(&mut self) {
        if self.mcp_loaded == self.selected_mcp {
            return;
        }
        self.command_text.clear();
        self.command_loaded.clear();
        self.env_text.clear();
        self.headers_text.clear();
        self.oauth_enabled = true;
        if let Some(name) = &self.selected_mcp {
            if let Some(s) = self.config.mcp.servers.get(name) {
                self.command_text = s.command.as_deref().map(model::join_command).unwrap_or_default();
                self.env_text = model::format_kv(&s.environment);
                self.headers_text = model::format_kv(&s.headers);
                self.oauth_enabled = !matches!(s.oauth, Some(Value::Bool(false)));
            }
        }
        self.command_loaded = self.command_text.clone();
        self.mcp_loaded = self.selected_mcp.clone();
    }

    fn add_agent_from_input(&mut self) {
        let lang = self.lang;
        let id = self.new_agent.trim().to_string();
        if id.is_empty() {
            self.set_status(StatusKind::Err, t(lang, "agents.err_id"));
        } else if id.contains(char::is_whitespace) {
            self.set_status(StatusKind::Err, t(lang, "agents.err_space"));
        } else if self.config.agents.contains_key(&id) {
            self.set_status(StatusKind::Err, f(lang, "agents.err_exists", &[&id]));
        } else {
            self.config.agents.insert(id.clone(), Agent::default());
            self.selected_agent = Some(AgentKey::Config(id.clone()));
            self.new_agent.clear();
            self.set_status(StatusKind::Ok, f(lang, "agents.added", &[&id]));
        }
    }

    fn add_builtin_agent(&mut self, id: &str, mode: &str) {
        let lang = self.lang;
        let a = Agent {
            mode: Some(mode.to_string()),
            ..Default::default()
        };
        self.config.agents.insert(id.to_string(), a);
        self.selected_agent = Some(AgentKey::Config(id.to_string()));
        self.set_status(
            StatusKind::Ok,
            f(lang, "agents.builtin_added", &[id]),
        );
    }

    fn add_mcp_from_input(&mut self) {
        let lang = self.lang;
        let id = self.new_mcp.trim().to_string();
        if id.is_empty() {
            self.set_status(StatusKind::Err, t(lang, "mcp.err_name"));
        } else if id.contains(char::is_whitespace) {
            self.set_status(StatusKind::Err, t(lang, "mcp.err_space"));
        } else if self.config.mcp.servers.contains_key(&id) {
            self.set_status(StatusKind::Err, f(lang, "mcp.err_exists", &[&id]));
        } else {
            self.config.mcp.servers.insert(id.clone(), McpServer::default());
            self.selected_mcp = Some(id.clone());
            self.mcp_loaded = None;
            self.new_mcp.clear();
            self.set_status(StatusKind::Ok, f(lang, "mcp.added", &[&id]));
        }
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        let lang = self.lang;
        let project_path = self.base_dir.join("opencode.jsonc");
        let global_dir = model::global_config_dir();
        let global_path = if global_dir.join("opencode.jsonc").exists()
            || !global_dir.join("opencode.json").exists()
        {
            global_dir.join("opencode.jsonc")
        } else {
            global_dir.join("opencode.json")
        };
        let current_text = self
            .loaded_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let is_project = current_text == project_path.to_string_lossy();
        let is_global = current_text == global_path.to_string_lossy();
        let mut scope_action: Option<PathBuf> = None;
        let mut load_now = false;
        let mut save_now = false;

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.heading(t(lang, "app.title"));
                ui.add_space(10.0);
                if ui
                    .selectable_label(is_project, t(lang, "top.project"))
                    .on_hover_text(t(lang, "top.project_hover"))
                    .clicked()
                    && !is_project
                {
                    scope_action = Some(project_path.clone());
                }
                if ui
                    .selectable_label(is_global, t(lang, "top.global"))
                    .on_hover_text(t(lang, "top.global_hover"))
                    .clicked()
                    && !is_global
                {
                    scope_action = Some(global_path.clone());
                }
                ui.add_space(4.0);
                ui.label(egui::RichText::new(&current_text).weak().small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let dirty = self.is_dirty();
                    let label = egui::RichText::new(t(lang, "top.save")).strong();
                    let save_btn = if dirty {
                        egui::Button::new(label).fill(ui.visuals().selection.bg_fill)
                    } else {
                        egui::Button::new(label)
                    };
                    if ui
                        .add(save_btn)
                        .on_hover_text(t(lang, "top.save_hover"))
                        .clicked()
                    {
                        save_now = true;
                    }
                    ui.add_space(8.0);
                    egui::ComboBox::from_id_salt("lang_select")
                        .selected_text(self.lang.label())
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for l in Lang::all() {
                                ui.selectable_value(&mut self.lang, l, l.label());
                            }
                        });
                    ui.label(egui::RichText::new(t(lang, "top.language")).weak());
                });
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                if self.is_dirty() {
                    ui.label(
                        egui::RichText::new(t(lang, "top.unsaved"))
                            .color(WARN_COLOR)
                            .small(),
                    );
                    ui.label(egui::RichText::new("·").weak());
                }
                let color = match self.status_kind {
                    StatusKind::Info => ui.visuals().weak_text_color(),
                    StatusKind::Ok => OK_COLOR,
                    StatusKind::Err => ERR_COLOR,
                };
                ui.label(egui::RichText::new(&self.status).color(color).small());
            });
            egui::CollapsingHeader::new(
                egui::RichText::new(t(lang, "top.file_advanced")).weak().small(),
            )
            .id_salt("file_advanced")
            .default_open(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(t(lang, "top.file"));
                    ui.add(egui::TextEdit::singleline(&mut self.path_input).desired_width(460.0));
                    if ui.button(t(lang, "top.load")).clicked() {
                        load_now = true;
                    }
                });
            });
            ui.add_space(6.0);
        });

        if let Some(p) = scope_action {
            self.load_path(p);
        } else if load_now {
            let p = PathBuf::from(self.path_input.trim());
            self.load_path(p);
        }
        if save_now {
            self.save_current();
        }
    }

    fn agents_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let mut add_builtin: Option<(&'static str, &'static str)> = None;
        let mut add_builtin_center: Option<(&'static str, &'static str)> = None;

        egui::SidePanel::left("agents_side")
            .resizable(true)
            .default_width(260.0)
            .show_inside(ui, |ui| {
                ui.add_space(8.0);
                ui.strong(t(lang, "agents.title"));
                ui.label(egui::RichText::new(t(lang, "agents.select_hint")).weak().small());
                ui.add_space(6.0);
                let list_h = (ui.available_height() - 190.0).max(120.0);
                egui::ScrollArea::vertical().max_height(list_h).show(ui, |ui| {
                    let entries = self.agent_entries();
                    if entries.is_empty() {
                        ui.label(egui::RichText::new(t(lang, "agents.empty")).weak());
                    }
                    let mut header_cfg = false;
                    let mut header_file = false;
                    for e in entries {
                        let mode = e.agent.mode.clone().unwrap_or_else(|| "primary".into());
                        let is_cfg = matches!(e.key, AgentKey::Config(_));
                        if is_cfg && !header_cfg {
                            header_cfg = true;
                            ui.label(egui::RichText::new(t(lang, "agents.group_config")).weak().small());
                        }
                        if !is_cfg && !header_file {
                            header_file = true;
                            ui.add_space(6.0);
                            ui.label(egui::RichText::new(t(lang, "agents.group_files")).weak().small());
                        }
                        let label = format!("{}  ·  {}", e.label, mode_label(lang, &mode));
                        if ui
                            .selectable_label(self.selected_agent.as_ref() == Some(&e.key), label)
                            .clicked()
                        {
                            self.selected_agent = Some(e.key);
                        }
                    }
                });
                ui.separator();
                ui.label(t(lang, "agents.new"));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_agent)
                            .hint_text(t(lang, "agents.new_hint"))
                            .desired_width(140.0),
                    );
                    if ui.button(t(lang, "agents.add")).clicked() {
                        self.add_agent_from_input();
                    }
                });
                ui.add_space(10.0);
                ui.label(t(lang, "agents.builtin"));
                ui.horizontal_wrapped(|ui| {
                    for (id, mode) in BUILTINS {
                        if !self.config.agents.contains_key(id) && ui.button(id).clicked() {
                            add_builtin = Some((id, mode));
                        }
                    }
                });
            });

        if let Some((id, mode)) = add_builtin {
            self.add_builtin_agent(id, mode);
        }

        egui::CentralPanel::default().show_inside(ui, |ui| {
            let Some(key) = self.selected_agent.clone() else {
                let empty = self.agent_entries().is_empty();
                ui.add_space(48.0);
                ui.vertical_centered(|ui| {
                    if empty {
                        ui.heading(t(lang, "agents.empty_title"));
                        ui.add_space(6.0);
                        ui.label(t(lang, "agents.empty_body"));
                        ui.add_space(16.0);
                        ui.label(egui::RichText::new(t(lang, "agents.builtin")).strong());
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for (id, mode) in BUILTINS {
                                if ui.button(format!("+ {id}")).clicked() {
                                    add_builtin_center = Some((id, mode));
                                }
                            }
                        });
                    } else {
                        ui.label(
                            egui::RichText::new(t(lang, "agents.none_selected")).weak(),
                        );
                    }
                });
                return;
            };
            let Some(mut a) = self.find_agent(&key) else {
                self.selected_agent = None;
                return;
            };
            let original = a.clone();
            let is_file = matches!(key, AgentKey::File(_));
            let name = match &key {
                AgentKey::Config(id) => id.clone(),
                AgentKey::File(p) => self
                    .agent_files
                    .iter()
                    .find(|f| &f.path == p)
                    .map(|f| f.id.clone())
                    .unwrap_or_default(),
            };
            let lossy_fields: Option<String> = match &key {
                AgentKey::File(p) => self
                    .agent_files
                    .iter()
                    .find(|f| &f.path == p)
                    .filter(|f| !f.warnings().is_empty())
                    .map(|f| f.warnings().join(", ")),
                AgentKey::Config(_) => None,
            };
            let info_line = match &key {
                AgentKey::Config(_) => t(lang, "agents.info_config").to_string(),
                AgentKey::File(p) => {
                    let fnd = self.agent_files.iter().find(|f| &f.path == p);
                    let (source, path_id) = fnd
                        .map(|f| (f.source.clone(), f.path_id.clone()))
                        .unwrap_or_default();
                    f(
                        lang,
                        "agents.info_file",
                        &[&p.display().to_string(), &path_id, &source],
                    )
                }
            };
            let servers: Vec<String> = self.config.mcp.servers.keys().cloned().collect();
            let skill_list: Vec<SkillInfo> = self.skills.clone();
            let del_id = match &key {
                AgentKey::Config(id) => format!("agent:{id}"),
                AgentKey::File(p) => format!("file:{}", p.display()),
            };
            let confirming = self.pending_delete.as_deref() == Some(del_id.as_str());
            let mut delete_agent = false;

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.heading(&name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if confirming {
                            if ui.button(t(lang, "common.cancel")).clicked() {
                                self.pending_delete = None;
                            }
                            if ui
                                .add(egui::Button::new(
                                    egui::RichText::new(t(lang, "common.confirm_delete"))
                                        .color(ERR_COLOR),
                                ))
                                .clicked()
                            {
                                delete_agent = true;
                            }
                        } else if ui.button(t(lang, "agents.delete")).clicked() {
                            self.pending_delete = Some(del_id.clone());
                        }
                    });
                });
                if confirming {
                    let note = if is_file {
                        t(lang, "agents.delete_note_file")
                    } else {
                        t(lang, "agents.delete_note_config")
                    };
                    ui.label(egui::RichText::new(note).color(ERR_COLOR).small());
                }
                ui.label(egui::RichText::new(&info_line).weak().small());
                if let Some(list) = &lossy_fields {
                    ui.label(
                        egui::RichText::new(f(lang, "agents.lossy_warning", &[list]))
                            .color(WARN_COLOR)
                            .small(),
                    );
                }
                ui.separator();

                egui::Grid::new("agent_basic")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(t(lang, "agents.field.description"));
                        opt_text(ui, &mut a.description, t(lang, "agents.description_hint"), 420.0);
                        ui.end_row();

                        ui.label(t(lang, "agents.field.mode")).on_hover_text(t(lang, "agents.mode_hint"));
                        let mut mode = a.mode.clone().unwrap_or_else(|| "primary".into());
                        if !["primary", "subagent", "all"].contains(&mode.as_str()) {
                            mode = "primary".into();
                        }
                        egui::ComboBox::from_id_salt("agent_mode")
                            .selected_text(mode_label(lang, &mode))
                            .width(230.0)
                            .show_ui(ui, |ui| {
                                for m in ["primary", "subagent", "all"] {
                                    ui.selectable_value(&mut mode, m.to_string(), mode_label(lang, m));
                                }
                            })
                            .response
                            .on_hover_text(t(lang, "agents.mode_hint"));
                        a.mode = Some(mode);
                        ui.end_row();

                        ui.label(t(lang, "agents.field.model"));
                        let mut model_text = match &a.model {
                            None => String::new(),
                            Some(Value::String(s)) => s.clone(),
                            Some(other) => other.to_string(),
                        };
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut model_text)
                                .hint_text(t(lang, "agents.model_hint"))
                                .desired_width(420.0),
                        );
                        if resp.changed() {
                            a.model = if model_text.trim().is_empty() {
                                None
                            } else {
                                Some(Value::String(model_text.trim().to_string()))
                            };
                        }
                        ui.end_row();
                    });

                ui.add_space(6.0);
                egui::CollapsingHeader::new(t(lang, "agents.more"))
                    .id_salt("agent_more")
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::Grid::new("agent_advanced")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label(t(lang, "agents.field.color"));
                                opt_text(ui, &mut a.color, "#ff6b6b", 140.0);
                                ui.end_row();

                                ui.label(t(lang, "agents.field.steps"));
                                let mut steps_on = a.steps.is_some();
                                let mut steps = a.steps.unwrap_or(8);
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut steps_on, "").changed() {
                                        a.steps = if steps_on { Some(steps) } else { None };
                                    }
                                    if ui
                                        .add_enabled(
                                            steps_on,
                                            egui::DragValue::new(&mut steps).range(1..=200),
                                        )
                                        .changed()
                                        && steps_on
                                    {
                                        a.steps = Some(steps);
                                    }
                                });
                                ui.end_row();

                                ui.label(t(lang, "agents.field.hidden"));
                                let mut hidden = a.hidden.unwrap_or(false);
                                if ui
                                    .checkbox(&mut hidden, t(lang, "agents.hidden_hint"))
                                    .changed()
                                {
                                    a.hidden = if hidden { Some(true) } else { None };
                                }
                                ui.end_row();

                                ui.label(t(lang, "agents.field.disabled"));
                                let mut disabled = a.disabled.unwrap_or(false);
                                if ui
                                    .checkbox(&mut disabled, t(lang, "agents.disabled_hint"))
                                    .changed()
                                {
                                    a.disabled = if disabled { Some(true) } else { None };
                                }
                                ui.end_row();
                            });
                    });

                ui.add_space(6.0);
                egui::CollapsingHeader::new(format!(
                    "{} ({})",
                    t(lang, "agents.mcps"),
                    servers.len()
                ))
                .id_salt("agent_mcps")
                .default_open(true)
                .show(ui, |ui| {
                    if servers.is_empty() {
                        ui.label(egui::RichText::new(t(lang, "agents.mcps_empty")).weak());
                    }
                    for srv in &servers {
                        let action = model::mcp_action(srv);
                        let mut allowed = model::agent_can_use_mcp(&a, srv);
                        let text = format!(
                            "{srv}   ·   {}",
                            f(lang, "agents.mcp_action", &[&action])
                        );
                        if ui
                            .checkbox(&mut allowed, text)
                            .on_hover_text(t(lang, "agents.mcp_hover"))
                            .changed()
                        {
                            model::set_rule(
                                &mut a.permissions,
                                &action,
                                "*",
                                Some(if allowed { "allow" } else { "deny" }),
                            );
                        }
                    }
                });

                egui::CollapsingHeader::new(format!(
                    "{} ({})",
                    t(lang, "agents.skills"),
                    skill_list.len()
                ))
                .id_salt("agent_skills")
                .default_open(false)
                .show(ui, |ui| {
                    if skill_list.is_empty() {
                        ui.label(egui::RichText::new(t(lang, "agents.skills_empty")).weak());
                    }
                    for sk in &skill_list {
                        let cur = model::effective_effect(&a.permissions, "skill", &sk.id);
                        let mut sel = cur.clone();
                        ui.horizontal(|ui| {
                            ui.label(format!("{}  ({})", sk.id, sk.name));
                            if effect_combo(ui, &format!("skill_{name}_{}", sk.id), &mut sel, lang) {
                                model::set_rule(&mut a.permissions, "skill", &sk.id, sel.as_deref());
                            }
                        });
                    }
                    ui.label(egui::RichText::new(t(lang, "agents.skills_hint")).weak().small());
                });

                egui::CollapsingHeader::new(format!(
                    "{} ({})",
                    t(lang, "agents.rules"),
                    a.permissions.len()
                ))
                .id_salt("agent_rules")
                .default_open(false)
                .show(ui, |ui| {
                    let rules = a.permissions.clone();
                    if rules.is_empty() {
                        ui.label(egui::RichText::new(t(lang, "agents.rules_empty")).weak());
                    }
                    let mut remove: Option<usize> = None;
                    egui::Grid::new("rules_grid")
                        .num_columns(4)
                        .striped(true)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong(t(lang, "agents.rules_action"));
                            ui.strong(t(lang, "agents.rules_resource"));
                            ui.strong(t(lang, "agents.rules_effect"));
                            ui.strong("");
                            ui.end_row();
                            for (i, r) in rules.iter().enumerate() {
                                ui.monospace(&r.action);
                                ui.monospace(&r.resource);
                                ui.monospace(&r.effect);
                                if ui.small_button(t(lang, "agents.rules_remove")).clicked() {
                                    remove = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                    if let Some(i) = remove {
                        a.permissions.remove(i);
                    }
                    ui.add_space(4.0);
                    let actions = rule_action_options(&servers);
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("new_rule_action")
                            .selected_text(rule_action_label(lang, &self.new_rule_action))
                            .width(190.0)
                            .show_ui(ui, |ui| {
                                for act in &actions {
                                    ui.selectable_value(
                                        &mut self.new_rule_action,
                                        act.clone(),
                                        rule_action_label(lang, act),
                                    );
                                }
                            });
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_rule_resource)
                                .hint_text(t(lang, "agents.rule_resource_hint"))
                                .desired_width(200.0),
                        );
                        egui::ComboBox::from_id_salt("new_rule_effect")
                            .selected_text(
                                match self.new_rule_effect.as_str() {
                                    "allow" => t(lang, "opt.allow"),
                                    "ask" => t(lang, "opt.ask"),
                                    "deny" => t(lang, "opt.deny"),
                                    other => other,
                                }
                                .to_string(),
                            )
                            .width(90.0)
                            .show_ui(ui, |ui| {
                                for e in ["allow", "ask", "deny"] {
                                    ui.selectable_value(&mut self.new_rule_effect, e.to_string(), e);
                                }
                            });
                        if ui.button(t(lang, "agents.add_rule")).clicked() {
                            match build_new_rule(
                                &self.new_rule_action,
                                &self.new_rule_resource,
                                &self.new_rule_effect,
                                &actions,
                            ) {
                                Ok(rule) => {
                                    a.permissions.push(rule);
                                    self.new_rule_action.clear();
                                    self.new_rule_resource.clear();
                                }
                                Err(()) => self.set_status(
                                    StatusKind::Err,
                                    t(lang, "agents.rule_err"),
                                ),
                            }
                        }
                    });
                    ui.label(
                        egui::RichText::new(t(lang, "agents.rules_hint"))
                            .weak()
                            .small(),
                    );
                });

                ui.add_space(10.0);
                ui.separator();
                ui.label(if is_file {
                    t(lang, "agents.system_file")
                } else {
                    t(lang, "agents.system")
                });
                opt_multiline(ui, &mut a.system, 7, t(lang, "agents.system_hint"));

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(t(lang, "agents.subagents_hint"))
                        .weak()
                        .small(),
                );
            });

            if delete_agent {
                self.pending_delete = None;
                match &key {
                    AgentKey::Config(id) => {
                        self.config.agents.remove(id);
                        self.set_status(
                            StatusKind::Info,
                            f(lang, "agents.deleted_config", &[id]),
                        );
                    }
                    AgentKey::File(p) => match fs::remove_file(p) {
                        Ok(()) => self.set_status(
                            StatusKind::Ok,
                            f(lang, "agents.file_deleted", &[&p.display().to_string()]),
                        ),
                        Err(e) => self.set_status(
                            StatusKind::Err,
                            f(
                                lang,
                                "err.write",
                                &[&p.display().to_string(), &e.to_string()],
                            ),
                        ),
                    },
                }
                self.selected_agent = None;
                self.refresh_agents();
            } else if a != original {
                self.commit_agent(&key, a);
            }
        });

        if let Some((id, mode)) = add_builtin_center {
            self.add_builtin_agent(id, mode);
        }
    }

    fn mcps_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        self.sync_mcp_buffers();
        egui::SidePanel::left("mcp_side")
            .resizable(true)
            .default_width(260.0)
            .show_inside(ui, |ui| {
                ui.add_space(8.0);
                ui.strong(t(lang, "mcp.title"));
                ui.label(egui::RichText::new(t(lang, "mcp.store_hint")).weak().small());
                ui.add_space(6.0);
                let list_h = (ui.available_height() - 110.0).max(120.0);
                egui::ScrollArea::vertical().max_height(list_h).show(ui, |ui| {
                    let names: Vec<String> = self.config.mcp.servers.keys().cloned().collect();
                    if names.is_empty() {
                        ui.label(egui::RichText::new(t(lang, "mcp.empty")).weak());
                    }
                    for name in names {
                        let s = &self.config.mcp.servers[&name];
                        let flag = if s.disabled == Some(true) {
                            t(lang, "mcp.disabled_tag")
                        } else {
                            ""
                        };
                        let label = format!("{name}  ·  {}{flag}", mcp_kind_label(lang, &s.kind));
                        if ui
                            .selectable_label(self.selected_mcp.as_deref() == Some(name.as_str()), label)
                            .clicked()
                        {
                            self.selected_mcp = Some(name);
                        }
                    }
                });
                ui.separator();
                ui.label(t(lang, "mcp.new"));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_mcp)
                            .hint_text(t(lang, "mcp.new_hint"))
                            .desired_width(140.0),
                    );
                    if ui.button(t(lang, "common.add")).clicked() {
                        self.add_mcp_from_input();
                    }
                });
            });

        egui::CentralPanel::default().show_inside(ui, |ui| {
            let Some(name) = self.selected_mcp.clone() else {
                let empty = self.config.mcp.servers.is_empty();
                ui.add_space(48.0);
                ui.vertical_centered(|ui| {
                    if empty {
                        ui.heading(t(lang, "mcp.empty_title"));
                        ui.add_space(6.0);
                        ui.label(t(lang, "mcp.empty_body"));
                    } else {
                        ui.label(egui::RichText::new(t(lang, "mcp.none_selected")).weak());
                    }
                });
                return;
            };
            let Some(mut s) = self.config.mcp.servers.get(&name).cloned() else {
                self.selected_mcp = None;
                return;
            };
            let server_names: Vec<String> = self.config.mcp.servers.keys().cloned().collect();
            let users: Vec<String> = self
                .agent_entries()
                .iter()
                .filter(|e| e.agent.disabled != Some(true) && model::agent_can_use_mcp(&e.agent, &name))
                .map(|e| e.label.clone())
                .collect();
            let del_id = format!("mcp:{name}");
            let confirming = self.pending_delete.as_deref() == Some(del_id.as_str());
            let mut delete_server = false;

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.heading(&name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if confirming {
                            if ui.button(t(lang, "common.cancel")).clicked() {
                                self.pending_delete = None;
                            }
                            if ui
                                .add(egui::Button::new(
                                    egui::RichText::new(t(lang, "common.confirm_delete"))
                                        .color(ERR_COLOR),
                                ))
                                .clicked()
                            {
                                delete_server = true;
                            }
                        } else if ui.button(t(lang, "mcp.delete")).clicked() {
                            self.pending_delete = Some(del_id.clone());
                        }
                    });
                });
                if confirming {
                    ui.label(
                        egui::RichText::new(t(lang, "mcp.delete_note"))
                            .color(ERR_COLOR)
                            .small(),
                    );
                }
                ui.separator();

                egui::Grid::new("mcp_basic")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(t(lang, "mcp.field.type"));
                        let mut kind = s.kind.clone();
                        egui::ComboBox::from_id_salt("mcp_kind")
                            .selected_text(mcp_kind_label(lang, &kind))
                            .width(230.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut kind,
                                    "local".to_string(),
                                    mcp_kind_label(lang, "local"),
                                );
                                ui.selectable_value(
                                    &mut kind,
                                    "remote".to_string(),
                                    mcp_kind_label(lang, "remote"),
                                );
                            });
                        if kind != s.kind {
                            if kind == "remote" {
                                s.command = None;
                                s.cwd = None;
                                s.environment.clear();
                                self.command_text.clear();
                                self.command_loaded.clear();
                                self.env_text.clear();
                            } else {
                                s.url = None;
                                s.headers.clear();
                                s.oauth = None;
                                self.command_text.clear();
                                self.command_loaded.clear();
                                self.headers_text.clear();
                                self.oauth_enabled = true;
                            }
                            s.kind = kind;
                        }
                        ui.end_row();

                        if s.kind == "remote" {
                            ui.label(t(lang, "mcp.field.url"));
                            opt_text(ui, &mut s.url, "https://mcp.example.com/mcp", 420.0);
                            ui.end_row();

                            ui.label(t(lang, "mcp.field.headers"));
                            ui.add(
                                egui::TextEdit::multiline(&mut self.headers_text)
                                    .hint_text("Authorization=Bearer {env:MCP_API_KEY}")
                                    .desired_rows(3)
                                    .desired_width(420.0)
                                    .font(egui::TextStyle::Monospace),
                            );
                            s.headers = model::parse_kv(&self.headers_text);
                            ui.end_row();

                            ui.label(t(lang, "mcp.field.oauth"));
                            if ui
                                .checkbox(&mut self.oauth_enabled, t(lang, "mcp.oauth_hint"))
                                .changed()
                            {
                                if self.oauth_enabled {
                                    if matches!(s.oauth, Some(Value::Bool(false))) {
                                        s.oauth = None;
                                    }
                                } else {
                                    s.oauth = Some(Value::Bool(false));
                                }
                            }
                            ui.end_row();
                        } else {
                            ui.label(t(lang, "mcp.field.command"));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.command_text)
                                    .hint_text("npx -y @modelcontextprotocol/server-everything")
                                    .desired_width(420.0)
                                    .font(egui::TextStyle::Monospace),
                            );
                            if self.command_text != self.command_loaded {
                                let args = model::split_command(&self.command_text);
                                s.command = if args.is_empty() { None } else { Some(args) };
                                self.command_loaded = self.command_text.clone();
                            }
                            ui.end_row();

                            ui.label(t(lang, "mcp.field.cwd"));
                            opt_text(ui, &mut s.cwd, ".", 420.0);
                            ui.end_row();

                            ui.label(t(lang, "mcp.field.env"));
                            ui.add(
                                egui::TextEdit::multiline(&mut self.env_text)
                                    .hint_text("LOG_LEVEL=info\nMCP_API_KEY={env:MCP_API_KEY}")
                                    .desired_rows(3)
                                    .desired_width(420.0)
                                    .font(egui::TextStyle::Monospace),
                            );
                            s.environment = model::parse_kv(&self.env_text);
                            ui.end_row();
                        }

                        ui.label(t(lang, "mcp.field.disabled"));
                        let mut disabled = s.disabled == Some(true);
                        if ui.checkbox(&mut disabled, t(lang, "mcp.disabled_hint")).changed() {
                            s.disabled = if disabled { Some(true) } else { None };
                        }
                        ui.end_row();
                    });

                ui.add_space(6.0);
                egui::CollapsingHeader::new(t(lang, "mcp.advanced"))
                    .id_salt("mcp_advanced")
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::Grid::new("mcp_advanced_grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label(t(lang, "mcp.field.codemode"));
                                opt_bool_combo(ui, "mcp_codemode", &mut s.codemode, lang);
                                ui.end_row();

                                ui.label(t(lang, "mcp.field.pool"));
                                opt_bool_combo(ui, "mcp_pool", &mut s.pool, lang);
                                ui.end_row();

                                ui.label(t(lang, "mcp.field.protocol"));
                                opt_str_combo(
                                    ui,
                                    "mcp_protocol",
                                    &mut s.protocol,
                                    &["auto", "legacy", "2026-07-28"],
                                    lang,
                                );
                                ui.end_row();
                            });
                    });

                ui.add_space(8.0);
                ui.label(egui::RichText::new(t(lang, "mcp.usage")).strong());
                if users.is_empty() {
                    ui.label(egui::RichText::new(t(lang, "mcp.used_by_none")).weak().small());
                } else {
                    ui.label(
                        egui::RichText::new(f(lang, "mcp.used_by", &[&users.join(", ")])).small(),
                    );
                }
                if server_names.len() > 1 || self.config.agents.is_empty() {
                    ui.label(egui::RichText::new(t(lang, "mcp.usage_hint")).weak().small());
                }
                ui.label(egui::RichText::new(t(lang, "mcp.secret_hint")).weak().small());
            });

            if delete_server {
                self.pending_delete = None;
                self.config.mcp.servers.remove(&name);
                self.selected_mcp = None;
                self.mcp_loaded = None;
                self.set_status(StatusKind::Info, f(lang, "mcp.deleted", &[&name]));
            } else if self.config.mcp.servers.contains_key(&name) {
                self.config.mcp.servers.insert(name, s);
            }
        });
    }

    fn skills_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let mut refresh = false;
        egui::SidePanel::left("skills_side")
            .resizable(true)
            .default_width(300.0)
            .show_inside(ui, |ui| {
                ui.add_space(8.0);
                ui.strong(t(lang, "skills.title"));
                ui.label(egui::RichText::new(t(lang, "skills.search_hint")).weak().small());
                ui.add_space(6.0);
                let list_h = (ui.available_height() - 190.0).max(120.0);
                egui::ScrollArea::vertical().max_height(list_h).show(ui, |ui| {
                    if self.skills.is_empty() {
                        ui.label(egui::RichText::new(t(lang, "skills.empty")).weak());
                    }
                    for sk in &self.skills {
                        let label = format!("{}  —  {}", sk.id, sk.source);
                        if ui
                            .selectable_label(self.selected_skill.as_deref() == Some(sk.id.as_str()), label)
                            .clicked()
                        {
                            self.selected_skill = Some(sk.id.clone());
                        }
                    }
                });
                ui.separator();
                ui.strong(t(lang, "skills.create"));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_skill_id)
                            .hint_text(t(lang, "skills.create_hint"))
                            .desired_width(140.0),
                    );
                    if ui.button(t(lang, "skills.create_btn")).clicked() {
                        let id = self.new_skill_id.trim().to_string();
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
                                self.new_skill_id.clear();
                                self.selected_skill = Some(id);
                                self.skill_loaded = None;
                                refresh = true;
                            }
                            Err(e) => self.set_status(StatusKind::Err, e),
                        }
                    }
                });
                ui.label(egui::RichText::new(t(lang, "skills.create_path")).weak().small());
                ui.add_space(6.0);
                egui::CollapsingHeader::new(egui::RichText::new(t(lang, "skills.sources")).weak())
                    .id_salt("skill_sources")
                    .default_open(false)
                    .show(ui, |ui| {
                        let mut remove_idx = None;
                        for (i, src) in self.config.skills.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(src);
                                if ui.small_button(t(lang, "skills.remove")).clicked() {
                                    remove_idx = Some(i);
                                }
                            });
                        }
                        if let Some(i) = remove_idx {
                            self.config.skills.remove(i);
                            refresh = true;
                        }
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_source)
                                    .hint_text(t(lang, "skills.source_hint"))
                                    .desired_width(190.0),
                            );
                            if ui.button(t(lang, "skills.add")).clicked() {
                                let src = self.new_source.trim().to_string();
                                if src.is_empty() {
                                    self.set_status(StatusKind::Err, t(lang, "skills.src_err"));
                                } else if self.config.skills.contains(&src) {
                                    self.set_status(StatusKind::Err, t(lang, "skills.src_exists"));
                                } else {
                                    self.config.skills.push(src);
                                    self.new_source.clear();
                                    refresh = true;
                                }
                            }
                        });
                    });
            });

        if refresh {
            self.refresh_skills();
        }

        egui::CentralPanel::default().show_inside(ui, |ui| {
            let Some(id) = self.selected_skill.clone() else {
                let empty = self.skills.is_empty();
                ui.add_space(48.0);
                ui.vertical_centered(|ui| {
                    if empty {
                        ui.heading(t(lang, "skills.empty_title"));
                        ui.add_space(6.0);
                        ui.label(t(lang, "skills.empty_body"));
                    } else {
                        ui.label(egui::RichText::new(t(lang, "skills.none_selected")).weak());
                    }
                });
                return;
            };
            let Some(info) = self.skills.iter().find(|s| s.id == id).cloned() else {
                self.selected_skill = None;
                return;
            };
            if self.skill_loaded.as_deref() != Some(info.path.as_path()) {
                match skills::read_skill(&info.path, lang) {
                    Ok((doc, autoinvoke)) => {
                        self.skill_doc = doc;
                        self.skill_autoinvoke = autoinvoke;
                    }
                    Err(e) => {
                        self.skill_doc = SkillDoc::default();
                        self.set_status(StatusKind::Err, e);
                    }
                }
                self.skill_loaded = Some(info.path.clone());
            }

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                ui.heading(format!("{}  ({})", info.id, info.source));
                ui.label(
                    egui::RichText::new(format!("ID: {}  ·  {}", info.id, info.path.display()))
                        .weak()
                        .small(),
                );
                ui.separator();
                egui::Grid::new("skill_basic")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(t(lang, "skills.field.name"));
                        ui.add(egui::TextEdit::singleline(&mut self.skill_doc.name).desired_width(420.0));
                        ui.end_row();
                        ui.label(t(lang, "skills.field.description"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.skill_doc.description)
                                .hint_text(t(lang, "skills.desc_hint"))
                                .desired_width(420.0),
                        );
                        ui.end_row();
                    });
                ui.checkbox(&mut self.skill_autoinvoke, t(lang, "skills.autoinvoke"));
                ui.add_space(8.0);
                ui.label(t(lang, "skills.body"));
                ui.add(
                    egui::TextEdit::multiline(&mut self.skill_doc.body)
                        .desired_rows(18)
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Monospace),
                );
                ui.add_space(8.0);
                if ui
                    .add(egui::Button::new(
                        egui::RichText::new(t(lang, "skills.save")).strong(),
                    ))
                    .clicked()
                {
                    let text = skills::render_skill(&self.skill_doc, self.skill_autoinvoke);
                    match fs::write(&info.path, text) {
                        Ok(()) => {
                            self.set_status(
                                StatusKind::Ok,
                                f(lang, "skills.saved", &[&info.path.display().to_string()]),
                            );
                            self.skill_loaded = None;
                        }
                        Err(e) => self.set_status(
                            StatusKind::Err,
                            f(lang, "skills.save_err", &[&e.to_string()]),
                        ),
                    }
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new(t(lang, "skills.perm_hint")).weak().small());
            });
        });
    }

    fn subagents_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let entries = self.agent_entries();
        let mut targets: Vec<String> = Vec::new();
        for e in &entries {
            if matches!(e.agent.mode.as_deref(), Some("subagent" | "all")) && !targets.contains(&e.id) {
                targets.push(e.id.clone());
            }
        }

        egui::ScrollArea::both().show(ui, |ui| {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(t(lang, "sub.title")).strong().size(18.0));
            ui.label(egui::RichText::new(t(lang, "sub.short_hint")).weak().small());
            ui.add_space(4.0);
            egui::CollapsingHeader::new(egui::RichText::new(t(lang, "sub.how")).weak().small())
                .id_salt("sub_how")
                .default_open(false)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(t(lang, "sub.hint")).weak().small());
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(t(lang, "sub.tip")).weak().small());
                });
            ui.add_space(12.0);

            if entries.is_empty() {
                ui.label(t(lang, "sub.empty"));
                return;
            }
            if targets.is_empty() {
                ui.label(egui::RichText::new(t(lang, "sub.no_targets")).weak());
                return;
            }

            let mut commits: Vec<(AgentKey, Agent)> = Vec::new();
            egui::Grid::new("subagent_matrix")
                .striped(true)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.strong(t(lang, "sub.parent_col"));
                    for tgt in &targets {
                        ui.strong(tgt);
                    }
                    ui.strong(t(lang, "sub.base_col"));
                    ui.end_row();

                    for e in &entries {
                        let mut a = e.agent.clone();
                        let mut changed = false;
                        ui.label(&e.label);

                        for tgt in &targets {
                            let cur = model::effective_effect(&a.permissions, "subagent", tgt);
                            let mut sel = cur.clone();
                            let id = format!("sa_{}_{tgt}", e.label);
                            if effect_combo(ui, &id, &mut sel, lang) {
                                model::set_rule(&mut a.permissions, "subagent", tgt, sel.as_deref());
                                changed = true;
                            }
                        }

                        let mut base = model::effective_effect(&a.permissions, "subagent", "*");
                        let id = format!("sb_{}", e.label);
                        if effect_combo(ui, &id, &mut base, lang) {
                            model::set_rule(&mut a.permissions, "subagent", "*", base.as_deref());
                            changed = true;
                        }
                        ui.end_row();

                        if changed {
                            commits.push((e.key.clone(), a));
                        }
                    }
                });

            for (key, a) in commits {
                self.commit_agent(&key, a);
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
            self.save_current();
        }
        self.top_bar(ctx);
        let lang = self.lang;
        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (Tab::Agents, "tab.agents"),
                    (Tab::Mcps, "tab.mcps"),
                    (Tab::Skills, "tab.skills"),
                    (Tab::Subagents, "tab.subagents"),
                ] {
                    let selected = self.tab == tab;
                    let text = egui::RichText::new(t(lang, label)).size(15.0);
                    let text = if selected { text.strong() } else { text };
                    if ui.selectable_label(selected, text).clicked() {
                        self.tab = tab;
                    }
                }
            });
            ui.add_space(2.0);
            let hint = match self.tab {
                Tab::Agents => "tab.agents_hint",
                Tab::Mcps => "tab.mcps_hint",
                Tab::Skills => "tab.skills_hint",
                Tab::Subagents => "tab.subagents_hint",
            };
            ui.label(egui::RichText::new(t(lang, hint)).weak().small());
            ui.add_space(4.0);
        });
        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Agents => self.agents_tab(ui),
            Tab::Mcps => self.mcps_tab(ui),
            Tab::Skills => self.skills_tab(ui),
            Tab::Subagents => self.subagents_tab(ui),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_action_options_include_wildcard_builtins_and_mcp_once() {
        let servers = vec![
            "context7".to_string(),
            "my.server".to_string(),
            "context7".to_string(),
        ];
        let options = rule_action_options(&servers);
        assert_eq!(options.first().map(String::as_str), Some("*"));
        for act in RULE_ACTIONS {
            assert!(
                options.iter().any(|o| o == act),
                "missing built-in action {act}"
            );
        }
        assert!(options.iter().any(|o| o == "context7_*"));
        assert!(options.iter().any(|o| o == "my_server_*"));
        let mut unique = options.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), options.len(), "duplicated options");
    }

    #[test]
    fn build_new_rule_rejects_empty_or_unknown_action() {
        let options = rule_action_options(&["context7".to_string()]);
        assert!(build_new_rule("", "*", "allow", &options).is_err());
        // Old V1 names are not in the dropdown.
        assert!(build_new_rule("bash", "*", "allow", &options).is_err());
        assert!(build_new_rule("unknown_action", "*", "allow", &options).is_err());
        assert!(build_new_rule("shell", "", "allow", &options).is_err());
        assert!(build_new_rule("shell", "   ", "allow", &options).is_err());
    }

    #[test]
    fn build_new_rule_accepts_options_and_trims_inputs() {
        let options = rule_action_options(&["context7".to_string()]);
        let rule = build_new_rule(" shell ", " git status * ", "ask", &options).unwrap();
        assert_eq!(rule, Rule::new("shell", "git status *", "ask"));
        let wildcard = build_new_rule("*", "*", "deny", &options).unwrap();
        assert_eq!(wildcard, Rule::new("*", "*", "deny"));
        let mcp = build_new_rule("context7_*", "*", "allow", &options).unwrap();
        assert_eq!(mcp, Rule::new("context7_*", "*", "allow"));
    }

    #[test]
    fn dirty_state_follows_config_changes() {
        let mut config = Config::new();
        let saved = App::snapshot(&config);
        assert!(!App::config_changed(&config, &saved));

        config
            .agents
            .insert("reviewer".into(), Agent::default());
        assert!(App::config_changed(&config, &saved));

        // Saving resets the dirty state.
        let saved = App::snapshot(&config);
        assert!(!App::config_changed(&config, &saved));

        config
            .mcp
            .servers
            .insert("context7".into(), McpServer::default());
        assert!(App::config_changed(&config, &saved));
        let saved = App::snapshot(&config);
        assert!(!App::config_changed(&config, &saved));

        config.agents.get_mut("reviewer").unwrap().description = Some("Reviews code".into());
        assert!(App::config_changed(&config, &saved));
        let saved = App::snapshot(&config);
        assert!(!App::config_changed(&config, &saved));

        config.agents.remove("reviewer");
        assert!(App::config_changed(&config, &saved));
    }
}
