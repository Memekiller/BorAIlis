//! The live window on the agent's thoughts and journal
//! (`borailis_bridge::control::mind`). It only shows.

use crate::theme::Palette;
use crate::ui::widgets::{self, Floater};
use aurora_i18n::tr;
use borailis_bridge::control::mind::{Kind, Mind, Moment};
use egui::RichText;

pub(super) const WINDOW: &str = "borailis_mind";

#[derive(Default)]
pub(super) struct MindWindow {
    /// 0: the thoughts, 1: the journal.
    pub tab: usize,
}

fn moment(ui: &mut egui::Ui, p: &Palette, m: &Moment) {
    let (size, color) = match m.kind {
        Kind::Thought => (13.0, p.ink),
        Kind::Action => (11.5, p.muted),
        Kind::Trouble => (11.5, p.warn),
        Kind::Keeper => (11.5, p.violet_light),
    };
    ui.horizontal_top(|ui| {
        ui.label(RichText::new(&m.time).size(11.0).color(p.muted));
        ui.add(egui::Label::new(RichText::new(&m.text).size(size).color(color)).wrap());
    });
    ui.add_space(if m.kind == Kind::Thought { 5.0 } else { 1.0 });
}

/// The journal's Markdown, with its headings told apart.
fn journal(ui: &mut egui::Ui, p: &Palette, text: &str) {
    for l in text.lines() {
        let title = l.trim_start_matches('#');
        let rich = if title.len() < l.len() {
            RichText::new(title.trim()).size(14.0).strong().color(p.ink)
        } else {
            RichText::new(l).size(12.5).color(p.ink)
        };
        ui.add(egui::Label::new(rich).wrap());
        ui.add_space(3.0);
    }
}

impl MindWindow {
    pub fn show(&mut self, ctx: &egui::Context, p: &Palette, open: &mut bool, name: &str, mind: Option<&Mind>) {
        let title = tr!("borailis-mind-title", name = name);
        Floater::new(WINDOW, &title, egui::pos2(456.0, 90.0), egui::vec2(420.0, 480.0)).show(ctx, p, open, |ui| {
            let labels = [(tr!("borailis-mind-thoughts"), true), (tr!("borailis-mind-journal"), true)];
            widgets::tabs(ui, p, &mut self.tab, &labels);
            ui.add_space(6.0);
            let thoughts = self.tab == 0;
            egui::ScrollArea::vertical()
                .id_salt(("borailis_mind", self.tab))
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| match mind {
                    Some(m) if thoughts && !m.moments.is_empty() => {
                        for x in &m.moments {
                            moment(ui, p, x);
                        }
                    }
                    Some(Mind {
                        journal: Some((day, text)),
                        ..
                    }) if !thoughts => {
                        ui.label(RichText::new(day).size(11.0).color(p.muted));
                        journal(ui, p, text);
                    }
                    _ => {
                        ui.label(RichText::new(tr!("borailis-panel-nothing-yet")).size(12.0).color(p.muted));
                    }
                });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_tabs_draw_with_and_without_a_mind() {
        let ctx = egui::Context::default();
        let p = crate::theme::Theme::default().palette();
        let kinds = [Kind::Thought, Kind::Action, Kind::Trouble, Kind::Keeper];
        let mind = Mind {
            moments: kinds
                .map(|kind| Moment {
                    time: "01:02:03".into(),
                    kind,
                    text: "x".into(),
                })
                .into(),
            journal: Some(("2026-01-01".into(), "# A day\n- a line".into())),
        };
        for tab in [0, 1] {
            for m in [None, Some(&mind)] {
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    MindWindow { tab }.show(ui.ctx(), &p, &mut true, "Test", m);
                });
                output.textures_delta.clear();
            }
        }
    }
}
