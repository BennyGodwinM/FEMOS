//! Editor for every material type.

use super::fields::*;
use crate::entity::material_type_name;
use crate::model_ops::default_isotropic;
use eframe::egui;
use sf_model::{Material, MaterialData, Thermal};

/// Young's modulus and Poisson's ratio of any material, to carry over when the type changes.
fn main_constants(d: &MaterialData) -> (f64, f64, f64) {
    match d {
        MaterialData::Isotropic { e, nu, rho, .. } => (e.unwrap_or(0.0), nu.unwrap_or(0.0), *rho),
        MaterialData::Orthotropic2d { e1, nu12, rho, .. } => (*e1, *nu12, *rho),
        MaterialData::Anisotropic2d { g, rho, .. } => (g[0], 0.0, *rho),
        MaterialData::Orthotropic3d { e, nu, rho, .. } => (e[0], nu[0], *rho),
    }
}

/// A starting point for a type, built from the constants of the current one.
fn convert(from: &MaterialData, to: &str) -> MaterialData {
    let (e, nu, rho) = main_constants(from);
    let g = if nu > -1.0 {
        e / (2.0 * (1.0 + nu))
    } else {
        0.0
    };
    match to {
        "2D Orthotropic" => MaterialData::Orthotropic2d {
            e1: e,
            e2: e,
            nu12: nu,
            g12: g,
            g1z: g,
            g2z: g,
            rho,
            alpha: [0.0; 2],
            tref: 0.0,
            allowables: [0.0; 5],
            ge: 0.0,
        },
        "2D Anisotropic" => {
            let q = 1.0 - nu * nu;
            let q11 = if q > 0.0 { e / q } else { 0.0 };
            MaterialData::Anisotropic2d {
                g: [q11, nu * q11, 0.0, q11, 0.0, g],
                rho,
                alpha: [0.0; 3],
                tref: 0.0,
                ge: 0.0,
                allowables: [0.0; 3],
            }
        }
        "3D Orthotropic" => MaterialData::Orthotropic3d {
            e: [e; 3],
            nu: [nu; 3],
            g: [g; 3],
            rho,
            alpha: [0.0; 3],
            tref: 0.0,
            ge: 0.0,
        },
        _ => {
            let mut d = default_isotropic();
            if let MaterialData::Isotropic {
                e: a,
                nu: b,
                rho: c,
                ..
            } = &mut d
            {
                (*a, *b, *c) = (Some(e), Some(nu), rho);
            }
            d
        }
    }
}

pub fn show(ui: &mut egui::Ui, x: &mut Material) {
    grid(ui, "material", |ui| {
        category(ui, "General");
        fixed(ui, "ID", x.id.to_string());
        text(ui, "Title", &mut x.title);
        let current = material_type_name(&x.data);
        row(ui, "Type", |ui| {
            combo(ui, "type", current.to_string(), |ui| {
                for t in [
                    "Isotropic",
                    "2D Orthotropic",
                    "2D Anisotropic",
                    "3D Orthotropic",
                ] {
                    if ui.selectable_label(t == current, t).clicked() && t != current {
                        x.data = convert(&x.data, t);
                    }
                }
            });
        });
        category(ui, "Material constants");
        match &mut x.data {
            MaterialData::Isotropic {
                e,
                g,
                nu,
                rho,
                alpha,
                tref,
                ge,
                allowables,
            } => {
                optional(ui, "Young's modulus E", e, 0.0, "from G and nu");
                optional(ui, "Shear modulus G", g, 0.0, "from E and nu");
                optional(ui, "Poisson's ratio nu", nu, 0.0, "from E and G");
                number(ui, "Mass density", rho);
                number(ui, "Expansion coeff.", alpha);
                number(ui, "Reference temp.", tref);
                number(ui, "Damping GE", ge);
                several(
                    ui,
                    &[
                        "Tension allowable",
                        "Compression allowable",
                        "Shear allowable",
                    ],
                    allowables,
                );
            }
            MaterialData::Orthotropic2d {
                e1,
                e2,
                nu12,
                g12,
                g1z,
                g2z,
                rho,
                alpha,
                tref,
                allowables,
                ge,
            } => {
                number(ui, "E1", e1);
                number(ui, "E2", e2);
                number(ui, "nu12", nu12);
                number(ui, "G12", g12);
                number(ui, "G1z", g1z);
                number(ui, "G2z", g2z);
                number(ui, "Mass density", rho);
                several(ui, &["Expansion 1", "Expansion 2"], alpha);
                number(ui, "Reference temp.", tref);
                several(ui, &["Xt", "Xc", "Yt", "Yc", "S"], allowables);
                number(ui, "Damping GE", ge);
            }
            MaterialData::Anisotropic2d {
                g,
                rho,
                alpha,
                tref,
                ge,
                allowables,
            } => {
                several(ui, &["G11", "G12", "G13", "G22", "G23", "G33"], g);
                number(ui, "Mass density", rho);
                several(ui, &["Expansion 1", "Expansion 2", "Expansion 12"], alpha);
                number(ui, "Reference temp.", tref);
                number(ui, "Damping GE", ge);
                several(
                    ui,
                    &[
                        "Tension allowable",
                        "Compression allowable",
                        "Shear allowable",
                    ],
                    allowables,
                );
            }
            MaterialData::Orthotropic3d {
                e,
                nu,
                g,
                rho,
                alpha,
                tref,
                ge,
            } => {
                several(ui, &["E1", "E2", "E3"], e);
                several(ui, &["nu12", "nu23", "nu31"], nu);
                several(ui, &["G12", "G23", "G31"], g);
                number(ui, "Mass density", rho);
                several(ui, &["Expansion 1", "Expansion 2", "Expansion 3"], alpha);
                number(ui, "Reference temp.", tref);
                number(ui, "Damping GE", ge);
            }
        }
        if matches!(x.data, MaterialData::Isotropic { .. }) {
            category(ui, "Plasticity (isotropic hardening)");
            row(ui, "Plastic", |ui| {
                let mut has = !x.plastic.is_empty();
                if crate::theme::checkbox(ui, &mut has, "Has a yield curve").changed() {
                    x.plastic = if has { vec![[0.0, 0.0]] } else { Vec::new() };
                }
            });
        }
        category(ui, "Thermal");
        row(ui, "Heat transfer", |ui| {
            let mut has = x.thermal.is_some();
            if crate::theme::checkbox(ui, &mut has, "Has thermal constants").changed() {
                x.thermal = has.then(Thermal::default);
            }
        });
        if let Some(t) = &mut x.thermal {
            number(ui, "Conductivity", &mut t.conductivity);
            number(ui, "Specific heat", &mut t.specific_heat);
        }
    });
    if !x.plastic.is_empty() {
        ui.label("Stress, plastic strain (the first at zero strain)");
        crate::charting::table::editor(ui, ("plastic", x.id), &mut x.plastic);
        ui.weak("Used by a nonlinear static run of CalculiX; MYSTRAN ignores it.");
    }
    if let MaterialData::Isotropic { e, g, nu, .. } = &x.data {
        if [e, g, nu].iter().filter(|v| v.is_some()).count() < 2 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "▲ Give at least two of E, G and nu.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_type_keeps_the_main_constants() {
        let mut iso = default_isotropic();
        if let MaterialData::Isotropic { e, nu, rho, .. } = &mut iso {
            (*e, *nu, *rho) = (Some(70_000.0), Some(0.3), 2.7e-9);
        }
        for t in ["2D Orthotropic", "3D Orthotropic", "Isotropic"] {
            let d = convert(&iso, t);
            assert_eq!(material_type_name(&d), t);
            assert_eq!(main_constants(&d), (70_000.0, 0.3, 2.7e-9));
        }
    }
}
