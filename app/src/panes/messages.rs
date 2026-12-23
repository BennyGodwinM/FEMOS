//! The Messages pane.

use crate::commands::Command;
use crate::log::{Level, MessageLog};
use crate::state::AppState;
use crate::theme::rgb;
use crate::theme::space;
use eframe::egui;

pub struct Filter {
    pub show: [bool; 4],
    pub text: String,
}

impl Default for Filter {
    fn default() -> Self {
        Filter {
            show: [true; 4],
            text: String::new(),
        }
    }
}

impl Filter {
    fn passes(&self, level: Level, text: &str) -> bool {
        self.show[level as usize]
            && (self.text.is_empty() || text.to_lowercase().contains(&self.text.to_lowercase()))
    }
}

/// The filtered log as plain text, for copy and save.
pub fn text(log: &MessageLog, filter: &Filter) -> String {
    let lines: Vec<String> = log
        .entries
        .iter()
        .filter(|e| filter.passes(e.level, &e.text))
        .map(|e| e.line())
        .collect();
    lines.join("\r\n")
}

pub fn show(ui: &mut egui::Ui, s: &mut AppState) -> Option<Command> {
    let mut command = None;
    let palette = s.palette();
    // Wraps onto a second line when the pane is narrow.
    ui.horizontal_wrapped(|ui| {
        ui.add_space(space::XS);
        for level in Level::ALL {
            let on = &mut s.filter.show[level as usize];
            ui.toggle_value(on, format!("{} {}", level.symbol(), level.label()));
        }
        ui.add(
            egui::TextEdit::singleline(&mut s.filter.text)
                .hint_text("Filter")
                .desired_width(150.0),
        );
        ui.add_space(space::L);
        for (label, cmd) in [
            ("Copy", Command::CopyMessages),
            ("Save...", Command::SaveMessages),
            ("Clear", Command::ClearMessages),
        ] {
            if ui.button(label).clicked() {
                command = Some(cmd);
            }
        }
    });
    ui.separator();

    let shown: Vec<usize> = (0..s.log.entries.len())
        .filter(|&i| {
            s.filter
                .passes(s.log.entries[i].level, &s.log.entries[i].text)
        })
        .collect();
    let height = egui::TextStyle::Monospace.resolve(ui.style()).size + 4.0;
    egui::ScrollArea::both()
        .id_salt("messages")
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show_rows(ui, height, shown.len(), |ui, range| {
            for i in range {
                let e = &s.log.entries[shown[i]];
                let color = match e.level {
                    Level::Info => rgb(palette.text),
                    Level::Warning => rgb(palette.warning),
                    Level::Error => rgb(palette.error),
                    Level::Command => rgb(palette.accent),
                };
                // One layout, so time, symbol and text share a baseline.
                let font = egui::TextStyle::Monospace.resolve(ui.style());
                let part = |c| egui::TextFormat {
                    font_id: font.clone(),
                    color: c,
                    valign: egui::Align::Center,
                    ..Default::default()
                };
                let mut job = egui::text::LayoutJob::default();
                job.append(&e.time, 4.0, part(rgb(palette.weak)));
                job.append(e.level.symbol(), 8.0, part(color));
                job.append(&e.text, 8.0, part(color));
                let back = ui.painter().add(egui::Shape::Noop);
                let row = ui.add(egui::Label::new(job).extend()).rect;
                if matches!(e.level, Level::Warning | Level::Error) {
                    let c = if e.level == Level::Error {
                        palette.error
                    } else {
                        palette.warning
                    };
                    let soft =
                        crate::theme::tokens::mix(palette.panel, c, crate::theme::tokens::SOFT);
                    let wide = row.with_max_x(row.left().max(ui.clip_rect().right() - space::XS));
                    let radius = crate::theme::radii(ui.ctx()).sm;
                    ui.painter().set(
                        back,
                        egui::Shape::rect_filled(wide.union(row), radius, rgb(soft)),
                    );
                }
            }
        });
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_applies_to_copied_text() {
        let mut log = MessageLog::default();
        log.info("alpha");
        log.error("beta");
        let mut f = Filter::default();
        f.show[Level::Info as usize] = false;
        let t = text(&log, &f);
        assert!(t.contains("beta") && !t.contains("alpha"));
    }
}
