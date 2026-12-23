//! The Model Info tree. Rows are built from the document each frame and only
//! the visible ones are drawn, so large models stay responsive.

use crate::commands::Command;
use crate::document::Document;
use crate::entity::{self, EntityRef, Kind};
use crate::icons;
use crate::state::AppState;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, Align2, FontId, Sense};
use sf_model::{ElementKind, ResultKind};
use std::collections::BTreeSet;

/// Most entities listed under one branch; the rest are reachable in the Data Table.
const BRANCH_LIMIT: usize = 500;

pub struct TreeState {
    open: BTreeSet<String>,
    /// Row the next shift-click extends from.
    anchor: Option<EntityRef>,
    scroll_to: Option<EntityRef>,
}

impl Default for TreeState {
    fn default() -> Self {
        let open = [
            "coord", "conn", "model", "materials", "properties", "loads", "constraints", "mesh", "elements", "groups",
            "analyses", "results",
        ];
        TreeState { open: open.map(String::from).into(), anchor: None, scroll_to: None }
    }
}

impl TreeState {
    pub fn reset(&mut self) {
        *self = TreeState::default();
    }

    /// Opens the branches above an entity and scrolls to it.
    pub fn reveal(&mut self, doc: &Document, r: EntityRef) {
        let parents: Vec<String> = match r.kind {
            Kind::CoordSys => vec!["coord".into()],
            Kind::Node => vec!["mesh".into(), "nodes".into()],
            Kind::Element => match doc.model.elements.get(&r.id) {
                Some(e) => vec!["mesh".into(), "elements".into(), format!("kind:{}", entity::element_kind_name(e.kind))],
                None => vec![],
            },
            Kind::Material => vec!["model".into(), "materials".into()],
            Kind::Property => vec!["model".into(), "properties".into()],
            Kind::LoadSet => vec!["model".into(), "loads".into()],
            Kind::Load => vec!["model".into(), "loads".into(), format!("loadset:{}", r.id)],
            Kind::ConstraintSet => vec!["model".into(), "constraints".into()],
            Kind::Group => vec!["groups".into()],
            Kind::Analysis => vec!["analyses".into()],
            Kind::OutputSet => vec!["results".into()],
            Kind::OutputVector => vec!["results".into(), format!("output:{}", r.id)],
        };
        self.open.extend(parents);
        self.scroll_to = Some(r);
    }
}

#[derive(Clone)]
struct Row {
    depth: usize,
    /// Set on rows that can be opened and closed.
    branch: Option<String>,
    label: String,
    entity: Option<EntityRef>,
    /// What clicking a heading row selects.
    group: Vec<EntityRef>,
    active: bool,
    hidden: bool,
}

struct Builder<'a> {
    doc: &'a Document,
    open: &'a BTreeSet<String>,
    rows: Vec<Row>,
}

impl Builder<'_> {
    /// Adds a branch row and returns whether its children should be added.
    fn branch(&mut self, depth: usize, key: &str, label: String, entity: Option<EntityRef>, group: Vec<EntityRef>) -> bool {
        self.push(depth, Some(key.to_string()), label, entity, group);
        self.open.contains(key)
    }

    fn push(&mut self, depth: usize, branch: Option<String>, label: String, entity: Option<EntityRef>, group: Vec<EntityRef>) {
        let a = self.doc.active;
        let active = entity.is_some_and(|r| {
            let slot = match r.kind {
                Kind::Material => a.material,
                Kind::Property => a.property,
                Kind::LoadSet => a.load_set,
                Kind::ConstraintSet => a.constraint_set,
                Kind::Group => a.group,
                Kind::OutputSet => a.output_set,
                _ => None,
            };
            slot == Some(r.id)
        });
        let hidden = entity.is_some_and(|r| self.doc.hidden.contains(&r));
        self.rows.push(Row { depth, branch, label, entity, group, active, hidden });
    }

    fn leaves(&mut self, depth: usize, items: &[EntityRef]) {
        for r in items.iter().take(BRANCH_LIMIT) {
            let title = entity::title(self.doc, *r);
            let label = match r.kind {
                Kind::Node => format!("Node {}", r.id),
                Kind::Element => format!("Element {}", r.id),
                Kind::Load => title,
                Kind::OutputVector => title,
                _ => format!("{}..{}", r.id, title),
            };
            self.push(depth, None, label, Some(*r), Vec::new());
        }
        if items.len() > BRANCH_LIMIT {
            let more = format!("... {} more (select the heading to see all in Data Table)", items.len() - BRANCH_LIMIT);
            self.push(depth, None, more, None, Vec::new());
        }
    }

    fn simple(&mut self, depth: usize, key: &str, name: &str, kind: Kind) {
        let items = entity::all_of(self.doc, kind);
        if self.branch(depth, key, format!("{name}  ({})", items.len()), None, items.clone()) {
            self.leaves(depth + 1, &items);
        }
    }

    fn build(mut self) -> Vec<Row> {
        let m = &self.doc.model;
        self.simple(0, "coord", "Coordinate Systems", Kind::CoordSys);
        self.branch(0, "geometry", "Geometry  (stage 3)".into(), None, Vec::new());

        let of_kind = |k: ElementKind| -> Vec<EntityRef> {
            m.elements.values().filter(|e| e.kind == k).map(|e| EntityRef::new(Kind::Element, e.id)).collect()
        };
        let (rigid, interp) = (of_kind(ElementKind::Rigid), of_kind(ElementKind::Interp));
        if self.branch(0, "conn", format!("Connections  ({})", rigid.len() + interp.len()), None, Vec::new()) {
            self.push(1, None, format!("Rigid  ({})", rigid.len()), None, rigid);
            self.push(1, None, format!("Interpolation  ({})", interp.len()), None, interp);
        }

        if self.branch(0, "model", "Model".into(), None, Vec::new()) {
            self.simple(1, "materials", "Materials", Kind::Material);
            self.simple(1, "properties", "Properties", Kind::Property);
            let sets = entity::all_of(self.doc, Kind::LoadSet);
            if self.branch(1, "loads", format!("Loads  ({})", sets.len()), None, sets) {
                for set in m.load_sets.values() {
                    let loads: Vec<EntityRef> =
                        (0..set.loads.len() as u32).map(|i| EntityRef::sub(Kind::Load, set.id, i)).collect();
                    let label = format!("{}..{}  ({})", set.id, set.title, set.loads.len());
                    let r = EntityRef::new(Kind::LoadSet, set.id);
                    if self.branch(2, &format!("loadset:{}", set.id), label, Some(r), Vec::new()) {
                        self.leaves(3, &loads);
                    }
                }
            }
            self.simple(1, "constraints", "Constraints", Kind::ConstraintSet);
        }

        if self.branch(0, "mesh", "Mesh".into(), None, Vec::new()) {
            self.simple(1, "nodes", "Nodes", Kind::Node);
            let all = entity::all_of(self.doc, Kind::Element);
            if self.branch(1, "elements", format!("Elements  ({})", all.len()), None, all) {
                let mut kinds: Vec<ElementKind> = Vec::new();
                for e in m.elements.values() {
                    if !kinds.contains(&e.kind) {
                        kinds.push(e.kind);
                    }
                }
                kinds.sort_by_key(|k| *k as u8);
                for k in kinds {
                    let items = of_kind(k);
                    let name = entity::element_kind_name(k);
                    let label = format!("{name}  ({})", items.len());
                    if self.branch(2, &format!("kind:{name}"), label, None, items.clone()) {
                        self.leaves(3, &items);
                    }
                }
            }
        }

        self.simple(0, "groups", "Groups", Kind::Group);
        self.simple(0, "analyses", "Analyses", Kind::Analysis);
        let sets = entity::all_of(self.doc, Kind::OutputSet);
        if self.branch(0, "results", format!("Results  ({})", sets.len()), None, sets) {
            for (i, set) in self.doc.results.sets.iter().enumerate() {
                let id = i as u32 + 1;
                let kind = match set.kind {
                    ResultKind::Static => String::new(),
                    ResultKind::Mode { frequency_hz, .. } => format!("  {} Hz", entity::num(frequency_hz)),
                    ResultKind::Buckling { factor, .. } => format!("  factor {}", entity::num(factor)),
                    ResultKind::Step { time } => format!("  t = {}", entity::num(time)),
                };
                let vectors: Vec<EntityRef> =
                    (0..set.vectors.len() as u32).map(|v| EntityRef::sub(Kind::OutputVector, id, v)).collect();
                let r = EntityRef::new(Kind::OutputSet, id);
                if self.branch(1, &format!("output:{id}"), format!("{id}..{}{kind}", set.title), Some(r), Vec::new()) {
                    self.leaves(2, &vectors);
                }
            }
        }
        self.rows
    }
}

/// What the "New" item of a row's context menu creates.
fn new_kind(row: &Row) -> Option<Kind> {
    let kind = row.entity.map(|r| r.kind).or_else(|| match row.branch.as_deref() {
        Some("coord") => Some(Kind::CoordSys),
        Some("materials") => Some(Kind::Material),
        Some("properties") => Some(Kind::Property),
        Some("loads") => Some(Kind::LoadSet),
        Some("constraints") => Some(Kind::ConstraintSet),
        Some("nodes") => Some(Kind::Node),
        Some("groups") => Some(Kind::Group),
        _ => None,
    })?;
    matches!(
        kind,
        Kind::CoordSys | Kind::Material | Kind::Property | Kind::LoadSet | Kind::ConstraintSet | Kind::Node | Kind::Group
    )
    .then_some(kind)
}

fn context_menu(ui: &mut egui::Ui, s: &AppState, row: &Row, out: &mut Option<Command>) {
    ui.set_min_width(160.0);
    let mut item = |ui: &mut egui::Ui, label: &str, cmd: Command| {
        let enabled = cmd.enabled(s);
        let r = ui.add_enabled(enabled, egui::Button::new(label));
        if r.clicked() {
            *out = Some(cmd);
            ui.close();
        }
    };
    if let Some(k) = new_kind(row) {
        item(ui, "New", Command::Create(k));
    }
    item(ui, "Edit", Command::EditSelected);
    item(ui, "Copy", Command::CopySelected);
    item(ui, "Delete", Command::DeleteSelected);
    ui.separator();
    item(ui, "Show / Hide", Command::ToggleVisibility);
    item(ui, "Activate", Command::ActivateSelected);
    if let Some(k) = row.entity.map(|r| r.kind).or_else(|| row.group.first().map(|r| r.kind)) {
        item(ui, "Select All", Command::SelectKind(k));
        item(ui, "List", Command::List(k));
    }
}

/// Applies a click on `row` to the selection.
fn click(s: &mut AppState, rows: &[Row], index: usize, ctrl: bool, shift: bool) {
    let row = &rows[index];
    let Some(r) = row.entity else {
        if !row.group.is_empty() {
            s.doc.selection.set_many(row.group.iter().copied());
        }
        return;
    };
    let anchor = s.tree.anchor.and_then(|a| rows.iter().position(|x| x.entity == Some(a)));
    match anchor {
        Some(a) if shift => {
            let (lo, hi) = (a.min(index), a.max(index));
            s.doc.selection.set_many(rows[lo..=hi].iter().filter_map(|x| x.entity).filter(|e| e.kind == r.kind));
            s.doc.selection.primary = Some(r);
        }
        _ => {
            if ctrl {
                s.doc.selection.toggle(r);
            } else {
                s.doc.selection.set(r);
            }
            s.tree.anchor = Some(r);
        }
    }
}

pub fn show(ui: &mut egui::Ui, s: &mut AppState) -> Option<Command> {
    let rows = Builder { doc: &s.doc, open: &s.tree.open, rows: Vec::new() }.build();
    let palette = s.palette();
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    let height = (size + 7.0).round();
    let mut command = None;
    let mut toggle = None;
    let mut clicked = None;

    ui.spacing_mut().item_spacing.y = 0.0;
    let mut area = egui::ScrollArea::vertical().id_salt("tree").auto_shrink([false, false]);
    if let Some(target) = s.tree.scroll_to.take() {
        if let Some(i) = rows.iter().position(|r| r.entity == Some(target)) {
            // Keep a third of the pane above the revealed row.
            area = area.vertical_scroll_offset((i as f32 * height - ui.available_height() / 3.0).max(0.0));
        }
    }
    area.show_rows(ui, height, rows.len(), |ui, range| {
        for i in range {
            let row = &rows[i];
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::click());
            let selected = row.entity.is_some_and(|r| s.doc.selection.contains(r));
            let painter = ui.painter_at(rect);
            if selected {
                painter.rect_filled(rect, 0.0, crate::theme::rgb(palette.selection));
                let edge = egui::Rect::from_min_size(rect.min, egui::vec2(2.0, rect.height()));
                painter.rect_filled(edge, 0.0, crate::theme::rgb(palette.accent));
            } else if response.hovered() {
                painter.rect_filled(rect, 0.0, crate::theme::rgb(palette.hover));
            }
            let x = rect.left() + 6.0 + row.depth as f32 * 14.0;
            let mid = rect.center().y;
            let weak = crate::theme::rgb(palette.weak);
            if let Some(key) = &row.branch {
                let open = s.tree.open.contains(key);
                let icon = if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT };
                let (glyph, font) = if s.icons {
                    (icon.glyph.to_string(), FontId::new(size * 0.7, egui::FontFamily::Name(crate::theme::ICONS.into())))
                } else {
                    (icon.text.to_string(), FontId::proportional(size))
                };
                painter.text(egui::pos2(x + 5.0, mid), Align2::CENTER_CENTER, glyph, font, weak);
            }
            let color = if row.hidden {
                weak
            } else if row.active {
                crate::theme::rgb(palette.accent)
            } else {
                crate::theme::rgb(palette.text)
            };
            // Active sets carry a marker as well as the accent colour.
            let mut text = row.label.clone();
            if row.active {
                text = format!("● {text}");
            }
            if row.hidden {
                text = format!("(hidden)  {text}");
            }
            // Long titles end in an ellipsis; the full text is shown on hover.
            let mut job = LayoutJob::simple_singleline(text.clone(), FontId::proportional(size), color);
            job.wrap = TextWrapping::truncate_at_width((rect.right() - x - 18.0).max(10.0));
            let galley = painter.layout_job(job);
            let cut = galley.elided;
            painter.galley(egui::pos2(x + 14.0, mid - galley.size().y / 2.0), galley, color);
            let spoken = if row.active { format!("{}, active", row.label) } else { text.clone() };
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &spoken));
            let response = if cut { response.on_hover_text(&text) } else { response };

            let on_chevron = response.interact_pointer_pos().is_some_and(|p| p.x < x + 13.0 && p.x > x - 6.0);
            if response.clicked() {
                if row.branch.is_some() && (on_chevron || (row.entity.is_none() && row.group.is_empty())) {
                    toggle = row.branch.clone();
                } else {
                    let m = ui.input(|i| i.modifiers);
                    clicked = Some((i, m.command, m.shift));
                }
            }
            if response.double_clicked() && !on_chevron {
                match row.entity {
                    Some(r) => command = Some(Command::Edit(r)),
                    None => toggle = row.branch.clone(),
                }
            }
            if response.secondary_clicked() && !selected {
                clicked = Some((i, false, false));
            }
            response.context_menu(|ui| context_menu(ui, s, row, &mut command));
        }
    });

    if let Some(key) = toggle {
        if !s.tree.open.remove(&key) {
            s.tree.open.insert(key);
        }
    }
    if let Some((i, ctrl, shift)) = clicked {
        click(s, &rows, i, ctrl, shift);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_fills_the_tree() {
        let doc = Document::new(crate::demo::model(), 1);
        let state = TreeState::default();
        let labels: Vec<String> =
            Builder { doc: &doc, open: &state.open, rows: Vec::new() }.build().into_iter().map(|r| r.label).collect();
        for want in ["Coordinate Systems  (1)", "Rigid  (1)", "Materials  (2)", "Quad4  (48)", "Bar  (24)", "Groups  (2)", "Analyses  (2)"] {
            assert!(labels.iter().any(|l| l == want), "{want} missing from {labels:?}");
        }
    }

    #[test]
    fn reveal_opens_the_parents() {
        let doc = Document::new(crate::demo::model(), 1);
        let mut state = TreeState::default();
        let r = EntityRef::new(Kind::Element, 1);
        state.reveal(&doc, r);
        let rows = Builder { doc: &doc, open: &state.open, rows: Vec::new() }.build();
        assert!(rows.iter().any(|row| row.entity == Some(r)));
    }
}
