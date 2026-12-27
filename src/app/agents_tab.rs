use crate::i18n::{f, t};
use crate::model::{self, Agent};
use crate::skills::SkillInfo;
use eframe::egui;
use serde_json::Value;

use super::*;

impl App {
    fn add_agent_from_input(&mut self) {
        let lang = self.lang;
        let id = self.agent_edit.new_agent.trim().to_string();
        if id.is_empty() {
            self.set_status(StatusKind::Err, t(lang, "agents.err_id"));
        } else if id.contains(char::is_whitespace) {
            self.set_status(StatusKind::Err, t(lang, "agents.err_space"));
        } else if self.config.agents.contains_key(&id) {
            self.set_status(StatusKind::Err, f(lang, "agents.err_exists", &[&id]));
        } else {
            self.config.agents.insert(id.clone(), Agent::default());
            self.agent_edit.selected = Some(AgentKey::Config(id.clone()));
            self.agent_edit.new_agent.clear();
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
        self.agent_edit.selected = Some(AgentKey::Config(id.to_string()));
        self.set_status(StatusKind::Ok, f(lang, "agents.builtin_added", &[id]));
    }

    pub(super) fn agents_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let mut add_builtin: Option<(&'static str, &'static str)> = None;
        let mut add_builtin_center: Option<(&'static str, &'static str)> = None;

        egui::SidePanel::left("agents_side")
            .resizable(true)
            .default_width(260.0)
            .show_inside(ui, |ui| {
                ui.add_space(8.0);
                ui.strong(t(lang, "agents.title"));
                ui.label(
                    egui::RichText::new(t(lang, "agents.select_hint"))
                        .weak()
                        .small(),
                );
                ui.add_space(6.0);
                let list_h = (ui.available_height() - 190.0).max(120.0);
                egui::ScrollArea::vertical()
                    .max_height(list_h)
                    .show(ui, |ui| {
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
                                ui.label(
                                    egui::RichText::new(t(lang, "agents.group_config"))
                                        .weak()
                                        .small(),
                                );
                            }
                            if !is_cfg && !header_file {
                                header_file = true;
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(t(lang, "agents.group_files"))
                                        .weak()
                                        .small(),
                                );
                            }
                            let label = format!("{}  ·  {}", e.label, mode_label(lang, &mode));
                            if ui
                                .selectable_label(
                                    self.agent_edit.selected.as_ref() == Some(&e.key),
                                    label,
                                )
                                .clicked()
                            {
                                self.agent_edit.selected = Some(e.key);
                            }
                        }
                    });
                ui.separator();
                ui.label(t(lang, "agents.new"));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.agent_edit.new_agent)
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
            let Some(key) = self.agent_edit.selected.clone() else {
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
                        ui.label(egui::RichText::new(t(lang, "agents.none_selected")).weak());
                    }
                });
                return;
            };
            let Some(mut a) = self.find_agent(&key) else {
                self.agent_edit.selected = None;
                return;
            };
            let original = a.clone();
            let is_file = matches!(key, AgentKey::File(_));
            let name = match &key {
                AgentKey::Config(id) => id.clone(),
                AgentKey::File(p) => self
                    .agent_edit
                    .files
                    .iter()
                    .find(|f| &f.path == p)
                    .map(|f| f.id.clone())
                    .unwrap_or_default(),
            };
            let lossy_fields: Option<String> = match &key {
                AgentKey::File(p) => self
                    .agent_edit
                    .files
                    .iter()
                    .find(|f| &f.path == p)
                    .filter(|f| !f.warnings().is_empty())
                    .map(|f| f.warnings().join(", ")),
                AgentKey::Config(_) => None,
            };
            let info_line = match &key {
                AgentKey::Config(_) => t(lang, "agents.info_config").to_string(),
                AgentKey::File(p) => {
                    let fnd = self.agent_edit.files.iter().find(|f| &f.path == p);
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
            let skill_list: Vec<SkillInfo> = self.skill_edit.list.clone();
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
                        opt_text(
                            ui,
                            &mut a.description,
                            t(lang, "agents.description_hint"),
                            420.0,
                        );
                        ui.end_row();

                        ui.label(t(lang, "agents.field.mode"))
                            .on_hover_text(t(lang, "agents.mode_hint"));
                        let mut mode = a.mode.clone().unwrap_or_else(|| "primary".into());
                        if !["primary", "subagent", "all"].contains(&mode.as_str()) {
                            mode = "primary".into();
                        }
                        egui::ComboBox::from_id_salt("agent_mode")
                            .selected_text(mode_label(lang, &mode))
                            .width(230.0)
                            .show_ui(ui, |ui| {
                                for m in ["primary", "subagent", "all"] {
                                    ui.selectable_value(
                                        &mut mode,
                                        m.to_string(),
                                        mode_label(lang, m),
                                    );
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
                        let text =
                            format!("{srv}   ·   {}", f(lang, "agents.mcp_action", &[&action]));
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
                            if effect_combo(ui, &format!("skill_{name}_{}", sk.id), &mut sel, lang)
                            {
                                model::set_rule(
                                    &mut a.permissions,
                                    "skill",
                                    &sk.id,
                                    sel.as_deref(),
                                );
                            }
                        });
                    }
                    ui.label(
                        egui::RichText::new(t(lang, "agents.skills_hint"))
                            .weak()
                            .small(),
                    );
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
                            .selected_text(rule_action_label(
                                lang,
                                &self.agent_edit.new_rule_action,
                            ))
                            .width(190.0)
                            .show_ui(ui, |ui| {
                                for act in &actions {
                                    ui.selectable_value(
                                        &mut self.agent_edit.new_rule_action,
                                        act.clone(),
                                        rule_action_label(lang, act),
                                    );
                                }
                            });
                        ui.add(
                            egui::TextEdit::singleline(&mut self.agent_edit.new_rule_resource)
                                .hint_text(t(lang, "agents.rule_resource_hint"))
                                .desired_width(200.0),
                        );
                        egui::ComboBox::from_id_salt("new_rule_effect")
                            .selected_text(
                                match self.agent_edit.new_rule_effect.as_str() {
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
                                    ui.selectable_value(
                                        &mut self.agent_edit.new_rule_effect,
                                        e.to_string(),
                                        e,
                                    );
                                }
                            });
                        if ui.button(t(lang, "agents.add_rule")).clicked() {
                            match build_new_rule(
                                &self.agent_edit.new_rule_action,
                                &self.agent_edit.new_rule_resource,
                                &self.agent_edit.new_rule_effect,
                                &actions,
                            ) {
                                Ok(rule) => {
                                    a.permissions.push(rule);
                                    self.agent_edit.new_rule_action.clear();
                                    self.agent_edit.new_rule_resource.clear();
                                }
                                Err(()) => {
                                    self.set_status(StatusKind::Err, t(lang, "agents.rule_err"))
                                }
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
                        self.set_status(StatusKind::Info, f(lang, "agents.deleted_config", &[id]));
                    }
                    AgentKey::File(p) => match super::disk::delete_agent_file(p, lang) {
                        Ok(()) => self.set_status(
                            StatusKind::Ok,
                            f(lang, "agents.file_deleted", &[&p.display().to_string()]),
                        ),
                        Err(e) => self.set_status(StatusKind::Err, e),
                    },
                }
                self.agent_edit.selected = None;
                self.refresh_agents();
            } else if a != original {
                self.commit_agent(&key, a);
            }
        });

        if let Some((id, mode)) = add_builtin_center {
            self.add_builtin_agent(id, mode);
        }
    }
}
