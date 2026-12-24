//! The Data Table: one row per selected entity, columns by entity kind.

use crate::commands::Command;
use crate::document::Document;
use crate::entity::{self, num, EntityRef, Kind};
use crate::post::{table as results, Action};
use crate::state::AppState;
use crate::theme::rgb;
use crate::theme::space;
use crate::theme::stroke;
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use std::cmp::Ordering;

#[derive(Default)]
pub struct TableState {
    /// Kind shown when the selection holds several kinds.
    pub kind: Option<Kind>,
    /// Column and whether ascending.
    pub sort: Option<(usize, bool)>,
    /// Listing result values instead of model data.
    pub results: ResultsView,
    /// Model rows as last built, so a long list is not rebuilt every frame.
    cached: Option<Box<Cached>>,
}

type Rows = (Vec<&'static str>, Vec<Vec<Cell>>);

struct Cached {
    key: (u64, Kind, Option<(usize, bool)>),
    items: Vec<EntityRef>,
    rows: std::sync::Arc<Rows>,
}

/// What the results mode lists.
#[derive(Default)]
pub struct ResultsView {
    pub on: bool,
    /// Elemental vectors rather than nodal ones.
    pub elements: bool,
    /// Every node or element rather than the selected ones.
    pub all: bool,
    /// Chosen vector names; empty picks one for the current set.
    pub chosen: Vec<String>,
    pub sort: Option<(usize, bool)>,
    cache: Option<(ResultsKey, std::sync::Arc<Built>)>,
}

#[derive(Clone, PartialEq)]
struct ResultsKey {
    revision: u64,
    set: u32,
    elements: bool,
    only: Option<std::collections::BTreeSet<u32>>,
    names: Vec<String>,
    sort: Option<(usize, bool)>,
}

/// The collected values, their display order and footer.
pub struct Built {
    pub data: results::Data,
    pub order: Vec<u32>,
    pub stats: Vec<Option<results::Stats>>,
}

fn location(elements: bool) -> sf_model::Location {
    if elements {
        sf_model::Location::Element
    } else {
        sf_model::Location::Node
    }
}

/// The results listing for the current output set; `None` without results.
pub fn results_rows(s: &mut AppState) -> Option<std::sync::Arc<Built>> {
    let view = s
        .views
        .get(s.active_view.min(s.views.len().saturating_sub(1)));
    let shown = view.map(|v| &v.viewport.display);
    let id = shown
        .and_then(|d| d.output_set)
        .or(s.doc.active.output_set)
        .unwrap_or(1);
    let set = s.doc.results.sets.get((id as usize).checked_sub(1)?)?;
    let r = &mut s.table.results;
    let at = location(r.elements);
    let mut names: Vec<String> = r
        .chosen
        .iter()
        .filter(|n| set.vector(n).is_some_and(|v| v.location == at))
        .cloned()
        .collect();
    if names.is_empty() {
        let contoured = shown
            .and_then(|d| d.vector.as_deref())
            .and_then(|n| set.vector(n));
        let first = set.vectors.iter().find(|v| v.location == at);
        names.extend(
            contoured
                .filter(|v| v.location == at)
                .or(first)
                .map(|v| v.name.clone()),
        );
    }
    let kind = if r.elements {
        Kind::Element
    } else {
        Kind::Node
    };
    let only = (!r.all).then(|| {
        s.doc
            .selection
            .items
            .iter()
            .filter(|e| e.kind == kind)
            .map(|e| e.id)
            .collect()
    });
    let key = ResultsKey {
        revision: s.doc.revision(),
        set: id,
        elements: r.elements,
        only,
        names,
        sort: r.sort,
    };
    if let Some((k, built)) = &r.cache {
        if *k == key {
            return Some(built.clone());
        }
    }
    let data = results::build(set, at, &key.names, key.only.as_ref());
    let order = results::order(&data, key.sort);
    let stats = data.columns.iter().map(|c| results::stats(c)).collect();
    let built = std::sync::Arc::new(Built { data, order, stats });
    r.cache = Some((key, built.clone()));
    Some(built)
}

/// The results listing as text, for the clipboard or a CSV file.
pub fn results_text(s: &mut AppState, separator: char) -> Option<String> {
    let built = results_rows(s)?;
    Some(results::text(&built.data, &built.order, separator))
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
pub fn table(
    doc: &Document,
    kind: Kind,
    items: &[EntityRef],
) -> (Vec<&'static str>, Vec<Vec<Cell>>) {
    let m = &doc.model;
    let headers: Vec<&'static str> = match kind {
        Kind::CoordSys => vec![
            "ID", "Title", "Type", "Ref CS", "Origin X", "Origin Y", "Origin Z",
        ],
        Kind::Node => vec!["ID", "CS", "X", "Y", "Z", "Output CS", "Perm. SPC"],
        Kind::Element => vec!["ID", "Type", "Property", "Nodes"],
        Kind::Material => vec!["ID", "Title", "Type", "E / E1", "Poisson", "Density"],
        Kind::Property => vec!["ID", "Title", "Type", "Summary"],
        Kind::LoadSet => vec!["ID", "Title", "Loads"],
        Kind::LoadCombination => vec!["ID", "Title", "Overall scale", "Terms"],
        Kind::Load => vec!["Set", "#", "Type", "Description"],
        Kind::ConstraintSet => vec!["ID", "Title", "Constraints", "Equations"],
        Kind::Group => vec!["ID", "Title", "Nodes", "Elements"],
        Kind::Connection => vec!["ID", "Title", "Type", "Elements", "Nodes"],
        Kind::Analysis => vec!["ID", "Title", "Type", "Solver", "Subcases"],
        Kind::OutputSet => vec!["ID", "Title", "Subcase", "Vectors"],
        Kind::OutputVector => vec!["Set", "Vector", "Values", "Min", "Max"],
        Kind::Point => vec!["ID", "X", "Y", "Z"],
        Kind::Curve => vec![
            "ID",
            "Type",
            "Start",
            "End",
            "Length",
            "Sizing",
            "Mesh nodes",
        ],
        Kind::Surface => vec!["ID", "Type", "Curves", "Area", "Element size", "Elements"],
        Kind::Solid => vec!["ID", "Title", "Surfaces", "Volume", "Area", "Elements"],
    };
    let row = |r: &EntityRef| -> Option<Vec<Cell>> {
        let id = Cell::Int(r.id);
        Some(match kind {
            Kind::Point => {
                let p = m.geometry.point(r.id).ok()?;
                vec![id, Cell::Num(p[0]), Cell::Num(p[1]), Cell::Num(p[2])]
            }
            Kind::Curve => {
                let c = m.geometry.curve(r.id).ok()?;
                let said = crate::geometry::describe(m, *r);
                let get = |name: &str| {
                    text(
                        said.iter()
                            .find(|x| x.0 == name)
                            .map_or_else(Default::default, |x| x.1.clone()),
                    )
                };
                vec![
                    id,
                    get("Type"),
                    Cell::Int(c.start),
                    Cell::Int(c.end),
                    m.geometry
                        .curve_length(r.id)
                        .map_or_else(|_| text(String::new()), Cell::Num),
                    get("Sizing"),
                    get("Mesh nodes"),
                ]
            }
            Kind::Solid => {
                let said = crate::geometry::describe(m, *r);
                let get = |name: &str| {
                    Cell::Text(
                        said.iter()
                            .find(|x| x.0 == name)
                            .map(|x| x.1.clone())
                            .unwrap_or_default(),
                    )
                };
                vec![
                    id,
                    get("Title"),
                    get("Surfaces"),
                    get("Volume"),
                    get("Area"),
                    get("Mesh elements"),
                ]
            }
            Kind::Surface => {
                let said = crate::geometry::describe(m, *r);
                let get = |name: &str| {
                    text(
                        said.iter()
                            .find(|x| x.0 == name)
                            .map_or_else(Default::default, |x| x.1.clone()),
                    )
                };
                vec![
                    id,
                    get("Type"),
                    get("Curves"),
                    m.geometry
                        .surface_area(r.id)
                        .map_or_else(|_| text(String::new()), Cell::Num),
                    get("Element size"),
                    get("Mesh elements"),
                ]
            }
            Kind::CoordSys => {
                let c = m.coord_systems.get(&r.id)?;
                let [x, y, z] = c.origin;
                vec![
                    id,
                    text(entity::shown_title(m, Kind::CoordSys, r.id)),
                    text(format!("{:?}", c.kind)),
                    Cell::Int(c.ref_cs),
                    Cell::Num(x),
                    Cell::Num(y),
                    Cell::Num(z),
                ]
            }
            Kind::Node => {
                let n = m.nodes.get(&r.id)?;
                let [x, y, z] = n.xyz;
                vec![
                    id,
                    Cell::Int(n.cs),
                    Cell::Num(x),
                    Cell::Num(y),
                    Cell::Num(z),
                    Cell::Int(n.out_cs),
                    text(n.permanent_spc.digits()),
                ]
            }
            Kind::Element => {
                let e = m.elements.get(&r.id)?;
                let nodes: Vec<String> = e.nodes.iter().map(u32::to_string).collect();
                vec![
                    id,
                    text(entity::element_kind_name(e.kind)),
                    Cell::Int(e.pid),
                    text(nodes.join(" ")),
                ]
            }
            Kind::Material => {
                use sf_model::MaterialData as D;
                let x = m.materials.get(&r.id)?;
                let opt = |v: Option<f64>| v.map(Cell::Num).unwrap_or_else(|| text("-"));
                let (e, nu, rho) = match &x.data {
                    D::Isotropic { e, nu, rho, .. } => (opt(*e), opt(*nu), *rho),
                    D::Orthotropic2d { e1, nu12, rho, .. } => {
                        (Cell::Num(*e1), Cell::Num(*nu12), *rho)
                    }
                    D::Anisotropic2d { rho, .. } => (text("-"), text("-"), *rho),
                    D::Orthotropic3d { e, nu, rho, .. } => {
                        (Cell::Num(e[0]), Cell::Num(nu[0]), *rho)
                    }
                };
                vec![
                    id,
                    text(entity::shown_title(m, Kind::Material, r.id)),
                    text(entity::material_type_name(&x.data)),
                    e,
                    nu,
                    Cell::Num(rho),
                ]
            }
            Kind::Property => {
                use sf_model::PropertyData as P;
                let p = m.properties.get(&r.id)?;
                let summary = match &p.data {
                    P::Rod { mid, area, .. } => format!("material {mid}, area {}", num(*area)),
                    P::Bar { mid, section, .. } => {
                        format!("material {mid}, area {}", num(section.area))
                    }
                    P::Beam { mid, a, .. } => format!("material {mid}, area {}", num(a.area)),
                    P::Shell { mid, thickness, .. } | P::Shear { mid, thickness, .. } => {
                        format!("material {mid}, thickness {}", num(*thickness))
                    }
                    P::Laminate { plies, .. } => {
                        format!(
                            "{} plies, thickness {}",
                            plies.len(),
                            num(plies.iter().map(|p| p.thickness).sum())
                        )
                    }
                    P::Solid { mid, .. } => format!("material {mid}"),
                    P::Spring { k, .. } => format!("stiffness {}", num(*k)),
                    P::Bush { k, .. } => format!("K1 {}", num(k[0])),
                };
                vec![
                    id,
                    text(entity::shown_title(m, Kind::Property, r.id)),
                    text(entity::property_type_name(&p.data)),
                    text(summary),
                ]
            }
            Kind::LoadSet => {
                let l = m.load_sets.get(&r.id)?;
                vec![
                    id,
                    text(entity::shown_title(m, Kind::LoadSet, r.id)),
                    Cell::Int(l.loads.len() as u32),
                ]
            }
            Kind::LoadCombination => {
                let c = m.load_combinations.get(&r.id)?;
                let terms: Vec<String> = c
                    .terms
                    .iter()
                    .map(|(f, set)| format!("{} x set {set}", num(*f)))
                    .collect();
                vec![
                    id,
                    text(entity::shown_title(m, Kind::LoadCombination, r.id)),
                    text(num(c.scale)),
                    text(terms.join(", ")),
                ]
            }
            Kind::Load => {
                let l = m.load_sets.get(&r.id)?.loads.get(r.sub as usize)?;
                vec![
                    id,
                    Cell::Int(r.sub + 1),
                    text(entity::load_type_name(l)),
                    text(entity::load_description(l)),
                ]
            }
            Kind::ConstraintSet => {
                let c = m.constraint_sets.get(&r.id)?;
                vec![
                    id,
                    text(entity::shown_title(m, Kind::ConstraintSet, r.id)),
                    Cell::Int(c.spcs.len() as u32),
                    Cell::Int(c.equations.len() as u32),
                ]
            }
            Kind::Group => {
                let g = m.groups.get(&r.id)?;
                vec![
                    id,
                    text(entity::shown_title(m, Kind::Group, r.id)),
                    Cell::Int(g.nodes.len() as u32),
                    Cell::Int(g.elements.len() as u32),
                ]
            }
            Kind::Connection => {
                let c = m.connections.get(&r.id)?;
                vec![
                    id,
                    text(entity::shown_title(m, Kind::Connection, r.id)),
                    text(c.kind.label().to_string()),
                    Cell::Int(c.elements.len() as u32),
                    Cell::Int(c.slaves.len() as u32),
                ]
            }
            Kind::Analysis => {
                let a = m.analyses.get(&r.id)?;
                vec![
                    id,
                    text(entity::shown_title(m, Kind::Analysis, r.id)),
                    text(entity::analysis_kind_name(&a.kind)),
                    text(a.solver.clone()),
                    Cell::Int(a.subcases.len() as u32),
                ]
            }
            Kind::OutputSet => {
                let s = entity::result_set(doc, r.id)?;
                vec![
                    id,
                    text(entity::set_name(s).to_string()),
                    Cell::Int(s.subcase),
                    Cell::Int(s.vectors.len() as u32),
                ]
            }
            Kind::OutputVector => {
                let v = entity::result_set(doc, r.id)?.vectors.get(r.sub as usize)?;
                let (lo, hi) = v.range().unwrap_or((0.0, 0.0));
                vec![
                    id,
                    text(v.name.clone()),
                    Cell::Int(v.values.len() as u32),
                    Cell::Num(lo),
                    Cell::Num(hi),
                ]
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
    state
        .kind
        .filter(|k| have.contains(k))
        .or_else(|| doc.selection.primary.map(|r| r.kind))
}

fn current(doc: &Document, state: &TableState) -> Option<(Vec<&'static str>, Vec<Vec<Cell>>)> {
    let kind = current_kind(doc, state)?;
    let items: Vec<EntityRef> = doc
        .selection
        .items
        .iter()
        .copied()
        .filter(|r| r.kind == kind)
        .collect();
    let (headers, mut rows) = table(doc, kind, &items);
    if let Some((col, up)) = state.sort.filter(|(c, _)| *c < headers.len()) {
        rows.sort_by(|a, b| {
            if up {
                a[col].cmp(&b[col])
            } else {
                b[col].cmp(&a[col])
            }
        });
    }
    Some((headers, rows))
}

/// The table as tab-separated text with a heading line.
pub fn selection_tsv(doc: &Document, state: &TableState) -> String {
    let Some((headers, rows)) = current(doc, state) else {
        return String::new();
    };
    let mut out = headers.join("\t");
    for row in rows {
        out.push_str("\r\n");
        out.push_str(
            &row.iter()
                .map(|c| c.text().replace(['\t', '\r', '\n'], " "))
                .collect::<Vec<_>>()
                .join("\t"),
        );
    }
    out
}

/// A cell's fill and its grid lines.
fn band(ui: &egui::Ui, fill: Option<egui::Color32>, line: egui::Color32) {
    let rect = ui.max_rect().expand2(ui.spacing().item_spacing / 2.0);
    let painter = ui.painter();
    if let Some(fill) = fill {
        painter.rect_filled(rect, crate::theme::tokens::SQUARE, fill);
    }
    let stroke = egui::Stroke::new(stroke::THIN, line);
    painter.vline(rect.right() - 0.5, rect.y_range(), stroke);
    painter.hline(rect.x_range(), rect.bottom() - 0.5, stroke);
}

fn cached(s: &mut AppState, kind: Kind) -> Option<std::sync::Arc<Rows>> {
    let items: Vec<EntityRef> = s
        .doc
        .selection
        .items
        .iter()
        .copied()
        .filter(|r| r.kind == kind)
        .collect();
    let key = (s.doc.revision(), kind, s.table.sort);
    if let Some(c) = &s.table.cached {
        if c.key == key && c.items == items {
            return Some(c.rows.clone());
        }
    }
    let rows = std::sync::Arc::new(current(&s.doc, &s.table)?);
    s.table.cached = Some(Box::new(Cached {
        key,
        items,
        rows: rows.clone(),
    }));
    Some(rows)
}

/// Model data or result values.
fn mode_switch(ui: &mut egui::Ui, s: &mut AppState) {
    ui.add_space(space::XS);
    if ui.selectable_label(!s.table.results.on, "Model").clicked() {
        s.table.results.on = false;
    }
    if ui.selectable_label(s.table.results.on, "Results").clicked() {
        s.table.results.on = true;
    }
    ui.separator();
}

fn show_results(ui: &mut egui::Ui, s: &mut AppState) -> Option<Command> {
    let mut command = None;
    let built = results_rows(s);
    let set_id = s.table.results.cache.as_ref().map(|c| c.0.set);
    ui.horizontal(|ui| {
        mode_switch(ui, s);
        let r = &mut s.table.results;
        for (on, name) in [(false, "Nodal"), (true, "Elemental")] {
            if ui.selectable_label(r.elements == on, name).clicked() && r.elements != on {
                r.elements = on;
                r.chosen.clear();
                r.sort = None;
            }
        }
        ui.separator();
        crate::theme::checkbox(ui, &mut r.all, "All");
        let set = set_id.and_then(|i| s.doc.results.sets.get((i as usize).checked_sub(1)?));
        if let Some(set) = set {
            let at = location(r.elements);
            let now: Vec<String> = built
                .as_ref()
                .map_or_else(Vec::new, |b| b.data.headers[1..].to_vec());
            let close = egui::PopupCloseBehavior::CloseOnClickOutside;
            egui::containers::menu::MenuButton::new(format!("Vectors ({})", now.len()))
                .config(egui::containers::menu::MenuConfig::new().close_behavior(close))
                .ui(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            let mut any = false;
                            for (group, list) in crate::post::vectors::grouped(set) {
                                let here: Vec<&str> = list
                                    .iter()
                                    .filter_map(|&i| set.vectors.get(i))
                                    .filter(|v| v.location == at)
                                    .map(|v| v.name.as_str())
                                    .collect();
                                if here.is_empty() {
                                    continue;
                                }
                                any = true;
                                ui.weak(group);
                                for name in here {
                                    let mut on = now.iter().any(|n| n == name);
                                    if crate::theme::checkbox(ui, &mut on, name).changed() {
                                        r.chosen.clone_from(&now);
                                        r.chosen.retain(|n| n != name);
                                        if on {
                                            r.chosen.push(name.to_string());
                                        }
                                        r.sort = None;
                                    }
                                }
                            }
                            if !any {
                                ui.weak("None of this kind in the output set.");
                            }
                        });
                });
            // The run's trace has its own line below.
            let title = match &set.provenance {
                Some(_) => set.title.split(" [").next().unwrap_or(&set.title),
                None => &set.title,
            };
            ui.weak(title);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(space::XS);
            if ui.button("Save as CSV").clicked() {
                command = Some(Command::Post(Action::SaveResultsCsv));
            }
            if ui.button("Copy table").clicked() {
                command = Some(Command::Post(Action::CopyResults));
            }
            if let Some(b) = &built {
                ui.weak(format!("{} row(s)", b.data.ids.len()));
            }
        });
    });
    let computed = set_id
        .and_then(|i| s.doc.results.sets.get((i as usize).checked_sub(1)?))
        .and_then(|set| set.provenance.as_ref());
    if let Some(p) = computed {
        let rows: Vec<String> = p.rows().iter().map(|(l, v)| format!("{l}: {v}")).collect();
        ui.weak(format!("Computed by {}. Deck: {}", p.summary(), p.deck))
            .on_hover_text(rows.join("\n"));
    }
    ui.separator();
    let message = |ui: &mut egui::Ui, text: &str| {
        ui.vertical_centered(|ui| ui.weak(text));
    };
    let Some(b) = built else {
        message(ui, "No results loaded.");
        return command;
    };
    if b.data.headers.len() < 2 {
        message(ui, "The output set has no vector of this kind.");
        return command;
    }
    if b.data.ids.is_empty() {
        message(ui, "Select nodes or elements, or tick All.");
        return command;
    }

    let palette = s.palette();
    let format = s.settings.post.value_format;
    let row_h = ui.spacing().interact_size.y;
    let footer = 4.0 * row_h + 12.0;
    let available = (ui.available_height() - footer - row_h).max(row_h * 2.0);
    let mut clicked = None;
    let mut picked = None;
    // Where each column sits, so the footer lines up under it.
    let mut columns: Vec<egui::Rangef> = Vec::new();
    egui::ScrollArea::horizontal()
        .id_salt("results-x")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            TableBuilder::new(ui)
                .id_salt(("results", b.data.headers.len()))
                .striped(true)
                .sense(egui::Sense::hover())
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::initial(80.0).at_least(60.0))
                .columns(
                    Column::initial(170.0)
                        .at_least(80.0)
                        .resizable(true)
                        .clip(true),
                    b.data.columns.len(),
                )
                .min_scrolled_height(0.0)
                .max_scroll_height(available)
                .header(row_h, |mut header| {
                    for (i, h) in b.data.headers.iter().enumerate() {
                        header.col(|ui| {
                            columns.push(ui.max_rect().x_range());
                            band(ui, Some(rgb(palette.header)), rgb(palette.gridline));
                            let mark = match s.table.results.sort {
                                Some((c, true)) if c == i => " ▲",
                                Some((c, false)) if c == i => " ▼",
                                _ => "",
                            };
                            let title = egui::RichText::new(format!("{h}{mark}"))
                                .font(crate::theme::semibold(
                                    egui::TextStyle::Body.resolve(ui.style()).size,
                                ))
                                .color(rgb(palette.highlighted));
                            if ui.add(egui::Button::new(title).frame(false)).clicked() {
                                clicked = Some(i);
                            }
                        });
                    }
                })
                .body(|body| {
                    body.rows(row_h, b.order.len(), |mut row| {
                        let r = b.order.get(row.index()).map_or(0, |&r| r as usize);
                        let id = b.data.ids.get(r).copied().unwrap_or(0);
                        row.col(|ui| {
                            band(ui, None, rgb(palette.gridline));
                            let cell = ui
                                .add(egui::Label::new(id.to_string()).sense(egui::Sense::click()));
                            cell.widget_info(|| {
                                let name = format!("Select {id}");
                                egui::WidgetInfo::labeled(egui::Role::Button, true, name)
                            });
                            if cell.clicked() {
                                picked = Some(id);
                            }
                        });
                        for column in &b.data.columns {
                            let v = column.get(r).copied().unwrap_or(f64::NAN);
                            row.col(|ui| {
                                band(ui, None, rgb(palette.gridline));
                                ui.add(egui::Label::new(format.value(v)).extend());
                            });
                        }
                    });
                });
            // Footer under the same columns.
            type Pick = fn(&results::Stats) -> f64;
            let lines: [(&str, Pick); 4] = [
                ("Min", |s| s.min),
                ("Max", |s| s.max),
                ("Sum", |s| s.sum),
                ("Average", |s| s.average),
            ];
            let width = ui.available_width();
            let (area, _) =
                ui.allocate_exact_size(egui::vec2(width, row_h * 4.0), egui::Sense::hover());
            let font = egui::TextStyle::Body.resolve(ui.style());
            for (line, (name, pick)) in lines.into_iter().enumerate() {
                let y = area.top() + row_h * (line as f32 + 0.5);
                for (i, x) in columns.iter().enumerate() {
                    let text = match i.checked_sub(1) {
                        None => name.to_string(),
                        Some(k) => {
                            let st = b.stats.get(k).and_then(Option::as_ref);
                            st.map_or_else(|| "-".to_string(), |st| format.value(pick(st)))
                        }
                    };
                    let clip = egui::Rect::from_x_y_ranges(*x, area.y_range());
                    let at = egui::pos2(x.min, y);
                    let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
                    painter.text(
                        at,
                        egui::Align2::LEFT_CENTER,
                        text,
                        font.clone(),
                        rgb(palette.text),
                    );
                }
            }
            ui.painter().hline(
                area.x_range(),
                area.top(),
                egui::Stroke::new(stroke::THIN, rgb(palette.gridline)),
            );
        });
    if let Some(i) = clicked {
        let up = !matches!(s.table.results.sort, Some((c, true)) if c == i);
        s.table.results.sort = Some((i, up));
    }
    // Clicking an id marks it in the graphics window, without shrinking the list.
    if let Some(id) = picked.filter(|_| s.table.results.all) {
        let kind = if s.table.results.elements {
            Kind::Element
        } else {
            Kind::Node
        };
        let entity = EntityRef::new(kind, id);
        s.doc.selection.set(entity);
        crate::script::record::picked(s, entity);
    }
    command
}

pub fn show(ui: &mut egui::Ui, s: &mut AppState) -> Option<Command> {
    let before = crate::script::record::table_of(&s.table);
    let command = contents(ui, s);
    let now = crate::script::record::table_of(&s.table);
    let keys = crate::script::record::TABLE_KEYS;
    crate::script::record::options(s, "app.data_table", &keys, &before, &now);
    command
}

fn contents(ui: &mut egui::Ui, s: &mut AppState) -> Option<Command> {
    if s.table.results.on {
        return show_results(ui, s);
    }
    let Some(kind) = current_kind(&s.doc, &s.table) else {
        ui.horizontal(|ui| mode_switch(ui, s));
        ui.add_space(space::M);
        ui.vertical_centered(|ui| {
            ui.weak("Nothing selected. Pick entities in Model Info to list them here.")
        });
        return None;
    };
    let listed = cached(s, kind)?;
    let (headers, rows) = (&listed.0, &listed.1);
    let mut command = None;
    ui.horizontal(|ui| {
        mode_switch(ui, s);
        for k in kinds(&s.doc) {
            crate::icons::image(ui, crate::icons::for_kind(k), 16.0);
            if ui.selectable_label(k == kind, k.label()).clicked() {
                s.table.kind = Some(k);
                s.table.sort = None;
            }
        }
        ui.weak(format!("{} row(s)", rows.len()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(space::XS);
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
    egui::ScrollArea::horizontal()
        .id_salt("table-x")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            TableBuilder::new(ui)
                .id_salt(("data", kind.key()))
                .striped(true)
                .sense(egui::Sense::hover())
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .columns(
                    Column::auto().at_least(50.0).resizable(true),
                    headers.len() - 1,
                )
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
                            let title = egui::RichText::new(format!("{h}{mark}"))
                                .font(crate::theme::semibold(
                                    egui::TextStyle::Body.resolve(ui.style()).size,
                                ))
                                .color(rgb(palette.highlighted));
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
        let mut model = crate::demo::model();
        crate::model_ops::create(
            &mut model,
            Kind::LoadCombination,
            crate::model_ops::PropKind::Shell,
            0,
        );
        // The example has no geometry of its own.
        model
            .geometry
            .add_rectangle([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], true, 1e-9)
            .unwrap_or_else(|e| panic!("{e}"));
        model
            .geometry
            .add_box([0.0, 0.0, 5.0], [1.0; 3], 1e-9)
            .unwrap_or_else(|e| panic!("{e}"));
        model.connections.insert(1, Default::default());
        let mut doc = Document::new(model, 1);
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
    fn results_mode_lists_chosen_nodes_and_keeps_its_rows_until_something_changes() {
        let mut s = AppState::new(crate::settings::Settings::default(), None);
        let model = crate::demo::model();
        let results = crate::demo::sample_results(&model);
        let mut doc = Document::new(model, 5);
        doc.results = results;
        doc.activate_defaults();
        s.set_document(doc);
        let empty = results_rows(&mut s).expect("results");
        assert!(empty.data.ids.is_empty());
        s.table.results.all = true;
        let all = results_rows(&mut s).expect("results");
        assert_eq!(all.data.ids.len(), s.doc.model.nodes.len());
        assert!(all.stats.first().is_some_and(Option::is_some));
        let again = results_rows(&mut s).expect("results");
        assert!(std::sync::Arc::ptr_eq(&all, &again));
        assert!(results_text(&mut s, ',').is_some_and(|t| t.starts_with("Node,")));
        s.table.results.elements = true;
        assert!(results_rows(&mut s).is_some());
    }

    #[test]
    fn copied_text_is_sorted_and_tab_separated() {
        let mut doc = Document::new(crate::demo::model(), 1);
        doc.selection.set_many([
            EntityRef::new(Kind::Material, 1),
            EntityRef::new(Kind::Material, 2),
        ]);
        let state = TableState {
            sort: Some((0, false)),
            ..TableState::default()
        };
        let tsv = selection_tsv(&doc, &state);
        let lines: Vec<&str> = tsv.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("ID\tTitle") && lines[1].starts_with("2\t"));
    }
}
