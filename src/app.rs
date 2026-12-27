use crate::agents::{self, AgentFile};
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

const BUILTINS: [(&str, &str); 4] = [
    ("build", "primary"),
    ("plan", "primary"),
    ("general", "subagent"),
    ("explore", "subagent"),
];

pub struct App {
    base_dir: PathBuf,
    path_input: String,
    config: Config,
    status: String,
    tab: Tab,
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

fn effect_combo(ui: &mut egui::Ui, id: &str, value: &mut Option<String>) -> bool {
    let before = value.clone();
    let label = match value.as_deref() {
        None => "Heredar",
        Some("allow") => "Permitir",
        Some("ask") => "Preguntar",
        Some("deny") => "Denegar",
        Some(other) => other,
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(118.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "Heredar");
            ui.selectable_value(value, Some("allow".to_string()), "Permitir");
            ui.selectable_value(value, Some("ask".to_string()), "Preguntar");
            ui.selectable_value(value, Some("deny".to_string()), "Denegar");
        });
    *value != before
}

fn opt_bool_combo(ui: &mut egui::Ui, id: &str, value: &mut Option<bool>) {
    let label = match value {
        None => "Por defecto",
        Some(true) => "Sí",
        Some(false) => "No",
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(118.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "Por defecto");
            ui.selectable_value(value, Some(true), "Sí");
            ui.selectable_value(value, Some(false), "No");
        });
}

fn opt_str_combo(ui: &mut egui::Ui, id: &str, value: &mut Option<String>, options: &[&str]) {
    let label = value.clone().unwrap_or_else(|| "Por defecto".to_string());
    egui::ComboBox::from_id_salt(id)
        .selected_text(label)
        .width(118.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "Por defecto");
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
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let base_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let (path, config, status) = if base_dir.join("opencode.jsonc").exists() {
            let p = base_dir.join("opencode.jsonc");
            let (c, s) = Self::load_config(&p);
            (p, c, s)
        } else if base_dir.join("opencode.json").exists() {
            let p = base_dir.join("opencode.json");
            let (c, s) = Self::load_config(&p);
            (p, c, s)
        } else {
            let p = base_dir.join("opencode.jsonc");
            (p, Config::new(), "No existe opencode.jsonc: se creará al guardar.".to_string())
        };
        let mut app = App {
            base_dir,
            path_input: path.to_string_lossy().to_string(),
            config,
            status,
            tab: Tab::Agents,
            agent_files: Vec::new(),
            selected_agent: None,
            new_agent: String::new(),
            new_rule_action: String::new(),
            new_rule_resource: "*".into(),
            new_rule_effect: "allow".into(),
            selected_mcp: None,
            new_mcp: String::new(),
            command_text: String::new(),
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

    fn load_config(path: &Path) -> (Config, String) {
        match Config::load(path) {
            Ok(c) => (c, format!("Config cargada: {}", path.display())),
            Err(e) => (Config::new(), e),
        }
    }

    fn load_path(&mut self, path: PathBuf) {
        let (config, status) = Self::load_config(&path);
        self.config = config;
        self.path_input = path.to_string_lossy().to_string();
        self.status = status;
        self.selected_agent = None;
        self.selected_mcp = None;
        self.mcp_loaded = None;
        self.selected_skill = None;
        self.skill_loaded = None;
        self.refresh_agents();
        self.refresh_skills();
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
        match key {
            AgentKey::Config(id) => {
                if self.config.agents.contains_key(id) {
                    self.config.agents.insert(id.clone(), agent);
                }
            }
            AgentKey::File(path) => {
                if let Some(f) = self.agent_files.iter_mut().find(|f| &f.path == path) {
                    f.agent = agent;
                    match agents::write_agent_file(f) {
                        Ok(true) => self.status = format!("Guardado en {}", f.path.display()),
                        Ok(false) => {}
                        Err(e) => self.status = e,
                    }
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
        self.env_text.clear();
        self.headers_text.clear();
        self.oauth_enabled = true;
        if let Some(name) = &self.selected_mcp {
            if let Some(s) = self.config.mcp.servers.get(name) {
                self.command_text = s.command.as_ref().map(|c| c.join(" ")).unwrap_or_default();
                self.env_text = model::format_kv(&s.environment);
                self.headers_text = model::format_kv(&s.headers);
                self.oauth_enabled = !matches!(s.oauth, Some(Value::Bool(false)));
            }
        }
        self.mcp_loaded = self.selected_mcp.clone();
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.heading("OpenCode Configurator");
                ui.separator();
                if ui.button("Proyecto").on_hover_text("Editar ./opencode.jsonc").clicked() {
                    let p = self.base_dir.join("opencode.jsonc");
                    self.load_path(p);
                }
                if ui
                    .button("Global")
                    .on_hover_text("Editar ~/.config/opencode/opencode.jsonc")
                    .clicked()
                {
                    let dir = model::global_config_dir();
                    let p = if dir.join("opencode.jsonc").exists() || !dir.join("opencode.json").exists() {
                        dir.join("opencode.jsonc")
                    } else {
                        dir.join("opencode.json")
                    };
                    self.load_path(p);
                }
                ui.label("Archivo:");
                ui.add(egui::TextEdit::singleline(&mut self.path_input).desired_width(380.0));
                if ui.button("Cargar").clicked() {
                    let p = PathBuf::from(self.path_input.trim());
                    self.load_path(p);
                }
                if ui.button("💾 Guardar").clicked() {
                    let p = PathBuf::from(self.path_input.trim());
                    if p.as_os_str().is_empty() {
                        self.status = "Escribe una ruta de archivo.".into();
                    } else {
                        match self.config.save(&p) {
                            Ok(()) => self.status = format!("Guardado en {}", p.display()),
                            Err(e) => self.status = e,
                        }
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&self.status).weak());
            });
            ui.add_space(4.0);
        });
    }

    fn agents_tab(&mut self, ui: &mut egui::Ui) {
        egui::SidePanel::left("agents_side")
            .resizable(true)
            .default_width(240.0)
            .show_inside(ui, |ui| {
                ui.add_space(6.0);
                ui.strong("Agentes");
                ui.label(egui::RichText::new("Selecciona uno para editarlo.").weak().small());
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    let entries = self.agent_entries();
                    if entries.is_empty() {
                        ui.label(egui::RichText::new("Aún no hay agentes.").weak());
                    }
                    let mut header_cfg = false;
                    let mut header_file = false;
                    for e in entries {
                        let mode = e.agent.mode.clone().unwrap_or_else(|| "primary".into());
                        let is_cfg = matches!(e.key, AgentKey::Config(_));
                        if is_cfg && !header_cfg {
                            header_cfg = true;
                            ui.label(egui::RichText::new("En el JSON de configuración").weak().small());
                        }
                        if !is_cfg && !header_file {
                            header_file = true;
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("Archivos Markdown (agent/ y agents/)").weak().small(),
                            );
                        }
                        let label = format!("{}  ({mode})", e.label);
                        if ui
                            .selectable_label(self.selected_agent.as_ref() == Some(&e.key), label)
                            .clicked()
                        {
                            self.selected_agent = Some(e.key);
                        }
                    }
                });
                ui.separator();
                ui.label("Nuevo agente");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_agent)
                            .hint_text("ej: reviewer")
                            .desired_width(130.0),
                    );
                    if ui.button("Añadir").clicked() {
                        let id = self.new_agent.trim().to_string();
                        if id.is_empty() {
                            self.status = "Escribe un ID para el agente.".into();
                        } else if id.contains(char::is_whitespace) {
                            self.status = "El ID no puede tener espacios.".into();
                        } else if self.config.agents.contains_key(&id) {
                            self.status = format!("El agente '{id}' ya existe.");
                        } else {
                            self.config.agents.insert(id.clone(), Agent::default());
                            self.selected_agent = Some(AgentKey::Config(id.clone()));
                            self.new_agent.clear();
                            self.status = format!("Agente '{id}' añadido.");
                        }
                    }
                });
                ui.add_space(8.0);
                ui.label("Añadir agente integrado:");
                ui.horizontal_wrapped(|ui| {
                    for (id, mode) in BUILTINS {
                        if !self.config.agents.contains_key(id) && ui.button(id).clicked() {
                            let a = Agent {
                                mode: Some(mode.to_string()),
                                ..Default::default()
                            };
                            self.config.agents.insert(id.to_string(), a);
                            self.selected_agent = Some(AgentKey::Config(id.to_string()));
                            self.status = format!("Agente integrado '{id}' añadido para sobrescribir.");
                        }
                    }
                });
            });

        egui::CentralPanel::default().show_inside(ui, |ui| {
            let Some(key) = self.selected_agent.clone() else {
                ui.centered_and_justified(|ui| {
                    ui.label("Selecciona un agente o añade uno nuevo.");
                });
                return;
            };
            let Some(mut a) = self.find_agent(&key) else {
                self.selected_agent = None;
                return;
            };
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
            let info_line = match &key {
                AgentKey::Config(id) => format!(
                    "Se guarda en agents.{id} de opencode.json. Los cambios se escriben al elegir Guardar."
                ),
                AgentKey::File(p) => {
                    let f = self.agent_files.iter().find(|f| &f.path == p);
                    let (source, path_id) = f
                        .map(|f| (f.source.clone(), f.path_id.clone()))
                        .unwrap_or_default();
                    format!(
                        "Archivo Markdown ({source}): {}  ·  ID de archivo: {path_id}. Los cambios se guardan en el archivo al instante. El prompt de sistema se guarda como cuerpo del archivo.",
                        p.display()
                    )
                }
            };
            let servers: Vec<String> = self.config.mcp.servers.keys().cloned().collect();
            let skill_list: Vec<SkillInfo> = self.skills.clone();
            let mut delete_agent = false;

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(&name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Eliminar agente").clicked() {
                            delete_agent = true;
                        }
                    });
                });
                ui.label(egui::RichText::new(info_line).weak().small());
                ui.separator();

                egui::Grid::new("agent_basic")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Descripción");
                        opt_text(ui, &mut a.description, "Para qué sirve (clave en subagentes)", 420.0);
                        ui.end_row();

                        ui.label("Modo");
                        let mut mode = a.mode.clone().unwrap_or_else(|| "primary".into());
                        if !["primary", "subagent", "all"].contains(&mode.as_str()) {
                            mode = "primary".into();
                        }
                        egui::ComboBox::from_id_salt("agent_mode")
                            .selected_text(&mode)
                            .width(130.0)
                            .show_ui(ui, |ui| {
                                for m in ["primary", "subagent", "all"] {
                                    ui.selectable_value(&mut mode, m.to_string(), m);
                                }
                            });
                        a.mode = Some(mode);
                        ui.end_row();

                        ui.label("Modelo");
                        let mut model_text = match &a.model {
                            None => String::new(),
                            Some(Value::String(s)) => s.clone(),
                            Some(other) => other.to_string(),
                        };
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut model_text)
                                .hint_text("provider/model#variant (vacío = heredar)")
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

                        ui.label("Color");
                        opt_text(ui, &mut a.color, "#ff6b6b", 140.0);
                        ui.end_row();

                        ui.label("Pasos máximos");
                        let mut steps_on = a.steps.is_some();
                        let mut steps = a.steps.unwrap_or(8);
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut steps_on, "").changed() {
                                a.steps = if steps_on { Some(steps) } else { None };
                            }
                            if ui
                                .add_enabled(steps_on, egui::DragValue::new(&mut steps).range(1..=200))
                                .changed()
                                && steps_on
                            {
                                a.steps = Some(steps);
                            }
                        });
                        ui.end_row();

                        ui.label("Oculto");
                        let mut hidden = a.hidden.unwrap_or(false);
                        if ui.checkbox(&mut hidden, "No mostrar en listados ni catálogo de subagentes").changed() {
                            a.hidden = if hidden { Some(true) } else { None };
                        }
                        ui.end_row();

                        ui.label("Desactivado");
                        let mut disabled = a.disabled.unwrap_or(false);
                        if ui.checkbox(&mut disabled, "Desactivar este agente").changed() {
                            a.disabled = if disabled { Some(true) } else { None };
                        }
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.label(if is_file {
                    "Prompt de sistema (cuerpo del archivo Markdown)"
                } else {
                    "Prompt de sistema"
                });
                opt_multiline(ui, &mut a.system, 7, "Instrucciones propias del agente...");

                ui.add_space(10.0);
                ui.collapsing("MCPs que puede usar", |ui| {
                    if servers.is_empty() {
                        ui.label(egui::RichText::new("No hay servidores MCP. Añádelos en la pestaña MCPs.").weak());
                    }
                    for srv in &servers {
                        let action = model::mcp_action(srv);
                        let mut allowed = model::agent_can_use_mcp(&a, srv);
                        if ui
                            .checkbox(&mut allowed, format!("{srv}   (acción: {action})"))
                            .on_hover_text("Desmarcar añade una regla deny para las herramientas de este servidor.")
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

                ui.collapsing("Skills permitidas", |ui| {
                    if skill_list.is_empty() {
                        ui.label(
                            egui::RichText::new(
                                "No se encontraron skills. Crea una o añade fuentes en la pestaña Skills.",
                            )
                            .weak(),
                        );
                    }
                    for sk in &skill_list {
                        let cur = model::effective_effect(&a.permissions, "skill", &sk.id);
                        let mut sel = cur.clone();
                        ui.horizontal(|ui| {
                            ui.label(format!("{}  ({})", sk.id, sk.name));
                            if effect_combo(ui, &format!("skill_{name}_{}", sk.id), &mut sel) {
                                model::set_rule(&mut a.permissions, "skill", &sk.id, sel.as_deref());
                            }
                        });
                    }
                    ui.label(
                        egui::RichText::new("Heredar no añade regla. Denegar oculta la skill a este agente.")
                            .weak()
                            .small(),
                    );
                });

                ui.collapsing("Todas las reglas de permisos del agente", |ui| {
                    let rules = a.permissions.clone();
                    if rules.is_empty() {
                        ui.label(egui::RichText::new("Sin reglas propias.").weak());
                    }
                    let mut remove: Option<usize> = None;
                    egui::Grid::new("rules_grid")
                        .num_columns(4)
                        .striped(true)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong("Acción");
                            ui.strong("Recurso");
                            ui.strong("Efecto");
                            ui.strong("");
                            ui.end_row();
                            for (i, r) in rules.iter().enumerate() {
                                ui.monospace(&r.action);
                                ui.monospace(&r.resource);
                                ui.monospace(&r.effect);
                                if ui.small_button("Quitar").clicked() {
                                    remove = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                    if let Some(i) = remove {
                        a.permissions.remove(i);
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_rule_action)
                                .hint_text("acción (shell, edit, subagent...)")
                                .desired_width(190.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_rule_resource)
                                .hint_text("recurso (*, git status *, reviewer)")
                                .desired_width(200.0),
                        );
                        egui::ComboBox::from_id_salt("new_rule_effect")
                            .selected_text(&self.new_rule_effect)
                            .width(90.0)
                            .show_ui(ui, |ui| {
                                for e in ["allow", "ask", "deny"] {
                                    ui.selectable_value(&mut self.new_rule_effect, e.to_string(), e);
                                }
                            });
                        if ui.button("Añadir regla").clicked() {
                            let action = self.new_rule_action.trim().to_string();
                            let resource = self.new_rule_resource.trim().to_string();
                            if action.is_empty() || resource.is_empty() {
                                self.status = "La regla necesita acción y recurso.".into();
                            } else {
                                a.permissions.push(Rule::new(action, resource, self.new_rule_effect.clone()));
                                self.new_rule_action.clear();
                            }
                        }
                    });
                    ui.label(
                        egui::RichText::new("La última regla que coincide gana; las reglas nuevas se añaden al final.")
                            .weak()
                            .small(),
                    );
                });

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Los subagentes que puede lanzar este agente se configuran en la pestaña Subagentes.")
                        .weak()
                        .small(),
                );
            });

            if delete_agent {
                match &key {
                    AgentKey::Config(id) => {
                        self.config.agents.remove(id);
                        self.status = format!("Agente '{id}' eliminado del JSON. Guarda para aplicar.");
                    }
                    AgentKey::File(p) => match fs::remove_file(p) {
                        Ok(()) => self.status = format!("Archivo eliminado: {}", p.display()),
                        Err(e) => self.status = format!("No se pudo eliminar {}: {e}", p.display()),
                    },
                }
                self.selected_agent = None;
                self.refresh_agents();
            } else {
                self.commit_agent(&key, a);
            }
        });
    }

    fn mcps_tab(&mut self, ui: &mut egui::Ui) {
        self.sync_mcp_buffers();
        egui::SidePanel::left("mcp_side")
            .resizable(true)
            .default_width(240.0)
            .show_inside(ui, |ui| {
                ui.add_space(6.0);
                ui.strong("Servidores MCP");
                ui.label(egui::RichText::new("Se guardan en mcp.servers.<nombre>.").weak().small());
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    let names: Vec<String> = self.config.mcp.servers.keys().cloned().collect();
                    if names.is_empty() {
                        ui.label(egui::RichText::new("Aún no hay servidores.").weak());
                    }
                    for name in names {
                        let s = &self.config.mcp.servers[&name];
                        let flag = if s.disabled == Some(true) { " · desactivado" } else { "" };
                        let label = format!("{name}  ({}){flag}", s.kind);
                        if ui
                            .selectable_label(self.selected_mcp.as_deref() == Some(name.as_str()), label)
                            .clicked()
                        {
                            self.selected_mcp = Some(name);
                        }
                    }
                });
                ui.separator();
                ui.label("Nuevo servidor");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_mcp)
                            .hint_text("ej: context7")
                            .desired_width(130.0),
                    );
                    if ui.button("Añadir").clicked() {
                        let id = self.new_mcp.trim().to_string();
                        if id.is_empty() {
                            self.status = "Escribe un nombre para el servidor.".into();
                        } else if id.contains(char::is_whitespace) {
                            self.status = "El nombre no puede tener espacios.".into();
                        } else if self.config.mcp.servers.contains_key(&id) {
                            self.status = format!("El servidor '{id}' ya existe.");
                        } else {
                            self.config.mcp.servers.insert(id.clone(), McpServer::default());
                            self.selected_mcp = Some(id.clone());
                            self.mcp_loaded = None;
                            self.new_mcp.clear();
                            self.status = format!("Servidor '{id}' añadido (local).");
                        }
                    }
                });
            });

        egui::CentralPanel::default().show_inside(ui, |ui| {
            let Some(name) = self.selected_mcp.clone() else {
                ui.centered_and_justified(|ui| {
                    ui.label("Selecciona un servidor MCP o añade uno nuevo.");
                });
                return;
            };
            let Some(mut s) = self.config.mcp.servers.get(&name).cloned() else {
                self.selected_mcp = None;
                return;
            };
            let server_names: Vec<String> = self.config.mcp.servers.keys().cloned().collect();
            let mut delete_server = false;

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(&name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Eliminar servidor").clicked() {
                            delete_server = true;
                        }
                    });
                });
                ui.separator();

                egui::Grid::new("mcp_basic")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Tipo");
                        let mut kind = s.kind.clone();
                        egui::ComboBox::from_id_salt("mcp_kind")
                            .selected_text(&kind)
                            .width(130.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut kind, "local".to_string(), "local");
                                ui.selectable_value(&mut kind, "remote".to_string(), "remote");
                            });
                        if kind != s.kind {
                            if kind == "remote" {
                                s.command = None;
                                s.cwd = None;
                                s.environment.clear();
                                self.command_text.clear();
                                self.env_text.clear();
                            } else {
                                s.url = None;
                                s.headers.clear();
                                s.oauth = None;
                                self.headers_text.clear();
                                self.oauth_enabled = true;
                            }
                            s.kind = kind;
                        }
                        ui.end_row();

                        if s.kind == "remote" {
                            ui.label("URL");
                            opt_text(ui, &mut s.url, "https://mcp.example.com/mcp", 420.0);
                            ui.end_row();

                            ui.label("Cabeceras");
                            ui.add(
                                egui::TextEdit::multiline(&mut self.headers_text)
                                    .hint_text("Authorization=Bearer {env:MCP_API_KEY}")
                                    .desired_rows(3)
                                    .desired_width(420.0)
                                    .font(egui::TextStyle::Monospace),
                            );
                            s.headers = model::parse_kv(&self.headers_text);
                            ui.end_row();

                            ui.label("OAuth");
                            if ui
                                .checkbox(&mut self.oauth_enabled, "Usar OAuth (desmarcar escribe oauth: false)")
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
                            ui.label("Comando");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.command_text)
                                    .hint_text("npx -y @modelcontextprotocol/server-everything")
                                    .desired_width(420.0)
                                    .font(egui::TextStyle::Monospace),
                            );
                            let args = model::split_command(&self.command_text);
                            s.command = if args.is_empty() { None } else { Some(args) };
                            ui.end_row();

                            ui.label("Directorio (cwd)");
                            opt_text(ui, &mut s.cwd, ".", 420.0);
                            ui.end_row();

                            ui.label("Entorno");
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

                        ui.label("Desactivado");
                        let mut disabled = s.disabled == Some(true);
                        if ui.checkbox(&mut disabled, "No conectar (disabled: true)").changed() {
                            s.disabled = if disabled { Some(true) } else { None };
                        }
                        ui.end_row();

                        ui.label("Code Mode");
                        opt_bool_combo(ui, "mcp_codemode", &mut s.codemode);
                        ui.end_row();

                        ui.label("Pool");
                        opt_bool_combo(ui, "mcp_pool", &mut s.pool);
                        ui.end_row();

                        ui.label("Protocolo");
                        opt_str_combo(ui, "mcp_protocol", &mut s.protocol, &["auto", "legacy", "2026-07-28"]);
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.label(egui::RichText::new("Uso por agente").strong());
                if server_names.len() > 1 || self.config.agents.is_empty() {
                    ui.label(
                        egui::RichText::new(
                            "Marca o desmarca cada servidor en la pestaña Agentes para limitar qué agente puede usar cada MCP.",
                        )
                        .weak()
                        .small(),
                    );
                }
                ui.label(
                    egui::RichText::new("Usa {env:VARIABLE} para secretos; no escribas claves en el archivo.")
                        .weak()
                        .small(),
                );
            });

            if delete_server {
                self.config.mcp.servers.remove(&name);
                self.selected_mcp = None;
                self.mcp_loaded = None;
                self.status = format!("Servidor '{name}' eliminado.");
            } else if self.config.mcp.servers.contains_key(&name) {
                self.config.mcp.servers.insert(name, s);
            }
        });
    }

    fn skills_tab(&mut self, ui: &mut egui::Ui) {
        let mut refresh = false;
        egui::SidePanel::left("skills_side")
            .resizable(true)
            .default_width(300.0)
            .show_inside(ui, |ui| {
                ui.add_space(6.0);
                ui.strong("Skills encontradas");
                ui.label(
                    egui::RichText::new("Busca en ~/.config/opencode/skills, .opencode/skills y las fuentes de config.")
                        .weak()
                        .small(),
                );
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    if self.skills.is_empty() {
                        ui.label(egui::RichText::new("No se encontraron skills.").weak());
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
                ui.strong("Fuentes en skills[]");
                let mut remove_idx = None;
                for (i, src) in self.config.skills.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(src);
                        if ui.small_button("Quitar").clicked() {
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
                            .hint_text("./team-skills o https://...")
                            .desired_width(190.0),
                    );
                    if ui.button("Añadir").clicked() {
                        let src = self.new_source.trim().to_string();
                        if src.is_empty() {
                            self.status = "Escribe una ruta o URL.".into();
                        } else if self.config.skills.contains(&src) {
                            self.status = "Esa fuente ya existe.".into();
                        } else {
                            self.config.skills.push(src);
                            self.new_source.clear();
                            refresh = true;
                        }
                    }
                });
                ui.separator();
                ui.strong("Crear skill nueva");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_skill_id)
                            .hint_text("ej: git-release")
                            .desired_width(130.0),
                    );
                    if ui.button("Crear").clicked() {
                        let id = self.new_skill_id.trim().to_string();
                        let doc = SkillDoc {
                            name: id.clone(),
                            description: String::new(),
                            body: String::new(),
                        };
                        match skills::create_skill(&self.base_dir, &id, &doc, true) {
                            Ok(path) => {
                                self.status = format!("Skill creada: {}", path.display());
                                self.new_skill_id.clear();
                                self.selected_skill = Some(id);
                                self.skill_loaded = None;
                                refresh = true;
                            }
                            Err(e) => self.status = e,
                        }
                    }
                });
                ui.label(egui::RichText::new("Se crea en .opencode/skills/<id>/SKILL.md").weak().small());
            });

        if refresh {
            self.refresh_skills();
        }

        egui::CentralPanel::default().show_inside(ui, |ui| {
            let Some(id) = self.selected_skill.clone() else {
                ui.centered_and_justified(|ui| {
                    ui.label("Selecciona una skill para editarla o crea una nueva.");
                });
                return;
            };
            let Some(info) = self.skills.iter().find(|s| s.id == id).cloned() else {
                self.selected_skill = None;
                return;
            };
            if self.skill_loaded.as_deref() != Some(info.path.as_path()) {
                match skills::read_skill(&info.path) {
                    Ok((doc, autoinvoke)) => {
                        self.skill_doc = doc;
                        self.skill_autoinvoke = autoinvoke;
                    }
                    Err(e) => {
                        self.skill_doc = SkillDoc::default();
                        self.status = e;
                    }
                }
                self.skill_loaded = Some(info.path.clone());
            }

            egui::ScrollArea::vertical().show(ui, |ui| {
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
                        ui.label("Nombre");
                        ui.add(egui::TextEdit::singleline(&mut self.skill_doc.name).desired_width(420.0));
                        ui.end_row();
                        ui.label("Descripción");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.skill_doc.description)
                                .hint_text("Cuándo usarla; la ve el modelo")
                                .desired_width(420.0),
                        );
                        ui.end_row();
                    });
                ui.checkbox(
                    &mut self.skill_autoinvoke,
                    "Autoinvocar: mostrar la skill al modelo en su lista disponible",
                );
                ui.add_space(8.0);
                ui.label("Instrucciones (cuerpo de SKILL.md)");
                ui.add(
                    egui::TextEdit::multiline(&mut self.skill_doc.body)
                        .desired_rows(18)
                        .desired_width(f32::INFINITY)
                        .font(egui::TextStyle::Monospace),
                );
                ui.add_space(8.0);
                if ui.button("💾 Guardar skill").clicked() {
                    let text = skills::render_skill(&self.skill_doc, self.skill_autoinvoke);
                    match fs::write(&info.path, text) {
                        Ok(()) => {
                            self.status = format!("Skill guardada: {}", info.path.display());
                            self.skill_loaded = None;
                        }
                        Err(e) => self.status = format!("No se pudo guardar: {e}"),
                    }
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "El permiso de cada skill por agente se ajusta en la pestaña Agentes.",
                    )
                    .weak()
                    .small(),
                );
            });
        });
    }

    fn subagents_tab(&mut self, ui: &mut egui::Ui) {
        let entries = self.agent_entries();
        let mut targets: Vec<String> = Vec::new();
        for e in &entries {
            if matches!(e.agent.mode.as_deref(), Some("subagent" | "all")) && !targets.contains(&e.id) {
                targets.push(e.id.clone());
            }
        }

        egui::ScrollArea::both().show(ui, |ui| {
            ui.add_space(6.0);
            ui.strong("Subagentes que puede lanzar cada agente");
            ui.label(
                egui::RichText::new(
                    "Incluye agentes del JSON y archivos Markdown. Cada celda añade una regla 'subagent' con el ID del subagente. 'Base' aplica a todos (recurso *). La última regla que coincide gana. Con permisos propios, el hijo usa sus reglas, no las del padre. Los cambios en archivos Markdown se guardan al instante.",
                )
                .weak()
                .small(),
            );
            ui.add_space(8.0);

            if entries.is_empty() {
                ui.label("No hay agentes. Crea uno en la pestaña Agentes o revisa tu configuración.");
                return;
            }
            if targets.is_empty() {
                ui.label(
                    egui::RichText::new(
                        "No hay agentes con modo 'subagent' o 'all'. Cambia el modo de un agente para poder controlarlo aquí.",
                    )
                    .weak(),
                );
                return;
            }

            let mut commits: Vec<(AgentKey, Agent)> = Vec::new();
            egui::Grid::new("subagent_matrix")
                .striped(true)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.strong("Agente padre");
                    for t in &targets {
                        ui.strong(t);
                    }
                    ui.strong("Base (todos)");
                    ui.end_row();

                    for e in &entries {
                        let mut a = e.agent.clone();
                        let mut changed = false;
                        ui.label(&e.label);

                        for t in &targets {
                            let cur = model::effective_effect(&a.permissions, "subagent", t);
                            let mut sel = cur.clone();
                            let id = format!("sa_{}_{t}", e.label);
                            if effect_combo(ui, &id, &mut sel) {
                                model::set_rule(&mut a.permissions, "subagent", t, sel.as_deref());
                                changed = true;
                            }
                        }

                        let mut base = model::effective_effect(&a.permissions, "subagent", "*");
                        let id = format!("sb_{}", e.label);
                        if effect_combo(ui, &id, &mut base) {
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

            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(
                    "Consejo: para denegar todos y permitir solo 'reviewer', pon 'Base' en Denegar y 'reviewer' en Permitir. Los integrados 'general' y 'explore' existen aunque no estén en la tabla; usa el campo de reglas del agente padre para controlarlos.",
                )
                .weak()
                .small(),
            );
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.top_bar(ctx);
        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Agents, "Agentes");
                ui.selectable_value(&mut self.tab, Tab::Mcps, "MCPs");
                ui.selectable_value(&mut self.tab, Tab::Skills, "Skills");
                ui.selectable_value(&mut self.tab, Tab::Subagents, "Subagentes");
            });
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
