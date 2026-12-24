//! Connect, Tools > Measure and Mass Properties, Modify > Move To, Rotate To,
//! Project and Color, Model > Output, Group operations and the solid meshing
//! extras: one floating property-grid window each.

pub mod color;
pub mod help;
pub mod ops;
pub mod settings;
pub mod shot;
pub mod solids;

use crate::commands::Command;
use crate::entity::Kind;
use crate::meshing::select;
use crate::panes::entity_editor::fields;
use crate::post::calc::Envelope;
use crate::state::AppState;
use eframe::egui;
use ops::{CalculateWhat, Form, Keep, MeasureWhat, Target};
use sf_model::assembly::{AutoBy, ConnectionKind, GroupOp, GroupRule, Related};
use sf_model::Id;

/// The dialogs of this module.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Dialog {
    AutoConnect,
    ConnectionProperty,
    ConnectionRegion,
    Connector,
    Fastener,
    Measure,
    MassProperties,
    MoveTo,
    RotateTo,
    Project,
    Color,
    OutputVector,
    OutputSet,
    Calculate,
    GroupOperations,
    AutoGroup,
    HexMesh,
    MidSurface,
}

impl Dialog {
    #[cfg(test)]
    pub const ALL: [Dialog; 18] = [
        Dialog::AutoConnect,
        Dialog::ConnectionProperty,
        Dialog::ConnectionRegion,
        Dialog::Connector,
        Dialog::Fastener,
        Dialog::Measure,
        Dialog::MassProperties,
        Dialog::MoveTo,
        Dialog::RotateTo,
        Dialog::Project,
        Dialog::Color,
        Dialog::OutputVector,
        Dialog::OutputSet,
        Dialog::Calculate,
        Dialog::GroupOperations,
        Dialog::AutoGroup,
        Dialog::HexMesh,
        Dialog::MidSurface,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Dialog::AutoConnect => "Automatic Connections",
            Dialog::ConnectionProperty => "Connection Property",
            Dialog::ConnectionRegion => "Connection Region",
            Dialog::Connector => "Connector",
            Dialog::Fastener => "Fastener",
            Dialog::Measure => "Measure",
            Dialog::MassProperties => "Mass Properties",
            Dialog::MoveTo => "Move To",
            Dialog::RotateTo => "Rotate To",
            Dialog::Project => "Project",
            Dialog::Color => "Color",
            Dialog::OutputVector => "Output Vector",
            Dialog::OutputSet => "Output Set",
            Dialog::Calculate => "Calculate Output",
            Dialog::GroupOperations => "Group Operations",
            Dialog::AutoGroup => "Group Automatic Add",
            Dialog::HexMesh => "Hex Mesh",
            Dialog::MidSurface => "Mid-surface",
        }
    }

    /// The text of the button that does the work.
    fn verb(self) -> &'static str {
        match self {
            Dialog::Measure | Dialog::MassProperties => "Measure",
            Dialog::ConnectionProperty | Dialog::Color => "Apply",
            Dialog::MoveTo | Dialog::RotateTo | Dialog::Project => "Move",
            Dialog::AutoConnect | Dialog::Connector | Dialog::Fastener => "Create",
            _ => "OK",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Open(Dialog),
    Close,
    /// The user guide, at a page or at the one for what is open.
    Help(Option<help::Page>),
}

impl Action {
    pub fn label(self) -> String {
        match self {
            Action::Open(d) => format!("{}...", d.label()),
            Action::Close => "Close".into(),
            Action::Help(_) => "User Guide".into(),
        }
    }
}

/// What the module keeps between frames.
#[derive(Default)]
pub struct ToolsState {
    pub open: Option<Dialog>,
    /// The pane the pointer was last over, for F1.
    pub hovered: Option<crate::settings::Pane>,
    pub form: Form,
    /// The answer of the last operation, shown under the form.
    pub report: String,
    pub(crate) failed: bool,
}

/// Whether the dialog has anything to work on.
pub fn can_open(s: &AppState, dialog: Dialog) -> bool {
    match dialog {
        Dialog::OutputVector | Dialog::OutputSet | Dialog::Calculate => {
            !s.doc.results.sets.is_empty()
        }
        Dialog::HexMesh | Dialog::MidSurface => !s.doc.model.geometry.solids.is_empty(),
        Dialog::ConnectionProperty => !s.doc.model.connections.is_empty(),
        _ => true,
    }
}

/// Why [`can_open`] said no.
pub fn needs(dialog: Dialog) -> &'static str {
    match dialog {
        Dialog::OutputVector | Dialog::OutputSet | Dialog::Calculate => "There are no output sets.",
        Dialog::HexMesh | Dialog::MidSurface => "There are no geometry solids.",
        Dialog::ConnectionProperty => "There are no connections.",
        _ => "Not available now.",
    }
}

pub fn act(s: &mut AppState, action: Action) {
    match action {
        Action::Open(d) => open(s, d),
        Action::Close => s.tools.open = None,
        Action::Help(page) => help::open(s, page),
    }
}

pub fn open(s: &mut AppState, dialog: Dialog) {
    s.tools.form = Form::opening(s, dialog);
    s.tools.report.clear();
    s.tools.open = Some(dialog);
}

/// Runs the open dialog, logs the answer and keeps it under the form.
pub fn apply(s: &mut AppState) {
    let Some(dialog) = s.tools.open else { return };
    let form = s.tools.form.clone();
    crate::script::record::flush(s);
    let picked: Vec<_> = s.doc.selection.items.iter().copied().collect();
    let result = ops::apply(s, dialog, &form);
    if result.is_ok() {
        crate::script::record::tool(s, dialog, &form, &picked);
    }
    report(s, dialog, result);
}

fn report(s: &mut AppState, dialog: Dialog, result: Result<String, String>) {
    s.tools.failed = result.is_err();
    match result {
        Ok(text) => {
            s.log.info(format!("{}: {text}", dialog.label()));
            s.tools.report = text;
        }
        Err(text) => {
            s.log.error(format!("{}: {text}", dialog.label()));
            s.tools.report = text;
        }
    }
}

/// The floating window of the open dialog.
pub fn window(ctx: &egui::Context, s: &mut AppState) {
    let Some(dialog) = s.tools.open else { return };
    let mut stays = true;
    let mut queued = Vec::new();
    egui::Window::new(dialog.label())
        .id(egui::Id::unique("tools-window"))
        .open(&mut stays)
        .collapsible(true)
        .resizable(false)
        .default_pos(ctx.content_rect().left_top() + egui::vec2(330.0, 130.0))
        .default_width(360.0)
        .show(ctx, |ui| {
            ui.set_width(360.0);
            fields::configure(ui, 132.0, s.settings.chrome.row_tint);
            let mut form = std::mem::take(&mut s.tools.form);
            let extra = body(ui, s, dialog, &mut form);
            s.tools.form = form;
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(dialog.verb()).clicked() {
                    apply(s);
                }
                match extra {
                    Some(Extra::Find) => {
                        let found = ops::find_contacts(s, &s.tools.form).map(|r| r.1);
                        report(s, dialog, found);
                    }
                    Some(Extra::ClearColor) => {
                        let form = s.tools.form.clone();
                        let cleared = ops::color(s, &form, true);
                        report(s, dialog, cleared);
                    }
                    Some(Extra::DeleteConnection) => {
                        let id = s.tools.form.connection;
                        let gone = ops::delete_connection(s, id);
                        report(s, dialog, gone);
                    }
                    Some(Extra::Rule(rule, add)) => {
                        let group = s.tools.form.group;
                        let done = ops::group_rule(s, group, rule, add)
                            .map(|()| format!("Rules of group {group} changed."));
                        report(s, dialog, done);
                    }
                    None => {}
                }
                if ui.button("Close").clicked() {
                    queued.push(Command::Tool(Action::Close));
                }
                if ui.button("Help").clicked() {
                    queued.push(Command::Tool(Action::Help(Some(help::page_of(dialog)))));
                }
            });
            if !s.tools.report.is_empty() {
                let color = if s.tools.failed {
                    ui.visuals().error_fg_color
                } else {
                    ui.visuals().text_color()
                };
                egui::ScrollArea::vertical()
                    .max_height(230.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(&s.tools.report).color(color))
                                .selectable(true)
                                .wrap(),
                        );
                    });
            }
        });
    if !stays {
        queued.push(Command::Tool(Action::Close));
    }
    for c in queued {
        crate::commands::dispatch(s, c);
    }
}

/// A second button of a form.
enum Extra {
    Find,
    ClearColor,
    DeleteConnection,
    Rule(GroupRule, bool),
}

fn selected_count(s: &AppState, kind: Kind) -> usize {
    s.doc
        .selection
        .items
        .iter()
        .filter(|r| r.kind == kind)
        .count()
}

/// A pick box: typed ids, or the selection, with a button to copy it in.
fn pick(ui: &mut egui::Ui, s: &AppState, label: &str, text: &mut String, kind: Kind, empty: &str) {
    let count = selected_count(s, kind);
    fields::row(ui, label, |ui| {
        let width = (ui.available_width() - 46.0).clamp(60.0, 200.0);
        let hint = if count == 0 {
            empty.to_string()
        } else {
            format!("selection ({count})")
        };
        let r = ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(width)
                .hint_text(hint),
        );
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
        if ui
            .add_enabled(count > 0, egui::Button::new("Pick"))
            .on_hover_text("Copy the selected ids into the box")
            .clicked()
        {
            let ids: Vec<Id> = s
                .doc
                .selection
                .items
                .iter()
                .filter(|r| r.kind == kind)
                .map(|r| r.id)
                .collect();
            *text = select::format(&ids);
        }
    });
}

fn choose<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut T,
    list: &[T],
    name: impl Fn(T) -> String,
) {
    fields::row(ui, label, |ui| {
        fields::combo(ui, label, name(*v), |ui| {
            for &item in list {
                ui.selectable_value(v, item, name(item));
            }
        });
    });
}

fn from_map<'a>(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut Id,
    items: impl Iterator<Item = (&'a Id, &'a String)>,
) {
    let list: Vec<(Id, String)> = items.map(|(i, t)| (*i, t.clone())).collect();
    fields::row(ui, label, |ui| {
        fields::id_picker(ui, label, v, &list, "0..None")
    });
}

fn count(ui: &mut egui::Ui, label: &str, v: &mut u32) {
    fields::row(ui, label, |ui| {
        ui.add(
            crate::numbers::drag(ui, v)
                .speed(0.1)
                .range(0..=1_000_000_000),
        );
    });
}

fn tick(ui: &mut egui::Ui, label: &str, v: &mut bool) {
    fields::row(ui, label, |ui| {
        crate::theme::checkbox(ui, v, "");
    });
}

fn stiffness(ui: &mut egui::Ui, f: &mut Form, names: &[&str; 6]) {
    for (name, k) in names.iter().zip(f.stiffness.iter_mut()) {
        fields::number(ui, name, k);
    }
}

const BASIC_AXES: [&str; 6] = [
    "K1 (TX)", "K2 (TY)", "K3 (TZ)", "K4 (RX)", "K5 (RY)", "K6 (RZ)",
];
const FASTENER_AXES: [&str; 6] = [
    "Axial",
    "Shear 1",
    "Shear 2",
    "Torsion",
    "Bending 1",
    "Bending 2",
];

fn body(ui: &mut egui::Ui, s: &AppState, dialog: Dialog, f: &mut Form) -> Option<Extra> {
    let mut extra = None;
    let m = &s.doc.model;
    let coords = || m.coord_systems.iter().map(|(i, c)| (i, &c.title));
    let groups = || m.groups.iter().map(|(i, g)| (i, &g.title));
    let properties = || m.properties.iter().map(|(i, p)| (i, &p.title));
    let system = |ui: &mut egui::Ui, v: &mut Id| {
        let list: Vec<(Id, String)> = coords().map(|(i, t)| (*i, t.clone())).collect();
        fields::row(ui, "Coordinate system", |ui| {
            fields::cs_picker(ui, "tools-cs", v, &list)
        });
    };
    fields::grid(ui, "tools-form", |ui| match dialog {
        Dialog::AutoConnect | Dialog::ConnectionRegion | Dialog::Connector => {
            choose(
                ui,
                "Connection",
                &mut f.kind,
                &ConnectionKind::ALL[..4],
                |k| k.label().into(),
            );
            if dialog == Dialog::Connector {
                fields::text(ui, "Title", &mut f.title);
                pick(ui, s, "Slave nodes", &mut f.nodes, Kind::Node, "none");
                pick(
                    ui,
                    s,
                    "Master elements",
                    &mut f.elements,
                    Kind::Element,
                    "none",
                );
            } else {
                if dialog == Dialog::AutoConnect {
                    tick(ui, "Between groups", &mut f.by_groups);
                }
                if f.by_groups || dialog == Dialog::ConnectionRegion {
                    pick(ui, s, "Groups", &mut f.groups, Kind::Group, "all groups");
                }
            }
            fields::number(ui, "Tolerance", &mut f.tolerance);
            if f.kind == ConnectionKind::Spring {
                stiffness(ui, f, &BASIC_AXES);
            }
            if dialog == Dialog::AutoConnect && fields::button(ui, "Preview", "Find Connections") {
                extra = Some(Extra::Find);
            }
        }
        Dialog::Fastener => {
            tick(ui, "Between two nodes", &mut f.at_nodes);
            if f.at_nodes {
                pick(ui, s, "Nodes", &mut f.nodes, Kind::Node, "none");
            } else {
                fields::vector(ui, "Point (basic)", &mut f.point);
                from_map(ui, "Plate 1 property", &mut f.plates[0], properties());
                from_map(ui, "Plate 2 property", &mut f.plates[1], properties());
            }
            fields::text(ui, "Title", &mut f.title);
            fields::number(ui, "Diameter", &mut f.diameter);
            fields::number(ui, "Spider radius", &mut f.spider_radius);
            tick(ui, "Joint calculator", &mut f.from_joint);
            if f.from_joint {
                fields::number(ui, "Fastener modulus", &mut f.fastener_modulus);
                fields::fixed(
                    ui,
                    "Method",
                    "Huth, bolted metal (0 = plate modulus)".into(),
                );
            } else {
                stiffness(ui, f, &FASTENER_AXES);
            }
        }
        Dialog::ConnectionProperty => {
            let before = f.connection;
            from_map(
                ui,
                "Connection",
                &mut f.connection,
                m.connections.iter().map(|(i, c)| (i, &c.title)),
            );
            if let Some(c) = m.connections.get(&f.connection) {
                if before != f.connection {
                    f.title = c.title.clone();
                    f.stiffness = c.stiffness;
                }
                fields::fixed(ui, "Type", c.kind.label().into());
                fields::fixed(ui, "Elements", c.elements.len().to_string());
                fields::fixed(ui, "Nodes joined", c.slaves.len().to_string());
                fields::text(ui, "Title", &mut f.title);
                if !c.properties.is_empty() {
                    let names = if c.kind == ConnectionKind::Fastener {
                        &FASTENER_AXES
                    } else {
                        &BASIC_AXES
                    };
                    stiffness(ui, f, names);
                }
                if fields::button(ui, "Connection", "Delete") {
                    extra = Some(Extra::DeleteConnection);
                }
            }
        }
        Dialog::Measure => {
            choose(ui, "Measure", &mut f.measure, &MeasureWhat::ALL, |w| {
                w.label().into()
            });
            match f.measure {
                MeasureWhat::Points => {
                    system(ui, &mut f.cs);
                    fields::vector(ui, "From", &mut f.point);
                    fields::vector(ui, "To", &mut f.point_b);
                }
                MeasureWhat::Normals => {
                    pick(ui, s, "Elements", &mut f.elements, Kind::Element, "none");
                }
                what => {
                    pick(ui, s, "Nodes", &mut f.nodes, Kind::Node, "none");
                    match what {
                        MeasureWhat::Nodes => system(ui, &mut f.cs),
                        MeasureWhat::NodeLine => fields::text(ui, "Line: two nodes", &mut f.second),
                        MeasureWhat::NodePlane => {
                            fields::text(ui, "Plane: three nodes", &mut f.second)
                        }
                        _ => fields::fixed(ui, "Order", "the vertex is the second node".into()),
                    }
                }
            }
        }
        Dialog::MassProperties => {
            pick(
                ui,
                s,
                "Elements",
                &mut f.elements,
                Kind::Element,
                "whole model",
            );
            system(ui, &mut f.cs);
        }
        Dialog::MoveTo => {
            tick(ui, "Geometry points", &mut f.geometry_points);
            let (label, kind) = if f.geometry_points {
                ("Points", Kind::Point)
            } else {
                ("Nodes", Kind::Node)
            };
            pick(ui, s, label, &mut f.nodes, kind, "none");
            count(ui, "Onto node", &mut f.onto_node);
            if f.onto_node == 0 {
                system(ui, &mut f.cs);
                for (k, name) in ["X", "Y", "Z"].iter().enumerate() {
                    fields::optional(ui, name, &mut f.to[k], 0.0, "keep");
                }
            }
        }
        Dialog::RotateTo => {
            pick(ui, s, "Nodes", &mut f.nodes, Kind::Node, "none");
            fields::vector(ui, "Centre (basic)", &mut f.origin);
            fields::vector(ui, "Align direction", &mut f.from);
            fields::vector(ui, "To direction", &mut f.toward);
        }
        Dialog::Project => {
            pick(ui, s, "Nodes", &mut f.nodes, Kind::Node, "none");
            choose(ui, "Onto", &mut f.target, &Target::ALL, |t| {
                t.label().into()
            });
            match f.target {
                Target::Plane => {
                    fields::vector(ui, "Point on plane", &mut f.origin);
                    fields::vector(ui, "Plane normal", &mut f.toward);
                }
                Target::Line => fields::text(ui, "Line: two nodes", &mut f.second),
                Target::Faces => pick(
                    ui,
                    s,
                    "Target elements",
                    &mut f.elements,
                    Kind::Element,
                    "none",
                ),
                Target::Surface => count(ui, "Surface", &mut f.geometry_id),
                Target::Curve => count(ui, "Curve", &mut f.geometry_id),
            }
        }
        Dialog::Color => {
            tick(ui, "By property", &mut f.color_properties);
            if f.color_properties {
                pick(
                    ui,
                    s,
                    "Properties",
                    &mut f.properties,
                    Kind::Property,
                    "none",
                );
            } else {
                pick(ui, s, "Elements", &mut f.elements, Kind::Element, "none");
            }
            fields::row(ui, "Colour", |ui| {
                ui.color_edit_button_srgb(&mut f.color);
            });
            if fields::button(ui, "Picked (or all)", "Clear Colour") {
                extra = Some(Extra::ClearColor);
            }
        }
        Dialog::Calculate => {
            choose(
                ui,
                "Calculate",
                &mut f.calculate,
                &CalculateWhat::ALL,
                |w| w.label().into(),
            );
            match f.calculate {
                CalculateWhat::Expression => {
                    fields::text(ui, "New vector", &mut f.name);
                    fields::text(ui, "Expression", &mut f.expression);
                    fields::text(ui, "Output sets", &mut f.sets);
                    fields::fixed(ui, "Sets", "empty = active set, or all, or 1,3".into());
                    fields::fixed(ui, "Write", "[T1], [2:T1], + - * / ^".into());
                    fields::fixed(ui, "Functions", "abs sqrt min max".into());
                }
                CalculateWhat::Envelope => {
                    choose(ui, "Envelope", &mut f.envelope, &Envelope::ALL, |e| {
                        e.label().into()
                    });
                    fields::text(ui, "Output sets", &mut f.sets);
                    fields::text(ui, "Vectors", &mut f.vectors);
                    fields::fixed(ui, "Empty means", "all sets, all vectors".into());
                    fields::text(ui, "New set title", &mut f.title);
                }
                CalculateWhat::Combination => {
                    fields::text(ui, "Set:factor", &mut f.factors);
                    fields::fixed(ui, "Example", "1:1.5, 2:-1".into());
                    fields::text(ui, "New set title", &mut f.title);
                }
            }
        }
        Dialog::OutputSet | Dialog::OutputVector => {
            let sets = &s.doc.results.sets;
            let title = |i: usize| {
                i.checked_sub(1).and_then(|i| sets.get(i)).map_or_else(
                    || "None".into(),
                    |x| format!("{i}..{}", crate::entity::set_name(x)),
                )
            };
            let numbers: Vec<usize> = (1..=sets.len()).collect();
            choose(ui, "Output set", &mut f.set, &numbers, title);
            choose(ui, "Do", &mut f.keep, &Keep::ALL, |k| k.label().into());
            if dialog == Dialog::OutputSet {
                if f.keep == Keep::Rename {
                    fields::text(ui, "New title", &mut f.title);
                }
            } else {
                let names: Vec<&str> = f
                    .set
                    .checked_sub(1)
                    .and_then(|i| sets.get(i))
                    .map(|x| x.vectors.iter().map(|v| v.name.as_str()).collect())
                    .unwrap_or_default();
                fields::row(ui, "Vector", |ui| {
                    fields::combo(ui, "tools-vector", f.vector.clone(), |ui| {
                        for name in names {
                            ui.selectable_value(&mut f.vector, name.to_string(), name);
                        }
                    });
                });
                if f.keep == Keep::Rename {
                    fields::text(ui, "New name", &mut f.name);
                }
            }
        }
        Dialog::GroupOperations => {
            let mut related = f.related.is_some();
            tick(ui, "Add related", &mut related);
            if related {
                const RELATED: [Related; 4] = [
                    Related::NodesOfElements,
                    Related::ElementsOfNodes,
                    Related::SameProperty,
                    Related::SameMaterial,
                ];
                let mut what = f.related.unwrap_or(Related::NodesOfElements);
                from_map(ui, "Group", &mut f.group, groups());
                choose(ui, "Add", &mut what, &RELATED, |r| {
                    match r {
                        Related::NodesOfElements => "Nodes of its elements",
                        Related::ElementsOfNodes => "Elements using its nodes",
                        Related::SameProperty => "Elements of the same properties",
                        Related::SameMaterial => "Elements of the same materials",
                    }
                    .into()
                });
                f.related = Some(what);
            } else {
                f.related = None;
                const OPS: [GroupOp; 4] = [
                    GroupOp::Union,
                    GroupOp::Intersection,
                    GroupOp::Subtract,
                    GroupOp::Difference,
                ];
                choose(ui, "Operation", &mut f.group_op, &OPS, |o| {
                    match o {
                        GroupOp::Union => "Union",
                        GroupOp::Intersection => "Intersection",
                        GroupOp::Subtract => "First less the others",
                        GroupOp::Difference => "In one only",
                    }
                    .into()
                });
                pick(ui, s, "Groups", &mut f.groups, Kind::Group, "none");
            }
        }
        Dialog::AutoGroup => {
            const BY: [AutoBy; 3] = [AutoBy::Property, AutoBy::Material, AutoBy::Type];
            choose(ui, "One group per", &mut f.auto_by, &BY, |b| {
                match b {
                    AutoBy::Property => "Property",
                    AutoBy::Material => "Material",
                    AutoBy::Type => "Element type",
                }
                .into()
            });
            fields::fixed(ui, "Updates", "members follow the model".into());
            from_map(ui, "Group rules of", &mut f.group, groups());
            for rule in m.group_rules.get(&f.group).into_iter().flatten() {
                if fields::button(ui, "Rule", &format!("Remove: {}", rule.describe())) {
                    extra = Some(Extra::Rule(*rule, false));
                }
            }
            if m.groups.contains_key(&f.group) {
                from_map(ui, "Property", &mut f.property, properties());
                if f.property != 0 && fields::button(ui, "Automatic add", "Add property rule") {
                    extra = Some(Extra::Rule(GroupRule::Property(f.property), true));
                }
            }
        }
        Dialog::HexMesh => {
            from_map(
                ui,
                "Solid",
                &mut f.solid,
                m.geometry.solids.iter().map(|(i, x)| (i, &x.title)),
            );
            fields::number(ui, "Element size", &mut f.size);
            count(ui, "Layers", &mut f.layers);
            from_map(ui, "Property", &mut f.property, properties());
            fields::fixed(ui, "Needs", "a straight prism (extruded shape)".into());
        }
        Dialog::MidSurface => {
            from_map(
                ui,
                "Solid",
                &mut f.solid,
                m.geometry.solids.iter().map(|(i, x)| (i, &x.title)),
            );
            fields::fixed(ui, "Needs", "a flat plate of constant thickness".into());
        }
    });
    extra
}
