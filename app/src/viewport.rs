//! The graphics window slot. The 3D viewport package replaces the body of
//! [`Viewport::ui`]; all viewport state stays inside [`Viewport`].

use crate::document::Document;
use crate::settings::Graphics;
use crate::theme::{rgb, Palette, ThemeChoice};
use eframe::egui::{self, Align2, FontId, Mesh, Sense, Shape};

#[derive(Default)]
pub struct Viewport {}

impl Viewport {
    pub fn ui(&mut self, ui: &mut egui::Ui, doc: &mut Document, graphics: &Graphics, theme: ThemeChoice, palette: &Palette) {
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let (top, bottom) = match theme {
            ThemeChoice::Dark => (graphics.dark_top, graphics.dark_bottom),
            ThemeChoice::Light => (graphics.light_top, graphics.light_bottom),
        };
        let mut mesh = Mesh::default();
        mesh.colored_vertex(rect.left_top(), rgb(top));
        mesh.colored_vertex(rect.right_top(), rgb(top));
        mesh.colored_vertex(rect.right_bottom(), rgb(bottom));
        mesh.colored_vertex(rect.left_bottom(), rgb(bottom));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        let painter = ui.painter_at(rect);
        painter.add(Shape::mesh(mesh));

        let size = egui::TextStyle::Body.resolve(ui.style()).size;
        let line = |offset: f32, text: String, scale: f32, color: [u8; 3]| {
            let font = FontId::proportional(size * scale);
            painter.text(rect.center() + egui::vec2(0.0, offset), Align2::CENTER_CENTER, text, font, rgb(color));
        };
        let m = &doc.model;
        line(-size * 1.8, "Graphics window".into(), 1.5, palette.text);
        line(size * 0.2, "The 3D view arrives with the viewport package.".into(), 1.0, palette.weak);
        line(
            size * 2.2,
            format!(
                "{} nodes   {} elements   {} materials   {} properties",
                m.nodes.len(), m.elements.len(), m.materials.len(), m.properties.len()
            ),
            1.0,
            palette.weak,
        );
        let title = if m.title.is_empty() { doc.file_name() } else { m.title.clone() };
        painter.text(
            rect.left_top() + egui::vec2(8.0, 6.0),
            Align2::LEFT_TOP,
            if m.units.is_empty() { title } else { format!("{title}\nUnits: {}", m.units) },
            FontId::proportional(size),
            rgb(palette.weak),
        );
    }
}
