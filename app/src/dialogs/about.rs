//! Help > About.

use crate::icons;
use crate::state::AppState;
use crate::theme::space;
use eframe::egui;

/// The logo tile, uploaded once.
fn logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique("logo-texture");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let (w, h, data) = icons::logo(icons::LOGO_256)?;
    let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &data);
    let texture = ctx.load_texture(
        "logo",
        image,
        egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
    );
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

pub fn show(ctx: &egui::Context, s: &mut AppState) {
    if !s.about_open {
        return;
    }
    let picture = logo(ctx);
    // Looked up once per opening: finding the programs touches the disk.
    let store = egui::Id::unique("about-solvers");
    let solvers = ctx
        .data(|d| d.get_temp::<Vec<(String, sf_solve::Maturity)>>(store))
        .unwrap_or_else(|| {
            let lines = crate::tools::help::solver_lines(s);
            ctx.data_mut(|d| d.insert_temp(store, lines.clone()));
            lines
        });
    let modal = crate::theme::modal(ctx, egui::Id::unique("about")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.vertical_centered(|ui| {
            ui.add_space(space::M);
            if let Some(t) = &picture {
                ui.add(egui::Image::new(t).fit_to_exact_size(egui::Vec2::splat(96.0)));
                ui.add_space(space::S);
            }
            let size = egui::TextStyle::Heading.resolve(ui.style()).size;
            ui.label(egui::RichText::new("FEMOS").font(crate::theme::bold(size)));
            ui.label("Finite Element Modelling for Open Solvers");
            ui.weak(format!("Version {}", env!("CARGO_PKG_VERSION")));
            ui.add_space(space::M);
            ui.label("Finite element pre- and post-processor for open-source solvers.");
            ui.add_space(space::M);
            ui.weak("MIT licence. Written in Rust with egui.");
            ui.hyperlink(env!("CARGO_PKG_REPOSITORY"));
            ui.add_space(space::M);
            egui::CollapsingHeader::new("Solvers")
                .default_open(true)
                .show(ui, |ui| {
                    for (line, maturity) in &solvers {
                        let line = match maturity.badge() {
                            Some(badge) => format!("{line} [{badge}]"),
                            None => line.clone(),
                        };
                        let shown = ui.add(egui::Label::new(line).wrap());
                        crate::solve::optional::explained(shown, *maturity);
                    }
                });
            ui.collapsing("Third-party notices", |ui| {
                ui.label(crate::tools::help::NOTICES);
            });
            ui.add_space(space::L);
            ui.button("Close").clicked()
        })
        .inner
    });
    if modal.inner || modal.should_close() {
        s.about_open = false;
        ctx.data_mut(|d| d.remove::<Vec<(String, sf_solve::Maturity)>>(store));
    }
}
