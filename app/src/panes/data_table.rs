//! The Data Table: one row per selected entity, columns by entity kind.

use crate::commands::Command;
use crate::document::Document;
use crate::entity::{self, num, EntityRef, Kind};
use crate::state::AppState;
use eframe::egui;
use crate::theme::rgb;
use egui_extras::{Column, TableBuilder};
use std::cmp::Ordering;

#[derive(Default)]
pub struct TableState {
    /// Kind shown when the selection holds several kinds.
    pub kind: Option<Kind>,
    /// Column and whether ascending.
    pub sort: Option<(usize, bool)>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Cell {
    Int(u32),
    Num(f64),
    Text(String),
}

impl Cell {
    pub fn text(&self) -> String {
        match self {
            Cell::Int(v) => v.to_string(),
            Cell::Num(v) => num(*v),
            Cell::Text(v) => v.clone(),
        }
    }
    fn cmp(&self, other: &Cell) -> Ordering {
        match (self, other) {
            (Cell::Int(a), Cell::Int(b)) => a.cmp(b),
            (Cell::Num(a), Cell::Num(b)) => a.total_cmp(b),
            (a, b) => a.text().cmp(&b.text()),
        }
    }
}

fn text(s: impl Into<String>) -> Cell {
    Cell::Text(s.into())
}

/// Column headings and rows for entities of one kind.
pub fn table(doc: &Document, kind: Kind, items: &[EntityRef]) -> (Vec<&'static str>, Vec<Vec<Cell>>) {
    let m = &doc.model;
    let headers: Vec<&'static str> = match kind {
        Kind::CoordSys => vec!["ID", "Title", "Type", "Ref CS", "Origin X", "Origin Y", "Origin Z"],
        Kind::Node => vec!["ID", "CS", "X", "Y", "Z", "Output CS", "Perm. SPC"],
        Kind::Element => vec!["ID", "Type", "Property", "Nodes"],
        Kind::Material => vec!["ID", "Title", "Type", "E / E1", "Poisson", "Density"],
        Kind::Property => vec!["ID", "Title", "Type", "Summary"],
        Kind::LoadSet => vec!["ID", "Title", "Loads"],
        Kind::Load => vec!["Set", "#", "Type", "Description"],
        Kind::ConstraintSet => vec!["ID", "Title", "Constraints", "Equations"],
        Kind::Group => vec!["ID", "Title", "Nodes", "Elements"],
        Kind::Analysis => vec!["ID", "Title", "Type", "Solver", "Subcases"],
        Kind::OutputSet => vec!["ID", "Title", "Subcase", "Vectors"],
        Kind::OutputVector => vec!["Set", "Vector", "Values", "Min", "Max"],
    };
    let row = |r: &EntityRef| -> Option<Vec<Cell>> {
        let id = Cell::Int(r.id);
        Some(match kind {
            Kind::CoordSys => {
                let c = m.coord_systems.get(&r.id)?;
                let [x, y, z] = c.origin;
                vec![id, text(c.title.clone()), text(format!("{:?}", c.kind)), Cell::Int(c.ref_cs), Cell::Num(x), Cell::Num(y), Cell::Num(z)]
            }
            Kind::Node => {
                let n = m.nodes.get(&r.id)?;
                let [x, y, z] = n.xyz;
                vec![id, Cell::Int(n.cs), Cell::Num(x), Cell::Num(y), Cell::Num(z), Cell::Int(n.out_cs), text(n.permanent_spc.digits())]
            }
            Kind::Element => {
                let e = m.elements.get(&r.id)?;
                let nodes: Vec<String> = e.nodes.iter().map(u32::to_string).collect();
                vec![id, text(entity::element_kind_name(e.kind)), Cell::Int(e.pid), text(nodes.join(" "))]
            }
            Kind::Material => {
                use sf_model::MaterialData as D;
                let x = m.materials.get(&r.id)?;
                let opt = |v: Option<f64>| v.map(Cell::Num).unwrap_or_else(|| text("-"));
                let (e, nu, rho) = match &x.data {
                    D::Isotropic { e, nu, rho, .. } => (opt(*e), opt(*nu), *rho),
                    D::Orthotropic2d { e1, nu12, rho, .. } => (Cell::Num(*e1), Cell::Num(*nu12), *rho),
                    D::Anisotropic2d { rho, .. } => (text("-"), text("-"), *rho),
                    D::Orthotropic3d { e, nu, rho, .. } => (Cell::Num(e[0]), Cell::Num(nu[0]), *rho),
                };
                vec![id, text(x.title.clone()), text(entity::material_type_name(&x.data)), e, nu, Cell::Num(rho)]
            }
            Kind::Property => {
                use sf_model::PropertyData as P;
                let p = m.properties.get(&r.id)?;
                let summary = match &p.data {
                    P::Rod { mid, area, .. } => format!("material {mid}, area {}", num(*area)),
                    P::Bar { mid, section, .. } => format!("material {mid}, area {}", num(section.area)),
                    P::Beam { mid, a, .. } => format!("material {mid}, area {}", num(a.area)),
                    P::Shell { mid, thickness, .. } | P::Shear { mid, thickness, .. } => {
                        format!("material {mid}, thickness {}", num(*thickness))
                    }
                    P::Laminate { plies, .. } => {
                        format!("{} plies, thickness {}", plies.len(), num(plies.iter().map(|p| p.thickness).sum()))
                    }
                    P::Solid { mid, .. } => format!("material {mid}"),
                    P::Spring { k, .. } => format!("stiffness {}", num(*k)),
                    P::Bush { k, .. } => format!("K1 {}", num(k[0])),
                };
                vec![id, text(p.title.clone()), text(entity::property_type_name(&p.data)), text(summary)]
            }
            Kind::LoadSet => {
                let l = m.load_sets.get(&r.id)?;
                vec![id, text(l.title.clone()), Cell::Int(l.loads.len() as u32)]
            }
            Kind::Load => {
                let l = m.load_sets.get(&r.id)?.loads.get(r.sub as usize)?;
                vec![id, Cell::Int(r.sub + 1), text(entity::load_type_name(l)), text(entity::load_description(l))]
            }
            Kind::ConstraintSet => {
                let c = m.constraint_sets.get(&r.id)?;
                vec![id, text(c.title.clone()), Cell::Int(c.spcs.len() as u32), Cell::Int(c.equations.len() as u32)]
            }
            Kind::Group => {
                let g = m.groups.get(&r.id)?;
                vec![id, text(g.title.clone()), Cell::Int(g.nodes.len() as u32), Cell::Int(g.elements.len() as u32)]
            }
            Kind::Analysis => {
                let a = m.analyses.get(&r.id)?;
                vec![id, text(a.title.clone()), text(entity::analysis_kind_name(&a.kind)), text(a.solver.clone()), Cell::Int(a.subcases.len() as u32)]
            }
            Kind::OutputSet => {
                let s = entity::result_set(doc, r.id)?;
                vec![id, text(s.title.clone()), Cell::Int(s.subcase), Cell::Int(s.vectors.len() as u32)]
            }
            Kind::OutputVector => {
                let v = entity::result_set(doc, r.id)?.vectors.get(r.sub as usize)?;
                let (lo, hi) = v.range().unwrap_or((0.0, 0.0));
                vec![id, text(v.name.clone()), Cell::Int(v.values.len() as u32), Cell::Num(lo), Cell::Num(hi)]
            }
        })
    };
    (headers, items.iter().filter_map(row).collect())
}

fn kinds(doc: &Document) -> Vec<Kind> {
    let mut v: Vec<Kind> = doc.selection.items.iter().map(|r| r.kind).collect();
    v.dedup();
    v
}

/// The kind on screen: the chosen one if still selected, else the primary's.
fn current_kind(doc: &Document, state: &TableState) -> Option<Kind> {
    let have = kinds(doc);
    state.kind.filter(|k| have.contains(k)).or_else(|| doc.selection.primary.map(|r| r.kind))
}

fn current(doc: &Document, state: &TableState) -> Option<(Vec<&'static str>, Vec<Vec<Cell>>)> {
    let kind = current_kind(doc, state)?;
    let items: Vec<EntityRef> = doc.selection.items.iter().copied().filter(|r| r.kind == kind).collect();
    let (headers, mut rows) = table(doc, kind, &items);
    if let Some((col, up)) = state.sort.filter(|(c, _)| *c < headers.len()) {
        rows.sort_by(|a, b| if up { a[col].cmp(&b[col]) } else { b[col].cmp(&a[col]) });
    }
    Some((headers, rows))
}

/// The table as tab-separated text with a heading line.
pub fn selection_tsv(doc: &Document, state: &TableState) -> String {
    let Some((headers, rows)) = current(doc, state) else { return String::new() };
    let mut out = headers.join("\t");
    for row in rows {
        out.push_str("\r\n");
        out.push_str(&row.iter().map(|c| c.text().replace(['\t', '\r', '\n'], " ")).collect::<Vec<_>>().join("\t"));
    }
    out
}

/// A cell's fill and its grid lines.
fn band(ui: &egui::Ui, fill: Option<egui::Color32>, line: egui::Color32) {
    let rect = ui.max_rect().expand2(ui.spacing().item_spacing / 2.0);
    let painter = ui.painter();
    if let Some(fill) = fill {
        painter.rect_filled(rect, 0.0, fill);
    }
    let stroke = egui::Stroke::new(1.0, line);
    painter.vline(rect.right() - 0.5, rect.y_range(), stroke);
    painter.hline(rect.x_range(), rect.bottom() - 0.5, stroke);
}

pub fn show(ui: &mut egui::Ui, s: &mut AppState) -> Option<Command> {
    let Some(kind) = current_kind(&s.doc, &s.table) else {
        ui.add_space(8.0);
        ui.vertical_centered(|ui| ui.weak("Nothing selected. Pick entities in Model Info to list them here."));
        return None;
    };
    let (headers, rows) = current(&s.doc, &s.table)?;
    let mut command = None;
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        for k in kinds(&s.doc) {
            crate::icons::image(ui, crate::icons::for_kind(k), 16.0);
            if ui.selectable_label(k == kind, k.label()).clicked() {
                s.table = TableState { kind: Some(k), sort: None };
            }
        }
        ui.weak(format!("{} row(s)", rows.len()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(4.0);
            if ui.button("Copy table").clicked() {
                command = Some(Command::CopyTable);
            }
        });
    });
    ui.separator();

    let palette = s.palette();
    let row_h = ui.spacing().interact_size.y;
    let available = ui.available_height();
    let mut clicked = None;
    egui::ScrollArea::horizontal().id_salt("table-x").auto_shrink([false, false]).show(ui, |ui| {
        TableBuilder::new(ui)
            .id_salt(("data", kind.key()))
            .striped(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .columns(Column::auto().at_least(50.0).resizable(true), headers.len() - 1)
            .column(Column::remainder().at_least(120.0).clip(true))
            .min_scrolled_height(0.0)
            .max_scroll_height(available)
            .header(row_h, |mut header| {
                for (i, h) in headers.iter().enumerate() {
                    header.col(|ui| {
                        band(ui, Some(rgb(palette.header)), rgb(palette.gridline));
                        let mark = match s.table.sort {
                            Some((c, true)) if c == i => " ▲",
                            Some((c, false)) if c == i => " ▼",
                            _ => "",
                        };
                        let title = egui::RichText::new(format!("{h}{mark}")).strong();
                        if ui.add(egui::Button::new(title).frame(false)).clicked() {
                            clicked = Some(i);
                        }
                    });
                }
            })
            .body(|body| {
                body.rows(row_h, rows.len(), |mut row| {
                    let cells = &rows[row.index()];
                    for cell in cells {
                        row.col(|ui| {
                            band(ui, None, rgb(palette.gridline));
                            ui.add(egui::Label::new(cell.text()).extend());
                        });
                    }
                });
            });
    });
    if let Some(i) = clicked {
        let up = !matches!(s.table.sort, Some((c, true)) if c == i);
        s.table.sort = Some((i, up));
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_in_the_example_has_matching_columns() {
        let mut doc = Document::new(crate::demo::model(), 1);
        doc.results = crate::demo::sample_results(&doc.model);
        for kind in Kind::ALL {
            let items = entity::all_of(&doc, kind);
            assert!(!items.is_empty(), "{kind:?}");
            let (h, rows) = table(&doc, kind, &items);
            assert_eq!(rows.len(), items.len());
            assert!(rows.iter().all(|r| r.len() == h.len()), "{kind:?}");
        }
    }

    #[test]
    fn copied_text_is_sorted_and_tab_separated() {
        let mut doc = Document::new(crate::demo::model(), 1);
        doc.selection.set_many([EntityRef::new(Kind::Material, 1), EntityRef::new(Kind::Material, 2)]);
        let state = TableState { kind: None, sort: Some((0, false)) };
        let tsv = selection_tsv(&doc, &state);
        let lines: Vec<&str> = tsv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("ID\tTitle") && lines[1].starts_with("2\t"));
    }
}
