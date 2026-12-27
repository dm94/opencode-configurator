use crate::i18n::t;
use crate::model;
use eframe::egui;

use super::*;

impl App {
    pub(super) fn subagents_tab(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let entries = self.agent_entries();
        let mut targets: Vec<String> = Vec::new();
        for e in &entries {
            if matches!(e.agent.mode.as_deref(), Some("subagent" | "all"))
                && !targets.contains(&e.id)
            {
                targets.push(e.id.clone());
            }
        }

        egui::ScrollArea::both().show(ui, |ui| {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(t(lang, "sub.title"))
                    .strong()
                    .size(18.0),
            );
            ui.label(
                egui::RichText::new(t(lang, "sub.short_hint"))
                    .weak()
                    .small(),
            );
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

            let mut commits: Vec<(AgentKey, crate::model::Agent)> = Vec::new();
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
                                model::set_rule(
                                    &mut a.permissions,
                                    "subagent",
                                    tgt,
                                    sel.as_deref(),
                                );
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
