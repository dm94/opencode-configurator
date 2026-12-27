use crate::i18n::{f, t};
use crate::model::{self, McpServer};
use eframe::egui;
use serde_json::Value;

use super::*;

impl App {
    fn sync_mcp_buffers(&mut self) {
        if self.mcp_edit.loaded == self.mcp_edit.selected {
            return;
        }
        self.mcp_edit.command_text.clear();
        self.mcp_edit.command_loaded.clear();
        self.mcp_edit.env_text.clear();
        self.mcp_edit.headers_text.clear();
        self.mcp_edit.oauth_enabled = true;
        if let Some(name) = &self.mcp_edit.selected
            && let Some(s) = self.config.mcp.servers.get(name)
        {
            self.mcp_edit.command_text = s
                .command
                .as_deref()
                .map(model::join_command)
                .unwrap_or_default();
            self.mcp_edit.env_text = model::format_kv(&s.environment);
            self.mcp_edit.headers_text = model::format_kv(&s.headers);
            self.mcp_edit.oauth_enabled = !matches!(s.oauth, Some(Value::Bool(false)));
        }
        self.mcp_edit.command_loaded = self.mcp_edit.command_text.clone();
        self.mcp_edit.loaded = self.mcp_edit.selected.clone();
    }

    fn add_mcp_from_input(&mut self) {
        let lang = self.lang;
        let id = self.mcp_edit.new_mcp.trim().to_string();
        if id.is_empty() {
            self.set_status(StatusKind::Err, t(lang, "mcp.err_name"));
        } else if id.contains(char::is_whitespace) {
            self.set_status(StatusKind::Err, t(lang, "mcp.err_space"));
        } else if self.config.mcp.servers.contains_key(&id) {
            self.set_status(StatusKind::Err, f(lang, "mcp.err_exists", &[&id]));
        } else {
            self.config
                .mcp
                .servers
                .insert(id.clone(), McpServer::default());
            self.mcp_edit.selected = Some(id.clone());
            self.mcp_edit.loaded = None;
            self.mcp_edit.new_mcp.clear();
            self.set_status(StatusKind::Ok, f(lang, "mcp.added", &[&id]));
        }
    }

    pub(super) fn mcps_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        self.sync_mcp_buffers();
        egui::SidePanel::left("mcp_side")
            .resizable(true)
            .default_width(260.0)
            .show_inside(ui, |ui| {
                ui.add_space(8.0);
                ui.strong(t(lang, "mcp.title"));
                ui.label(
                    egui::RichText::new(t(lang, "mcp.store_hint"))
                        .weak()
                        .small(),
                );
                ui.add_space(6.0);
                let list_h = (ui.available_height() - 110.0).max(120.0);
                egui::ScrollArea::vertical()
                    .max_height(list_h)
                    .show(ui, |ui| {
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
                            let label =
                                format!("{name}  ·  {}{flag}", mcp_kind_label(lang, &s.kind));
                            if ui
                                .selectable_label(
                                    self.mcp_edit.selected.as_deref() == Some(name.as_str()),
                                    label,
                                )
                                .clicked()
                            {
                                self.mcp_edit.selected = Some(name);
                            }
                        }
                    });
                ui.separator();
                ui.label(t(lang, "mcp.new"));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.mcp_edit.new_mcp)
                            .hint_text(t(lang, "mcp.new_hint"))
                            .desired_width(140.0),
                    );
                    if ui.button(t(lang, "common.add")).clicked() {
                        self.add_mcp_from_input();
                    }
                });
            });

        egui::CentralPanel::default().show_inside(ui, |ui| {
            let Some(name) = self.mcp_edit.selected.clone() else {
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
                self.mcp_edit.selected = None;
                return;
            };
            let server_names: Vec<String> = self.config.mcp.servers.keys().cloned().collect();
            let users: Vec<String> = self
                .agent_entries()
                .iter()
                .filter(|e| {
                    e.agent.disabled != Some(true) && model::agent_can_use_mcp(&e.agent, &name)
                })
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
                                self.mcp_edit.command_text.clear();
                                self.mcp_edit.command_loaded.clear();
                                self.mcp_edit.env_text.clear();
                            } else {
                                s.url = None;
                                s.headers.clear();
                                s.oauth = None;
                                self.mcp_edit.command_text.clear();
                                self.mcp_edit.command_loaded.clear();
                                self.mcp_edit.headers_text.clear();
                                self.mcp_edit.oauth_enabled = true;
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
                                egui::TextEdit::multiline(&mut self.mcp_edit.headers_text)
                                    .hint_text("Authorization=Bearer {env:MCP_API_KEY}")
                                    .desired_rows(3)
                                    .desired_width(420.0)
                                    .font(egui::TextStyle::Monospace),
                            );
                            s.headers = model::parse_kv(&self.mcp_edit.headers_text);
                            ui.end_row();

                            ui.label(t(lang, "mcp.field.oauth"));
                            if ui
                                .checkbox(
                                    &mut self.mcp_edit.oauth_enabled,
                                    t(lang, "mcp.oauth_hint"),
                                )
                                .changed()
                            {
                                if self.mcp_edit.oauth_enabled {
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
                                egui::TextEdit::singleline(&mut self.mcp_edit.command_text)
                                    .hint_text("npx -y @modelcontextprotocol/server-everything")
                                    .desired_width(420.0)
                                    .font(egui::TextStyle::Monospace),
                            );
                            if self.mcp_edit.command_text != self.mcp_edit.command_loaded {
                                let args = model::split_command(&self.mcp_edit.command_text);
                                s.command = if args.is_empty() { None } else { Some(args) };
                                self.mcp_edit.command_loaded = self.mcp_edit.command_text.clone();
                            }
                            ui.end_row();

                            ui.label(t(lang, "mcp.field.cwd"));
                            opt_text(ui, &mut s.cwd, ".", 420.0);
                            ui.end_row();

                            ui.label(t(lang, "mcp.field.env"));
                            ui.add(
                                egui::TextEdit::multiline(&mut self.mcp_edit.env_text)
                                    .hint_text("LOG_LEVEL=info\nMCP_API_KEY={env:MCP_API_KEY}")
                                    .desired_rows(3)
                                    .desired_width(420.0)
                                    .font(egui::TextStyle::Monospace),
                            );
                            s.environment = model::parse_kv(&self.mcp_edit.env_text);
                            ui.end_row();
                        }

                        ui.label(t(lang, "mcp.field.disabled"));
                        let mut disabled = s.disabled == Some(true);
                        if ui
                            .checkbox(&mut disabled, t(lang, "mcp.disabled_hint"))
                            .changed()
                        {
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
                    ui.label(
                        egui::RichText::new(t(lang, "mcp.used_by_none"))
                            .weak()
                            .small(),
                    );
                } else {
                    ui.label(
                        egui::RichText::new(f(lang, "mcp.used_by", &[&users.join(", ")])).small(),
                    );
                }
                if server_names.len() > 1 || self.config.agents.is_empty() {
                    ui.label(
                        egui::RichText::new(t(lang, "mcp.usage_hint"))
                            .weak()
                            .small(),
                    );
                }
                ui.label(
                    egui::RichText::new(t(lang, "mcp.secret_hint"))
                        .weak()
                        .small(),
                );
            });

            if delete_server {
                self.pending_delete = None;
                self.config.mcp.servers.remove(&name);
                self.mcp_edit.selected = None;
                self.mcp_edit.loaded = None;
                self.set_status(StatusKind::Info, f(lang, "mcp.deleted", &[&name]));
            } else if self.config.mcp.servers.contains_key(&name) {
                self.config.mcp.servers.insert(name, s);
            }
        });
    }
}
