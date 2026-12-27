use crate::i18n::{f, t};
use crate::skills::{self, SkillDoc};
use eframe::egui;

use super::*;

impl App {
    pub(super) fn skills_tab(&mut self, ui: &mut egui::Ui) {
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
                    if self.skill_edit.list.is_empty() {
                        ui.label(egui::RichText::new(t(lang, "skills.empty")).weak());
                    }
                    for sk in &self.skill_edit.list {
                        let label = format!("{}  —  {}", sk.id, sk.source);
                        if ui
                            .selectable_label(self.skill_edit.selected.as_deref() == Some(sk.id.as_str()), label)
                            .clicked()
                        {
                            self.skill_edit.selected = Some(sk.id.clone());
                        }
                    }
                });
                ui.separator();
                ui.strong(t(lang, "skills.create"));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.skill_edit.new_id)
                            .hint_text(t(lang, "skills.create_hint"))
                            .desired_width(140.0),
                    );
                    if ui.button(t(lang, "skills.create_btn")).clicked() {
                        let id = self.skill_edit.new_id.trim().to_string();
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
                                egui::TextEdit::singleline(&mut self.skill_edit.new_source)
                                    .hint_text(t(lang, "skills.source_hint"))
                                    .desired_width(190.0),
                            );
                            if ui.button(t(lang, "skills.add")).clicked() {
                                let src = self.skill_edit.new_source.trim().to_string();
                                if src.is_empty() {
                                    self.set_status(StatusKind::Err, t(lang, "skills.src_err"));
                                } else if self.config.skills.contains(&src) {
                                    self.set_status(StatusKind::Err, t(lang, "skills.src_exists"));
                                } else {
                                    self.config.skills.push(src);
                                    self.skill_edit.new_source.clear();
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
            let Some(id) = self.skill_edit.selected.clone() else {
                let empty = self.skill_edit.list.is_empty();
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
            let Some(info) = self.skill_edit.list.iter().find(|s| s.id == id).cloned() else {
                self.skill_edit.selected = None;
                return;
            };
            if self.skill_edit.loaded.as_deref() != Some(info.path.as_path()) {
                match skills::read_skill(&info.path, lang) {
                    Ok((doc, autoinvoke)) => {
                        self.skill_edit.doc = doc;
                        self.skill_edit.autoinvoke = autoinvoke;
                    }
                    Err(e) => {
                        self.skill_edit.doc = SkillDoc::default();
                        self.set_status(StatusKind::Err, e);
                    }
                }
                self.skill_edit.loaded = Some(info.path.clone());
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
                        ui.add(egui::TextEdit::singleline(&mut self.skill_edit.doc.name).desired_width(420.0));
                        ui.end_row();
                        ui.label(t(lang, "skills.field.description"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.skill_edit.doc.description)
                                .hint_text(t(lang, "skills.desc_hint"))
                                .desired_width(420.0),
                        );
                        ui.end_row();
                    });
                ui.checkbox(&mut self.skill_edit.autoinvoke, t(lang, "skills.autoinvoke"));
                ui.add_space(8.0);
                ui.label(t(lang, "skills.body"));
                ui.add(
                    egui::TextEdit::multiline(&mut self.skill_edit.doc.body)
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
                    match super::disk::write_skill_file(
                        &info.path,
                        &self.skill_edit.doc,
                        self.skill_edit.autoinvoke,
                        lang,
                    ) {
                        Ok(()) => {
                            self.set_status(
                                StatusKind::Ok,
                                f(lang, "skills.saved", &[&info.path.display().to_string()]),
                            );
                            self.skill_edit.loaded = None;
                        }
                        Err(e) => self.set_status(StatusKind::Err, e),
                    }
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new(t(lang, "skills.perm_hint")).weak().small());
            });
        });
    }
}
