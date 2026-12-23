//! The Model Info tree. Rows are built from the document each frame and only
//! the visible ones are drawn, so large models stay responsive.

use crate::commands::Command;
use crate::document::Document;
use crate::entity::{self, EntityRef, Kind};
use crate::icons::{self, Icon};
use crate::post::format::NumberFormat;
use crate::theme::{space, stroke};

use crate::state::AppState;
use crate::theme::rgb;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, FontId, Sense, Stroke};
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
            "coord",
            "conn",
            "model",
            "materials",
            "properties",
            "loads",
            "constraints",
            "geometry",
            "mesh",
            "elements",
            "groups",
            "analyses",
            "results",
        ];
        TreeState {
            open: open.map(String::from).into(),
            anchor: None,
            scroll_to: None,
        }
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
                Some(e) => vec![
                    "mesh".into(),
                    "elements".into(),
                    format!("kind:{}", entity::element_kind_name(e.kind)),
                ],
                None => vec![],
            },
            Kind::Material => vec!["model".into(), "materials".into()],
            Kind::Property => vec!["model".into(), "properties".into()],
            Kind::LoadSet => vec!["model".into(), "loads".into()],
            Kind::LoadCombination => vec!["model".into(), "combinations".into()],
            Kind::Load => vec!["model".into(), "loads".into(), format!("loadset:{}", r.id)],
            Kind::ConstraintSet => vec!["model".into(), "constraints".into()],
            Kind::Group => vec!["groups".into()],
            Kind::Connection => vec!["conn".into()],
            Kind::Analysis => vec!["analyses".into()],
            Kind::OutputSet => vec!["results".into()],
            Kind::OutputVector => vec!["results".into(), format!("output:{}", r.id)],
            Kind::Point => vec!["geometry".into(), "points".into()],
            Kind::Curve => vec!["geometry".into(), "curves".into()],
            Kind::Surface => vec!["geometry".into(), "surfaces".into()],
            Kind::Solid => vec!["geometry".into(), "solids".into()],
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
    icon: Icon,
    /// What the row's tick box shows and hides; empty means no box.
    boxed: Vec<EntityRef>,
}

struct Builder<'a> {
    doc: &'a Document,
    open: &'a BTreeSet<String>,
    rows: Vec<Row>,
    /// Treat every branch as open (Expand All).
    everything: bool,
    /// How mode frequencies and buckling factors are written.
    value_format: NumberFormat,
}

/// Kinds the Model Info tree offers a visibility box for.
fn can_hide(k: Kind) -> bool {
    matches!(
        k,
        Kind::CoordSys
            | Kind::Node
            | Kind::Element
            | Kind::LoadSet
            | Kind::Load
            | Kind::ConstraintSet
            | Kind::Group
            | Kind::Point
            | Kind::Curve
            | Kind::Surface
            | Kind::Solid
    )
}

fn heading_icon(key: &str) -> Icon {
    match key {
        "coord" => Icon::Coord,
        "points" => Icon::GeoPoint,
        "curves" => Icon::GeoCurve,
        "surfaces" => Icon::GeoSurface,
        "geoloads" => Icon::LoadSet,
        "geometry" => Icon::GeoSolid,
        "conn" => Icon::Connection,
        "model" => Icon::Model,
        "materials" => Icon::Material,
        "properties" => Icon::Property,
        "loads" | "combinations" => Icon::LoadSet,
        "constraints" => Icon::ConstraintSet,
        "mesh" => Icon::Mesh,
        "nodes" => Icon::Node,
        "groups" => Icon::Group,
        "analyses" => Icon::Analysis,
        "results" => Icon::OutputSet,
        _ => Icon::Element,
    }
}

impl Builder<'_> {
    /// Adds a branch row and returns whether its children should be added.
    fn branch(
        &mut self,
        depth: usize,
        key: &str,
        label: String,
        entity: Option<EntityRef>,
        group: Vec<EntityRef>,
    ) -> bool {
        let icon = match entity {
            Some(r) => icons::for_kind(r.kind),
            None => heading_icon(key),
        };
        self.push(depth, Some(key.to_string()), label, entity, group);
        if let Some(row) = self.rows.last_mut() {
            row.icon = icon;
        }
        self.everything || self.open.contains(key)
    }

    fn set_icon(&mut self, icon: Icon) {
        if let Some(row) = self.rows.last_mut() {
            row.icon = icon;
        }
    }

    fn icon_of(&self, r: EntityRef) -> Icon {
        let m = &self.doc.model;
        match r.kind {
            Kind::Element => m.elements.get(&r.id).map(|e| icons::for_element(e.kind)),
            Kind::Load => m
                .load_sets
                .get(&r.id)
                .and_then(|s| s.loads.get(r.sub as usize))
                .map(icons::for_load),
            _ => None,
        }
        .unwrap_or_else(|| icons::for_kind(r.kind))
    }

    fn push(
        &mut self,
        depth: usize,
        branch: Option<String>,
        label: String,
        entity: Option<EntityRef>,
        group: Vec<EntityRef>,
    ) {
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
        let icon = entity.map_or(Icon::Element, |r| self.icon_of(r));
        let boxed = match entity {
            Some(r) if can_hide(r.kind) => vec![r],
            None if group.first().is_some_and(|r| can_hide(r.kind)) => group.clone(),
            _ => Vec::new(),
        };
        self.rows.push(Row {
            depth,
            branch,
            label,
            entity,
            group,
            active,
            hidden,
            icon,
            boxed,
        });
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
            let more = format!(
                "... {} more (select the heading to see all in Data Table)",
                items.len() - BRANCH_LIMIT
            );
            self.push(depth, None, more, None, Vec::new());
            self.set_icon(Icon::List);
        }
    }

    fn simple(&mut self, depth: usize, key: &str, name: &str, kind: Kind) {
        let items = entity::all_of(self.doc, kind);
        if self.branch(
            depth,
            key,
            format!("{name}  ({})", items.len()),
            None,
            items.clone(),
        ) {
            self.leaves(depth + 1, &items);
        }
    }

    fn build(mut self) -> Vec<Row> {
        let m = &self.doc.model;
        self.simple(0, "coord", "Coordinate Systems", Kind::CoordSys);
        let parts: Vec<EntityRef> = [Kind::Point, Kind::Curve, Kind::Surface, Kind::Solid]
            .iter()
            .flat_map(|&k| entity::all_of(self.doc, k))
            .collect();
        if self.branch(
            0,
            "geometry",
            format!("Geometry  ({})", parts.len()),
            None,
            parts,
        ) {
            self.simple(1, "points", "Points", Kind::Point);
            self.simple(1, "curves", "Curves", Kind::Curve);
            self.simple(1, "surfaces", "Surfaces", Kind::Surface);
            self.simple(1, "solids", "Solids", Kind::Solid);
            let lines = crate::geometry::attachment_lines(m);
            let label = format!("Loads and Constraints  ({})", lines.len());
            if self.branch(1, "geoloads", label, None, Vec::new()) {
                for line in lines {
                    self.push(2, None, line, None, Vec::new());
                    self.set_icon(Icon::Load);
                }
            }
        }

        let of_kind = |k: ElementKind| -> Vec<EntityRef> {
            m.elements
                .values()
                .filter(|e| e.kind == k)
                .map(|e| EntityRef::new(Kind::Element, e.id))
                .collect()
        };
        let (rigid, interp) = (of_kind(ElementKind::Rigid), of_kind(ElementKind::Interp));
        if self.branch(
            0,
            "conn",
            format!("Connections  ({})", rigid.len() + interp.len()),
            None,
            entity::all_of(self.doc, Kind::Connection),
        ) {
            for r in entity::all_of(self.doc, Kind::Connection) {
                self.push(1, None, entity::title(self.doc, r), Some(r), vec![r]);
                self.set_icon(Icon::Connection);
            }
            self.push(1, None, format!("Rigid  ({})", rigid.len()), None, rigid);
            self.set_icon(Icon::Rigid);
            self.push(
                1,
                None,
                format!("Interpolation  ({})", interp.len()),
                None,
                interp,
            );
            self.set_icon(Icon::Interp);
        }

        if self.branch(0, "model", "Model".into(), None, Vec::new()) {
            self.simple(1, "materials", "Materials", Kind::Material);
            self.simple(1, "properties", "Properties", Kind::Property);
            let sets = entity::all_of(self.doc, Kind::LoadSet);
            if self.branch(1, "loads", format!("Loads  ({})", sets.len()), None, sets) {
                for set in m.load_sets.values() {
                    let loads: Vec<EntityRef> = (0..set.loads.len() as u32)
                        .map(|i| EntityRef::sub(Kind::Load, set.id, i))
                        .collect();
                    let name = entity::id_title(m, Kind::LoadSet, set.id);
                    let label = format!("{name}  ({})", set.loads.len());
                    let r = EntityRef::new(Kind::LoadSet, set.id);
                    if self.branch(
                        2,
                        &format!("loadset:{}", set.id),
                        label,
                        Some(r),
                        Vec::new(),
                    ) {
                        self.leaves(3, &loads);
                    }
                }
            }
            self.simple(
                1,
                "combinations",
                "Load Combinations",
                Kind::LoadCombination,
            );
            self.simple(1, "constraints", "Constraints", Kind::ConstraintSet);
        }

        if self.branch(0, "mesh", "Mesh".into(), None, Vec::new()) {
            self.simple(1, "nodes", "Nodes", Kind::Node);
            let all = entity::all_of(self.doc, Kind::Element);
            if self.branch(
                1,
                "elements",
                format!("Elements  ({})", all.len()),
                None,
                all,
            ) {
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
                    let open = self.branch(2, &format!("kind:{name}"), label, None, items.clone());
                    self.set_icon(icons::for_element(k));
                    if open {
                        self.leaves(3, &items);
                    }
                }
            }
        }

        self.simple(0, "groups", "Groups", Kind::Group);
        self.simple(0, "analyses", "Analyses", Kind::Analysis);
        let sets = entity::all_of(self.doc, Kind::OutputSet);
        if self.branch(
            0,
            "results",
            format!("Results  ({})", sets.len()),
            None,
            sets,
        ) {
            for (i, set) in self.doc.results.sets.iter().enumerate() {
                let id = i as u32 + 1;
                let kind = match set.kind {
                    ResultKind::Step { time } => format!("  t = {}", entity::num(time)),
                    _ => String::new(),
                };
                let title = entity::set_title(set, self.value_format);
                let vectors: Vec<EntityRef> = (0..set.vectors.len() as u32)
                    .map(|v| EntityRef::sub(Kind::OutputVector, id, v))
                    .collect();
                let r = EntityRef::new(Kind::OutputSet, id);
                if self.branch(
                    1,
                    &format!("output:{id}"),
                    format!("{id}..{title}{kind}"),
                    Some(r),
                    Vec::new(),
                ) {
                    self.leaves(2, &vectors);
                }
            }
        }
        self.rows
    }
}

/// What the "New" item of a row's context menu creates.
fn new_kind(row: &Row) -> Option<Kind> {
    let kind = row.entity.map(|r| r.kind).or(match row.branch.as_deref() {
        Some("coord") => Some(Kind::CoordSys),
        Some("materials") => Some(Kind::Material),
        Some("properties") => Some(Kind::Property),
        Some("loads") => Some(Kind::LoadSet),
        Some("combinations") => Some(Kind::LoadCombination),
        Some("constraints") => Some(Kind::ConstraintSet),
        Some("nodes") => Some(Kind::Node),
        Some("groups") => Some(Kind::Group),
        _ => None,
    })?;
    matches!(
        kind,
        Kind::CoordSys
            | Kind::Material
            | Kind::Property
            | Kind::LoadSet
            | Kind::LoadCombination
            | Kind::ConstraintSet
            | Kind::Node
            | Kind::Group
    )
    .then_some(kind)
}

fn context_menu(ui: &mut egui::Ui, s: &AppState, row: &Row, out: &mut Option<Command>) {
    ui.set_min_width(170.0);
    let mut item = |ui: &mut egui::Ui, label: &str, cmd: Command| {
        let enabled = cmd.enabled(s);
        let icon = match label {
            "New" => Some(row.icon),
            "Edit" => Some(Icon::Select),
            "Copy" => Some(Icon::Copy),
            "Delete" => Some(Icon::Delete),
            "Show / Hide" => Some(Icon::Visibility),
            "Activate" => Some(Icon::Activate),
            "Select All" => Some(Icon::SelectAll),
            _ => Some(Icon::List),
        };
        if crate::toolbars::menu_item(ui, icon, label, enabled, None).clicked() && enabled {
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
    if let Some(k) = row
        .entity
        .map(|r| r.kind)
        .or_else(|| row.group.first().map(|r| r.kind))
    {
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
    let anchor = s
        .tree
        .anchor
        .and_then(|a| rows.iter().position(|x| x.entity == Some(a)));
    match anchor {
        Some(a) if shift => {
            let (lo, hi) = (a.min(index), a.max(index));
            s.doc.selection.set_many(
                rows[lo..=hi]
                    .iter()
                    .filter_map(|x| x.entity)
                    .filter(|e| e.kind == r.kind),
            );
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

/// The pane's own small toolbar, as FEMAP's Model Info has.
fn pane_toolbar(ui: &mut egui::Ui, s: &mut AppState, command: &mut Option<Command>) {
    let p = s.palette();
    let mut expand = None;
    egui::Frame::new()
        .fill(rgb(p.header))
        .inner_margin(egui::Margin::symmetric(space::XS as i8, space::HAIR as i8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                let size = 16.0;
                if icons::tool_button(ui, Icon::ExpandAll, size, "Expand All", true, false)
                    .on_hover_text("Expand All")
                    .clicked()
                {
                    expand = Some(true);
                }
                if icons::tool_button(ui, Icon::CollapseAll, size, "Collapse All", true, false)
                    .on_hover_text("Collapse All")
                    .clicked()
                {
                    expand = Some(false);
                }
                let groups: [&[(Icon, Command)]; 3] = [
                    &[
                        (Icon::ShowAll, Command::ShowAll),
                        (Icon::Visibility, Command::ToggleVisibility),
                    ],
                    &[
                        (Icon::Select, Command::EditSelected),
                        (Icon::Copy, Command::CopySelected),
                        (Icon::Delete, Command::DeleteSelected),
                    ],
                    &[
                        (Icon::Activate, Command::ActivateSelected),
                        (Icon::ClearSelection, Command::ClearSelection),
                    ],
                ];
                for group in groups {
                    let (r, _) =
                        ui.allocate_exact_size(egui::vec2(6.0, size + 6.0), Sense::hover());
                    ui.painter().vline(
                        r.center().x,
                        r.y_range().shrink(3.0),
                        Stroke::new(stroke::THIN, rgb(p.toolbar_edge)),
                    );
                    for (icon, cmd) in group {
                        let enabled = cmd.enabled(s);
                        let label = cmd.label();
                        let r = icons::tool_button(ui, *icon, size, &label, enabled, false);
                        if enabled {
                            if r.on_hover_text(&label).clicked() {
                                *command = Some(cmd.clone());
                            }
                        } else {
                            r.on_hover_text(format!("{label}\n{}", cmd.disabled_note()));
                        }
                    }
                }
                ui.add_space(ui.available_width());
            });
        });
    match expand {
        Some(true) => {
            let value_format = s.settings.post.value_format;
            let b = Builder {
                doc: &s.doc,
                open: &s.tree.open,
                rows: Vec::new(),
                everything: true,
                value_format,
            };
            let keys: Vec<String> = b.build().into_iter().filter_map(|r| r.branch).collect();
            s.tree.open.extend(keys);
        }
        Some(false) => s.tree.open.clear(),
        None => {}
    }
}

/// A dotted line one pixel wide, for the branches of the tree.
fn dots(painter: &egui::Painter, from: egui::Pos2, to: egui::Pos2, color: egui::Color32) {
    let along = to - from;
    let steps = (along.length() / 3.0) as usize;
    for i in 0..=steps {
        let at = from + along * (i as f32 / steps.max(1) as f32);
        painter.rect_filled(
            egui::Rect::from_center_size(at, egui::Vec2::splat(1.0)),
            0.0,
            color,
        );
    }
}

/// The width the tree needs for none of its rows to be cut off.
pub fn content_width(ctx: &egui::Context, s: &AppState) -> f32 {
    let rows = Builder {
        doc: &s.doc,
        open: &s.tree.open,
        rows: Vec::new(),
        everything: false,
        value_format: s.settings.post.value_format,
    }
    .build();
    let style = ctx.global_style();
    let size = egui::TextStyle::Body.resolve(&style).size;
    let icon = s.settings.chrome.tree_icon_size;
    let font = FontId::proportional(size);
    ctx.fonts_mut(|fonts| {
        rows.iter()
            .take(500)
            .map(|row| {
                let text = fonts.layout_no_wrap(row.label.clone(), font.clone(), egui::Color32::WHITE);
                // Indent, expand box, tick box, icon, the "active" mark, text.
                let tick = if row.boxed.is_empty() { 0.0 } else { 17.0 };
                let mark = if row.active { size } else { 0.0 };
                5.0 + row.depth as f32 * 16.0 + 13.0 + tick + icon + 4.0 + mark + text.size().x
            })
            .fold(0.0, f32::max)
            // A scroll bar and a margin.
            + 20.0
    })
}

pub fn show(ui: &mut egui::Ui, s: &mut AppState) -> Option<Command> {
    let mut command = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    pane_toolbar(ui, s, &mut command);

    let value_format = s.settings.post.value_format;
    let rows = Builder {
        doc: &s.doc,
        open: &s.tree.open,
        rows: Vec::new(),
        everything: false,
        value_format,
    }
    .build();
    let palette = s.palette();
    let chrome = s.settings.chrome.clone();
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    let icon_size = chrome.tree_icon_size;
    let height = (size + 8.0).max(icon_size + 3.0).round();
    let mut toggle = None;
    let mut clicked = None;

    let mut area = egui::ScrollArea::vertical()
        .id_salt("tree")
        .auto_shrink([false, false]);
    if let Some(target) = s.tree.scroll_to.take() {
        if let Some(i) = rows.iter().position(|r| r.entity == Some(target)) {
            // Keep a third of the pane above the revealed row.
            area = area
                .vertical_scroll_offset((i as f32 * height - ui.available_height() / 3.0).max(0.0));
        }
    }
    const INDENT: f32 = 16.0;
    area.show_rows(ui, height, rows.len(), |ui, range| {
        for i in range {
            let row = &rows[i];
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), height), Sense::click());
            let selected = row.entity.is_some_and(|r| s.doc.selection.contains(r));
            let painter = ui.painter_at(rect);
            let round = crate::theme::radii(ui.ctx()).md;
            if selected {
                painter.rect_filled(
                    rect.shrink2(egui::vec2(2.0, 0.0)),
                    round,
                    rgb(palette.selection),
                );
            } else if response.hovered() {
                painter.rect_filled(
                    rect.shrink2(egui::vec2(2.0, 0.0)),
                    round,
                    rgb(palette.hover),
                );
            }
            let x = rect.left() + 5.0 + row.depth as f32 * INDENT;
            let mid = rect.center().y;
            let weak = rgb(palette.weak);
            let line = rgb(palette.toolbar_edge);
            if chrome.tree_lines && row.depth > 0 {
                for d in 0..row.depth {
                    let lx = (rect.left() + 10.0 + d as f32 * INDENT).floor() + 0.5;
                    dots(
                        &painter,
                        egui::pos2(lx, rect.top()),
                        egui::pos2(lx, rect.bottom()),
                        line,
                    );
                }
                let lx = (x - INDENT + 5.0).floor() + 0.5;
                dots(
                    &painter,
                    egui::pos2(lx, mid),
                    egui::pos2(x + 1.0, mid),
                    line,
                );
            }
            if let Some(key) = &row.branch {
                // An expand box: plus when closed, minus when open.
                let b =
                    egui::Rect::from_center_size(egui::pos2(x + 5.0, mid), egui::Vec2::splat(11.0));
                painter.rect(
                    b,
                    crate::theme::radii(ui.ctx()).xs,
                    rgb(palette.input),
                    Stroke::new(stroke::THIN, weak),
                    egui::StrokeKind::Inside,
                );
                let ink = Stroke::new(stroke::THIN, rgb(palette.text));
                painter.hline(b.x_range().shrink(2.5), b.center().y, ink);
                if !s.tree.open.contains(key) {
                    painter.vline(b.center().x, b.y_range().shrink(2.5), ink);
                }
            }
            let mut at = x + 13.0;
            let mut tick = None;
            if !row.boxed.is_empty() {
                let off = row
                    .boxed
                    .iter()
                    .filter(|r| s.doc.hidden.contains(r))
                    .count();
                let b = egui::Rect::from_center_size(
                    egui::pos2(at + 6.5, mid),
                    egui::Vec2::splat(13.0),
                );
                tick = Some((b, off));
                at += 17.0;
            }
            let icon_at = egui::Rect::from_center_size(
                egui::pos2(at + icon_size / 2.0, mid),
                egui::Vec2::splat(icon_size),
            );
            icons::paint(&painter, icon_at, row.icon, !row.hidden);
            at += icon_size + 4.0;

            let color = if row.hidden {
                weak
            } else if row.active {
                rgb(palette.accent)
            } else {
                rgb(palette.text)
            };
            // Active sets carry a marker as well as the accent colour.
            let mut text = row.label.clone();
            if row.active {
                text = format!("● {text}");
            }
            if row.hidden && tick.is_none() {
                text = format!("(hidden)  {text}");
            }
            // Long titles end in an ellipsis; the full text is shown on hover.
            let mut job =
                LayoutJob::simple_singleline(text.clone(), FontId::proportional(size), color);
            job.wrap = TextWrapping::truncate_at_width((rect.right() - at - 4.0).max(10.0));
            let galley = painter.layout_job(job);
            let cut = galley.elided;
            painter.galley(egui::pos2(at, mid - galley.size().y / 2.0), galley, color);
            let spoken = if row.active {
                format!("{}, active", row.label)
            } else {
                text.clone()
            };
            // A tree item with a selected state: not a toggle, so it can be invoked.
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TreeItem, true, &spoken));
            let open = row.branch.as_ref().map(|key| s.tree.open.contains(key));
            ui.ctx().accesskit_node_builder(response.id, |node| {
                node.set_selected(selected);
                if let Some(open) = open {
                    node.set_expanded(open);
                }
            });
            let response = if cut {
                response.on_hover_text(&text)
            } else {
                response
            };

            if let Some((b, off)) = tick {
                let r = ui.interact(
                    b.expand(2.0),
                    ui.scope_id().with(("tick", i)),
                    Sense::click(),
                );
                let shown = off < row.boxed.len();
                r.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::Role::CheckBox,
                        true,
                        shown,
                        format!("Show {}", row.label),
                    )
                });
                let filled = off == 0;
                let edge = if filled || r.hovered() {
                    rgb(palette.accent)
                } else {
                    rgb(palette.border_accented)
                };
                let ground = if filled {
                    palette.accent
                } else {
                    palette.input
                };
                painter.rect(
                    b,
                    crate::theme::radii(ui.ctx()).sm.min(4.0),
                    rgb(ground),
                    Stroke::new(stroke::THIN, edge),
                    egui::StrokeKind::Inside,
                );
                if off == 0 {
                    let mark = vec![
                        b.min + egui::vec2(3.0, 6.5),
                        b.min + egui::vec2(5.5, 9.5),
                        b.min + egui::vec2(10.0, 3.5),
                    ];
                    painter.add(egui::Shape::line(
                        mark,
                        Stroke::new(stroke::MEDIUM, rgb(palette.on_accent)),
                    ));
                } else if shown {
                    // Some of the branch is hidden.
                    painter.rect_filled(
                        b.shrink(3.5),
                        crate::theme::radii(ui.ctx()).xs,
                        rgb(palette.accent),
                    );
                }
                if r.clicked() {
                    command = Some(Command::SetVisible(row.boxed.clone(), off > 0));
                }
            }

            let on_box = response
                .interact_pointer_pos()
                .is_some_and(|p| p.x < x + 12.0 && p.x > x - 4.0);
            if response.clicked() {
                if row.branch.is_some()
                    && (on_box || (row.entity.is_none() && row.group.is_empty()))
                {
                    toggle = row.branch.clone();
                } else {
                    let m = ui.input(|i| i.modifiers);
                    clicked = Some((i, m.command, m.shift));
                }
            }
            if response.double_clicked() && !on_box {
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
        let labels: Vec<String> = Builder {
            doc: &doc,
            open: &state.open,
            rows: Vec::new(),
            everything: false,
            value_format: NumberFormat::default(),
        }
        .build()
        .into_iter()
        .map(|r| r.label)
        .collect();
        for want in [
            "Coordinate Systems  (1)",
            "Rigid  (1)",
            "Materials  (2)",
            "Quad4  (48)",
            "Bar  (24)",
            "Groups  (2)",
            "Analyses  (2)",
        ] {
            assert!(
                labels.iter().any(|l| l == want),
                "{want} missing from {labels:?}"
            );
        }
    }

    #[test]
    fn reveal_opens_the_parents() {
        let doc = Document::new(crate::demo::model(), 1);
        let mut state = TreeState::default();
        let r = EntityRef::new(Kind::Element, 1);
        state.reveal(&doc, r);
        let value_format = NumberFormat::default();
        let rows = Builder {
            doc: &doc,
            open: &state.open,
            rows: Vec::new(),
            everything: false,
            value_format,
        }
        .build();
        assert!(rows.iter().any(|row| row.entity == Some(r)));
    }
}
