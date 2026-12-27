use crate::i18n::{Lang, f, t};
use crate::model::{self, Config, Rule};
use crate::skills::SkillDoc;
use eframe::egui;
use std::path::PathBuf;

mod agents_tab;
mod disk;
mod mcps_tab;
mod skills_tab;
mod state;
mod subagents_tab;

use state::{AgentsState, McpState, SkillsState};

#[derive(Clone, PartialEq, Eq)]
enum AgentKey {
    Config(String),
    File(PathBuf),
}

struct AgentEntry {
    key: AgentKey,
    label: String,
    id: String,
    agent: model::Agent,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Agents,
    Mcps,
    Skills,
    Subagents,
}

/// Action that waits for the user to save, discard or cancel pending edits.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum PendingChange {
    Load(PathBuf),
    SelectSkill(String),
    CreateSkill(String),
    Restore(String),
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusKind {
    Info,
    Ok,
    Err,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConflictKind {
    Config,
    Skill,
}

/// External change found while saving: disk version and editor version.
#[derive(Clone)]
pub(super) struct Conflict {
    path: PathBuf,
    pub(super) kind: ConflictKind,
    pub(super) disk: Option<String>,
    pub(super) editor: String,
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
    saved_config: Config,
    status: String,
    status_kind: StatusKind,
    tab: Tab,
    lang: Lang,
    // Confirmation of a delete action, keyed by "agent:<id>", "file:<path>" or "mcp:<name>"
    pending_delete: Option<String>,
    agent_edit: AgentsState,
    mcp_edit: McpState,
    skill_edit: SkillsState,
    // Action held until the user decides what to do with unsaved changes.
    pending_change: Option<PendingChange>,
    // Diff shown before writing to disk.
    save_preview: Option<String>,
    // External change that must be confirmed before writing.
    conflict: Option<Conflict>,
    after_save: Option<PendingChange>,
    skill_only: bool,
    restore_preview: Option<(Option<String>, String)>,
    // Schema check results, refreshed only when the configuration or language changes.
    validated_config: Config,
    validated_lang: Lang,
    validation_issues: Vec<(String, String)>,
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
    let resp = ui.add(
        egui::TextEdit::singleline(&mut s)
            .hint_text(hint)
            .desired_width(width),
    );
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
        Self::from_dir(base_dir, lang)
    }

    fn from_dir(base_dir: PathBuf, lang: Lang) -> Self {
        let (path, config, status, status_kind, loaded_path) =
            if base_dir.join("opencode.jsonc").exists() {
                let p = base_dir.join("opencode.jsonc");
                let (c, s, k) = Self::load_config(&p, lang);
                let loaded = if k == StatusKind::Ok {
                    Some(p.clone())
                } else {
                    None
                };
                (p, c, s, k, loaded)
            } else if base_dir.join("opencode.json").exists() {
                let p = base_dir.join("opencode.json");
                let (c, s, k) = Self::load_config(&p, lang);
                let loaded = if k == StatusKind::Ok {
                    Some(p.clone())
                } else {
                    None
                };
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
        let saved_config = config.clone();
        let mut app = App {
            base_dir,
            path_input: path.to_string_lossy().to_string(),
            loaded_path,
            config,
            saved_config,
            status,
            status_kind,
            tab: Tab::Agents,
            lang,
            pending_delete: None,
            agent_edit: AgentsState {
                files: Vec::new(),
                selected: None,
                new_agent: String::new(),
                new_rule_action: String::new(),
                new_rule_resource: "*".into(),
                new_rule_effect: "allow".into(),
            },
            mcp_edit: McpState {
                selected: None,
                new_mcp: String::new(),
                command_text: String::new(),
                command_loaded: String::new(),
                env_text: String::new(),
                headers_text: String::new(),
                oauth_enabled: true,
                loaded: None,
            },
            skill_edit: SkillsState {
                list: Vec::new(),
                selected: None,
                doc: SkillDoc::default(),
                autoinvoke: true,
                loaded: None,
                saved: None,
                disk_raw: None,
                new_id: String::new(),
                new_source: String::new(),
            },
            pending_change: None,
            save_preview: None,
            conflict: None,
            after_save: None,
            skill_only: false,
            restore_preview: None,
            validated_config: Config::default(),
            validated_lang: lang,
            validation_issues: Vec::new(),
        };
        app.refresh_agents();
        app.refresh_skills();
        app
    }

    fn set_status(&mut self, kind: StatusKind, text: impl Into<String>) {
        self.status = text.into();
        self.status_kind = kind;
    }

    /// Run an action now, or ask the user first if there are unsaved changes.
    fn request_change(&mut self, change: PendingChange) {
        if self.has_unsaved() {
            self.pending_change = Some(change);
        } else {
            self.apply_change(change);
        }
    }

    fn apply_change(&mut self, change: PendingChange) {
        match change {
            PendingChange::Load(p) => self.load_path(p, false),
            PendingChange::SelectSkill(id) => {
                self.skill_edit.selected = Some(id);
            }
            PendingChange::CreateSkill(id) => self.create_skill_now(&id),
            PendingChange::Restore(text) => self.preview_restore(text),
            PendingChange::Close => {}
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(change) = self.pending_change.clone() else {
            return;
        };
        let lang = self.lang;
        let mut decision: Option<u8> = None;
        egui::Modal::new(egui::Id::new("pending_change_dialog")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.heading(t(lang, "confirm.unsaved_title"));
            ui.add_space(6.0);
            ui.label(t(lang, "confirm.unsaved_body"));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.button(t(lang, "confirm.save")).clicked() {
                    decision = Some(1);
                }
                if ui.button(t(lang, "confirm.discard")).clicked() {
                    decision = Some(2);
                }
                if ui.button(t(lang, "common.cancel")).clicked() {
                    decision = Some(3);
                }
            });
        });
        match decision {
            Some(1) => {
                self.pending_change = None;
                self.request_save(false, Some(change));
            }
            Some(2) => {
                self.pending_change = None;
                match change {
                    PendingChange::Close => {
                        self.discard_changes();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    other => self.apply_change(other),
                }
            }
            Some(3) => self.pending_change = None,
            _ => {}
        }
    }

    fn finish_save(&mut self, ctx: &egui::Context, approval: Option<&Conflict>) {
        if !self.save_all(approval) {
            return;
        }
        if let Some(change) = self.after_save.take() {
            match change {
                PendingChange::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                other => self.apply_change(other),
            }
        }
    }

    fn save_preview_dialog(&mut self, ctx: &egui::Context) {
        let Some(diff) = self.save_preview.clone() else {
            return;
        };
        let lang = self.lang;
        let mut decision: Option<u8> = None;
        egui::Modal::new(egui::Id::new("save_preview_dialog")).show(ctx, |ui| {
            ui.set_max_width(720.0);
            ui.heading(t(lang, "confirm.save_diff_title"));
            ui.add_space(6.0);
            ui.label(t(lang, "confirm.save_diff_body"));
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(&diff).monospace().small())
                            .wrap_mode(egui::TextWrapMode::Extend),
                    );
                });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button(t(lang, "confirm.save_confirm")).clicked() {
                    decision = Some(1);
                }
                if ui.button(t(lang, "common.cancel")).clicked() {
                    decision = Some(2);
                }
            });
        });
        match decision {
            Some(1) => {
                self.save_preview = None;
                if let Some((expected, text)) = self.restore_preview.take() {
                    self.restore_loaded_backup(expected, text);
                } else {
                    self.finish_save(ctx, None);
                }
            }
            Some(2) => {
                self.save_preview = None;
                self.after_save = None;
                self.restore_preview = None;
            }
            _ => {}
        }
    }

    fn conflict_dialog(&mut self, ctx: &egui::Context) {
        let Some(conflict) = self.conflict.clone() else {
            return;
        };
        let lang = self.lang;
        let mut decision: Option<u8> = None;
        egui::Modal::new(egui::Id::new("conflict_dialog")).show(ctx, |ui| {
            ui.set_max_width(760.0);
            ui.heading(t(lang, "conflict.title"));
            ui.add_space(6.0);
            ui.label(t(lang, "conflict.body"));
            ui.add_space(8.0);
            ui.columns(2, |cols| {
                cols[0].strong(t(lang, "conflict.disk"));
                egui::ScrollArea::vertical()
                    .id_salt("conflict_disk")
                    .max_height(300.0)
                    .show(&mut cols[0], |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    conflict
                                        .disk
                                        .as_deref()
                                        .unwrap_or(t(lang, "conflict.deleted")),
                                )
                                .monospace()
                                .small(),
                            )
                            .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
                cols[1].strong(t(lang, "conflict.editor"));
                egui::ScrollArea::vertical()
                    .id_salt("conflict_editor")
                    .max_height(300.0)
                    .show(&mut cols[1], |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&conflict.editor).monospace().small(),
                            )
                            .wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button(t(lang, "conflict.overwrite")).clicked() {
                    decision = Some(1);
                }
                if ui.button(t(lang, "conflict.reload")).clicked() {
                    decision = Some(2);
                }
                if ui.button(t(lang, "common.cancel")).clicked() {
                    decision = Some(3);
                }
            });
        });
        match decision {
            Some(1) => {
                self.conflict = None;
                self.finish_save(ctx, Some(&conflict));
            }
            Some(2) => {
                self.conflict = None;
                match conflict.kind {
                    ConflictKind::Config => {
                        if let Some(p) = self.loaded_path.clone() {
                            self.load_path(p, true);
                        }
                    }
                    ConflictKind::Skill => self.reload_current_skill(),
                }
            }
            Some(3) => self.conflict = None,
            _ => {}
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
        let mut restore_backup: Option<PathBuf> = None;
        let backups: Vec<PathBuf> = self
            .loaded_path
            .as_ref()
            .map(|p| crate::fsutil::list_backups(p))
            .unwrap_or_default();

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
                    let dirty = self.has_unsaved();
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
                if self.has_unsaved() {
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
            if !self.validation_issues.is_empty() {
                egui::CollapsingHeader::new(
                    egui::RichText::new(f(
                        lang,
                        "top.validation",
                        &[&self.validation_issues.len().to_string()],
                    ))
                    .color(WARN_COLOR)
                    .small(),
                )
                .id_salt("validation_issues")
                .default_open(false)
                .show(ui, |ui| {
                    for (path, msg) in &self.validation_issues {
                        ui.label(
                            egui::RichText::new(format!("{path} — {msg}"))
                                .color(WARN_COLOR)
                                .small(),
                        );
                    }
                });
            }
            egui::CollapsingHeader::new(
                egui::RichText::new(t(lang, "top.file_advanced"))
                    .weak()
                    .small(),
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
                ui.add_space(4.0);
                ui.label(egui::RichText::new(t(lang, "top.backups")).weak().small());
                if backups.is_empty() {
                    ui.label(
                        egui::RichText::new(t(lang, "top.backup_none"))
                            .weak()
                            .small(),
                    );
                }
                for b in &backups {
                    ui.horizontal(|ui| {
                        let name = b
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        ui.label(egui::RichText::new(name).monospace().small());
                        if ui.small_button(t(lang, "top.backup_restore")).clicked() {
                            restore_backup = Some(b.clone());
                        }
                    });
                }
            });
            ui.add_space(6.0);
        });

        if let Some(p) = scope_action {
            self.request_change(PendingChange::Load(p));
        } else if load_now {
            let p = PathBuf::from(self.path_input.trim());
            self.request_change(PendingChange::Load(p));
        }
        if save_now {
            self.request_save(false, None);
        }
        if let Some(b) = restore_backup {
            match Config::load(&b, self.lang) {
                Ok(cfg) => {
                    if let Some(raw) = cfg.disk_raw {
                        self.request_change(PendingChange::Restore(raw));
                    } else {
                        self.set_status(StatusKind::Err, t(self.lang, "conflict.deleted"));
                    }
                }
                Err(e) => self.set_status(StatusKind::Err, e),
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && self.has_unsaved() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.pending_change.is_none()
                && self.save_preview.is_none()
                && self.conflict.is_none()
            {
                self.pending_change = Some(PendingChange::Close);
            }
        }
        if self.pending_change.is_none()
            && self.save_preview.is_none()
            && self.conflict.is_none()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S))
        {
            self.request_save(false, None);
        }
        if self.lang != self.validated_lang || self.config != self.validated_config {
            self.validated_lang = self.lang;
            self.validated_config = self.config.clone();
            self.validation_issues = self.config.validate(self.lang);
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
        self.confirm_dialog(ctx);
        self.save_preview_dialog(ctx);
        self.conflict_dialog(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Agent, McpServer};

    #[test]
    fn pending_edits_and_conflicts_are_scoped() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("occ-state-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("opencode.json");
        fs::write(&path, "{}").unwrap();
        let mut app = App::from_dir(dir.clone(), Lang::all()[0]);
        app.config.default_agent = Some("build".into());
        app.skill_edit.loaded = Some(dir.join("SKILL.md"));
        app.skill_edit.saved = Some((SkillDoc::default(), true));
        app.skill_edit.doc.body = "draft".into();
        app.skill_edit.disk_raw = Some("old".into());
        app.request_change(PendingChange::Restore("{}".into()));
        assert!(matches!(
            app.pending_change.take(),
            Some(PendingChange::Restore(_))
        ));
        app.request_save(true, None);
        assert!(!app.save_preview.take().unwrap().contains("opencode.json"));
        assert!(!app.save_all(None));
        let conflict = app.conflict.take().unwrap();
        assert!(conflict.kind == ConflictKind::Skill && conflict.disk.is_none());
        app.request_save(false, Some(PendingChange::Close));
        assert!(app.save_preview.take().unwrap().contains("opencode.json"));
        fs::remove_file(&path).unwrap();
        assert!(!app.save_all(None));
        let approval = app.conflict.take().unwrap();
        assert!(approval.kind == ConflictKind::Config && approval.disk.is_none());
        fs::write(&path, "{ }").unwrap();
        assert!(!app.save_all(Some(&approval)));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ }");
        app.load_path(path.clone(), true);
        assert!(app.skill_dirty());
        assert_eq!(app.skill_edit.doc.body, "draft");
        app.preview_restore("{}".into());
        let (expected, text) = app.restore_preview.take().unwrap();
        fs::write(&path, "{  }").unwrap();
        app.restore_loaded_backup(expected, text);
        assert_eq!(fs::read_to_string(&path).unwrap(), "{  }");
        assert!(app.restore_preview.is_some());
        fs::remove_dir_all(dir).unwrap();
    }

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
        let saved = config.clone();
        assert!(config == saved);

        config.agents.insert("reviewer".into(), Agent::default());
        assert!(config != saved);

        // Saving resets the dirty state.
        let saved = config.clone();
        assert!(config == saved);

        config
            .mcp
            .servers
            .insert("context7".into(), McpServer::default());
        assert!(config != saved);
        let saved = config.clone();
        assert!(config == saved);

        config.agents.get_mut("reviewer").unwrap().description = Some("Reviews code".into());
        assert!(config != saved);
        let saved = config.clone();
        assert!(config == saved);

        config.agents.remove("reviewer");
        assert!(config != saved);
    }

    #[test]
    fn undo_restores_clean_state_without_serializing() {
        let mut config = Config::new();
        let saved = config.clone();
        config.agents.insert("tmp".into(), Agent::default());
        assert!(config != saved);
        // Undo the edit: the snapshot comparison must say clean again.
        config.agents.remove("tmp");
        assert!(config == saved);
    }
}
