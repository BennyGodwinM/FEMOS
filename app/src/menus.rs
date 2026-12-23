//! The menu bar, laid out like FEMAP's. Menus are data, drawn in one place.

use crate::commands::{Command, Reason};
use crate::dock::Action as Dock;
use crate::entity::Kind;
use crate::geometry::{Action as Geo, FormKind as Form};
use crate::icons::Icon;
use crate::interop::Format;
use crate::meshing::{form::Motion, Action as Mesh, Preset, Tool};
use crate::model_ops::PropKind;
use crate::panes::entity_editor::draft::DraftKind;
use crate::post;
use crate::settings::Pane;
use crate::state::AppState;
use crate::theme::space;
use crate::tools::{Action as Tools, Dialog};
use eframe::egui::{self, text::LayoutJob};

pub enum Item {
    Do(Command),
    /// A command with a label of its own.
    As(&'static str, Command),
    Check(Command, bool),
    /// A tick entry with a label of its own.
    CheckAs(&'static str, Command, bool),
    /// An entry whose label is made at run time, ticked or not.
    Named(String, Command, Option<bool>),
    Sub(&'static str, Vec<Item>),
    Sep,
}

pub const MENUS: [&str; 13] = [
    "File", "Tools", "Geometry", "Connect", "Model", "Mesh", "Modify", "List", "Delete", "Group",
    "View", "Window", "Help",
];

fn planned(reason: Reason, names: &[&'static str]) -> Vec<Item> {
    names
        .iter()
        .map(|n| Item::Do(Command::Planned(n, reason)))
        .collect()
}

fn per_entity(make: fn(Kind) -> Command) -> Vec<Item> {
    use Kind::*;
    [
        ("Coord Sys", CoordSys),
        ("Node", Node),
        ("Element", Element),
        ("Material", Material),
        ("Property", Property),
        ("Load Set", LoadSet),
        ("Load Combination", LoadCombination),
        ("Load", Load),
        ("Constraint Set", ConstraintSet),
        ("Group", Group),
        ("Analysis", Analysis),
    ]
    .into_iter()
    .map(|(label, k)| Item::As(label, make(k)))
    .collect()
}

pub fn items(name: &str, s: &AppState) -> Vec<Item> {
    use crate::solve::Action as Analyses;
    use Command as C;
    use Item::{Do, Sep, Sub};
    let dialog = |label, d| Item::As(label, C::Tool(Tools::Open(d)));
    match name {
        "File" => {
            let mut recent: Vec<Item> = s
                .settings
                .recent
                .iter()
                .map(|p| Do(C::OpenPath(p.clone())))
                .collect();
            recent.push(Sep);
            recent.push(Do(C::ClearRecent));
            vec![
                Do(C::New),
                Do(C::Open),
                Do(C::Save),
                Do(C::SaveAs),
                Do(C::RecoverWork),
                Sep,
                Sub(
                    "Import",
                    vec![
                        Do(C::ImportDeck(Format::Nastran)),
                        Do(C::ImportDeck(Format::CalculiX)),
                        Do(C::ImportResults),
                        Sep,
                        Do(C::Gmsh(crate::gmsh::Action::ImportPick)),
                        // The built-in reader: the alternative to Gmsh.
                        Item::As(
                            "Geometry - built-in reader (STEP)...",
                            C::Geometry(Geo::ImportPick),
                        ),
                    ],
                ),
                Sub(
                    "Export",
                    vec![
                        Do(C::Export(Format::Nastran)),
                        Do(C::Export(Format::CalculiX)),
                    ],
                ),
                Sep,
                Do(C::Analysis(Analyses::Analyze)),
                Do(C::Analysis(Analyses::Manager)),
                Sep,
                Do(C::Preferences),
                Sub("Recent", recent),
                Sep,
                Do(C::Exit),
            ]
        }
        "Tools" => {
            let mut v = vec![Do(C::Undo), Do(C::Redo), Sep];
            v.extend(Pane::ALL.map(|p| Item::Check(C::TogglePane(p), s.settings.layout.shows(p))));
            let mut toolbars: Vec<Item> = s
                .settings
                .toolbars
                .all_bars()
                .into_iter()
                .map(|b| {
                    let on = s.settings.toolbars.shows(&b.id);
                    Item::Named(b.title, C::ToggleToolbar(b.id), Some(on))
                })
                .collect();
            toolbars.extend([Sep, Do(C::Window(Dock::Customize)), Do(C::ResetToolbars)]);
            v.push(Sub("Toolbars", toolbars));
            v.extend([Do(C::ResetLayout), Do(C::SwitchTheme), Sep]);
            use crate::script::Action as Scripts;
            v.push(Sub(
                "Script",
                vec![
                    Item::As("Editor", C::Script(Scripts::OpenPane)),
                    Do(C::Script(Scripts::RunChosen)),
                    Do(C::Script(Scripts::Stop)),
                    Item::Check(C::Script(Scripts::ToggleRecord), s.script.recording()),
                ],
            ));
            v.push(Sep);
            v.push(dialog("Measure...", Dialog::Measure));
            v.push(dialog("Mass Properties...", Dialog::MassProperties));
            v.push(Item::As(
                "Check Model...",
                C::Mesh(Mesh::Open(Tool::Check, Preset::Keep)),
            ));
            v
        }
        "Geometry" => {
            let open = |label, kind| Item::As(label, C::Geometry(Geo::Open(kind, false)));
            let mut v = vec![
                open("Point...", Form::Point),
                open("Curve - Line...", Form::Line),
                Sub(
                    "Curve - Arc",
                    vec![
                        open("3 Points...", Form::Arc),
                        open("Center...", Form::ArcCenter),
                    ],
                ),
                open("Curve - Circle...", Form::Circle),
                open("Curve - Spline...", Form::Spline),
                open("Rectangle...", Form::Rectangle),
                Sep,
                open("Fillet...", Form::Fillet),
                open("Split Curve...", Form::Split),
                open("Intersect Curves...", Form::Intersect),
                Sep,
                open("Surface - Boundary...", Form::Surface),
                open("Surface - Ruled...", Form::Ruled),
                open("Surface - Extrude...", Form::Extrude),
                open("Surface - Revolve...", Form::Revolve),
                Sep,
                open("Copy / Move...", Form::Transform),
                open("Delete...", Form::Delete),
                open("Options...", Form::Options),
                Sep,
            ];
            v.push(Sub(
                "Solid",
                vec![
                    open("Box...", Form::Box),
                    open("Cylinder...", Form::Cylinder),
                    open("Extrude Surface...", Form::ExtrudeSolid),
                    open("Revolve Surface...", Form::RevolveSolid),
                    open("From Surfaces...", Form::Solid),
                ],
            ));
            v.extend(planned(Reason::SolidVolume, &["Volume"]));
            v
        }
        "Connect" => vec![
            dialog("Automatic...", Dialog::AutoConnect),
            dialog("Connection Property...", Dialog::ConnectionProperty),
            dialog("Connection Region...", Dialog::ConnectionRegion),
            dialog("Connector...", Dialog::Connector),
            Sep,
            dialog("Fastener...", Dialog::Fastener),
        ],
        "Model" => vec![
            Sub(
                "Coord Sys",
                vec![
                    Item::As("New...", C::Create(Kind::CoordSys)),
                    Item::As("Edit Selected", C::EditSelected),
                ],
            ),
            Sub(
                "Node",
                vec![
                    Item::As("New...", C::Create(Kind::Node)),
                    Item::As("Edit Selected", C::EditSelected),
                ],
            ),
            Sub(
                "Element",
                vec![
                    Item::As("New...", C::NewDraft(DraftKind::Element)),
                    Item::As("Edit Selected", C::EditSelected),
                ],
            ),
            Sub(
                "Material",
                vec![
                    Item::As("New...", C::Create(Kind::Material)),
                    Item::As("Edit Selected", C::EditSelected),
                ],
            ),
            Sub(
                "Property",
                PropKind::ALL
                    .map(|p| Do(C::NewProperty(p)))
                    .into_iter()
                    .collect(),
            ),
            Sep,
            Sub(
                "Load",
                vec![
                    Item::As("New Load Set", C::Create(Kind::LoadSet)),
                    Item::As("New Combination", C::Create(Kind::LoadCombination)),
                    Item::As("Nodal...", C::NewDraft(DraftKind::NodalLoad)),
                    Item::As("Elemental...", C::NewDraft(DraftKind::ElementLoad)),
                    Item::As("Body...", C::NewDraft(DraftKind::BodyLoad)),
                    Item::As("On Geometry...", C::Geometry(Geo::Open(Form::Load, false))),
                ],
            ),
            Sub(
                "Constraint",
                vec![
                    Item::As("New Constraint Set", C::Create(Kind::ConstraintSet)),
                    Item::As("Nodal...", C::NewDraft(DraftKind::NodalConstraint)),
                    Item::As("Equation...", C::NewDraft(DraftKind::Equation)),
                    Item::As(
                        "On Geometry...",
                        C::Geometry(Geo::Open(Form::Constraint, false)),
                    ),
                ],
            ),
            Sep,
            Sub(
                "Analysis",
                vec![
                    Do(C::Analysis(Analyses::Manager)),
                    Item::As("New...", C::Analysis(Analyses::New)),
                    Do(C::Analysis(Analyses::Analyze)),
                    Do(C::Analysis(Analyses::Chart)),
                ],
            ),
            Sub(
                "Output",
                vec![
                    dialog("Vector...", Dialog::OutputVector),
                    dialog("Set...", Dialog::OutputSet),
                    dialog("Calculate...", Dialog::Calculate),
                    Item::As("Summary", C::Post(post::Action::Summary)),
                ],
            ),
        ],
        "Mesh" => {
            let open = |label, tool, preset| Item::As(label, C::Mesh(Mesh::Open(tool, preset)));
            let form = |label, kind| Item::As(label, C::Geometry(Geo::Open(kind, false)));
            let mut v = vec![
                form("Mesh Control...", Form::SizeCurve),
                form("Size on Surface...", Form::SizeSurface),
                form("Geometry - Curve...", Form::MeshCurve),
                form("Geometry - Surface...", Form::MeshSurface),
                form("Geometry - Solid...", Form::MeshSolid),
            ];
            v.extend(planned(Reason::MeshRegion, &["Region..."]));
            v.extend([
                Sep,
                open("Between...", Tool::Between, Preset::Keep),
                open("Extrude...", Tool::Sweep, Preset::Extrude),
                open("Revolve...", Tool::Sweep, Preset::Revolve),
                open("Copy...", Tool::Transform, Preset::Copy(Motion::Translate)),
                open(
                    "Radial Copy...",
                    Tool::Transform,
                    Preset::Copy(Motion::Rotate),
                ),
                open("Scale...", Tool::Transform, Preset::Copy(Motion::Scale)),
                open("Rotate...", Tool::Transform, Preset::Copy(Motion::Rotate)),
                open("Reflect...", Tool::Transform, Preset::Copy(Motion::Reflect)),
            ]);
            v
        }
        "Modify" => {
            let mut v = vec![
                Item::As("Edit Selected", C::EditSelected),
                Item::As("Copy Selected", C::CopySelected),
                Sep,
            ];
            let open = |label, tool, preset| Item::As(label, C::Mesh(Mesh::Open(tool, preset)));
            v.extend([
                dialog("Move To...", Dialog::MoveTo),
                dialog("Rotate To...", Dialog::RotateTo),
                dialog("Project...", Dialog::Project),
                dialog("Color...", Dialog::Color),
            ]);
            v.extend([
                open(
                    "Move By...",
                    Tool::Transform,
                    Preset::Move(Motion::Translate),
                ),
                open(
                    "Rotate By...",
                    Tool::Transform,
                    Preset::Move(Motion::Rotate),
                ),
                open("Merge Nodes...", Tool::Merge, Preset::Keep),
                open("Split / Convert...", Tool::Edit, Preset::Keep),
                open("Update Elements...", Tool::Update, Preset::Keep),
                open("Renumber...", Tool::Renumber, Preset::Keep),
            ]);
            v
        }
        "List" => {
            let mut v = per_entity(C::List);
            v.extend([
                Sep,
                Sub(
                    "Output",
                    vec![Item::As("Summary", C::Post(post::Action::Summary))],
                ),
            ]);
            v
        }
        "Delete" => {
            let mut v = vec![Item::As("Selected", C::DeleteSelected), Sep];
            v.extend(per_entity(C::DeleteKind));
            v
        }
        "Group" => vec![
            Item::As("New Group", C::Create(Kind::Group)),
            Item::As("Activate Selected", C::ActivateSelected),
            Sep,
            dialog("Operations...", Dialog::GroupOperations),
            dialog("Automatic Add...", Dialog::AutoGroup),
        ],
        "View" => {
            use crate::gfx::config::{DisplayMode, SelectMode, View, ViewItem};
            let shown = s
                .views
                .get(s.active_view.min(s.views.len().saturating_sub(1)))
                .map(|v| &v.viewport.display);
            let deform = shown.is_some_and(|d| d.deform);
            let contour = shown.is_some_and(|d| d.contour);
            let criteria = shown.is_some_and(|d| d.criteria);
            let vectors = shown.is_some_and(|d| d.vectors);
            let freebody = shown.is_some_and(|d| d.freebody.is_some());
            let v = &s.settings.graphics.view;
            let styles = DisplayMode::ALL
                .iter()
                .map(|m| Item::Check(C::RenderStyle(*m), v.display_mode == *m))
                .collect();
            let shown = ViewItem::ALL
                .iter()
                .map(|i| Item::CheckAs(i.label(), C::ToggleView(*i), i.is_on(v)))
                .collect();
            let picking = SelectMode::ALL
                .iter()
                .map(|k| Item::CheckAs(k.label(), C::PickKind(*k), v.select_mode == *k))
                .collect();
            vec![
                Do(C::RotateView),
                Do(C::Autoscale),
                Do(C::ViewSelect),
                Do(C::ViewOptions),
                Do(C::Redraw),
                Sep,
                Sub(
                    "Panes",
                    Pane::ALL
                        .map(|p| Item::Check(C::TogglePane(p), s.settings.layout.shows(p)))
                        .into_iter()
                        .collect(),
                ),
                Sub(
                    "Orientation",
                    View::ALL.iter().map(|o| Do(C::Orient(*o))).collect(),
                ),
                Sub("Render Style", styles),
                Sub("Show", shown),
                Sub("Pick", picking),
                Sub(
                    "Results Display",
                    vec![
                        Item::Check(C::Post(post::Action::ToggleDeform), deform),
                        Item::Check(C::Post(post::Action::ToggleContour), contour),
                        Item::Check(C::Post(post::Action::ToggleCriteria), criteria),
                        Item::Check(C::Post(post::Action::ToggleVectors), vectors),
                        Item::Check(C::Post(post::Action::ToggleFreebody), freebody),
                    ],
                ),
                Sep,
                Do(C::ToggleVisibility),
                Do(C::ShowAll),
                Do(C::ClearSelection),
            ]
        }
        "Window" => window(s),
        "Help" => vec![
            Item::As("User Guide", C::Tool(Tools::Help(None))),
            Do(C::OpenExample),
            Sep,
            Do(C::OpenLogFolder),
            Do(C::CollectDiagnostics),
            Sep,
            Do(C::About),
        ],
        _ => Vec::new(),
    }
}

/// Views, how they are laid out, and the named layouts.
fn window(s: &AppState) -> Vec<Item> {
    use crate::dock::arrange::BUILT_IN;
    use Command as C;
    use Item::{Do, Sep, Sub};
    let w = |a: Dock| Do(C::Window(a));
    let named = |name: &str, a: Dock| Item::Named(name.to_string(), C::Window(a), None);
    let mut load: Vec<Item> = s
        .settings
        .layout
        .names()
        .iter()
        .map(|n| named(n, Dock::LoadLayout(n.clone())))
        .collect();
    load.extend([Sep, w(Dock::ImportLayout)]);
    let mut v = vec![
        Do(C::NewView),
        Do(C::CloseView),
        w(Dock::NextView),
        Sep,
        w(Dock::TileHorizontal),
        w(Dock::TileVertical),
        w(Dock::Cascade),
        w(Dock::TabViews),
        Sep,
        w(Dock::NextPane),
        w(Dock::SaveLayoutAs),
        Sub("Load Layout", load),
        w(Dock::ExportLayout),
    ];
    let own: Vec<Item> = s
        .settings
        .layout
        .named
        .keys()
        .filter(|n| !BUILT_IN.contains(&n.as_str()))
        .map(|n| named(n, Dock::DeleteLayout(n.clone())))
        .collect();
    if !own.is_empty() {
        v.push(Sub("Delete Layout", own));
    }
    v.extend([Item::As("Reset Layout", C::ResetLayout), Sep]);
    let active = crate::dock::views::active_number(s);
    v.extend(s.views.iter().map(|view| {
        let n = view.number;
        Item::Named(
            format!("View {n}"),
            C::Window(Dock::ActivateView(n)),
            Some(n == active),
        )
    }));
    v
}

/// A menu label with room for a tick before it.
fn checked(ui: &egui::Ui, icons: bool, on: bool, label: &str) -> LayoutJob {
    let body = egui::TextStyle::Button.resolve(ui.style());
    let color = ui.visuals().text_color();
    let (tick, font) = if icons {
        (
            "\u{E73E}",
            egui::FontId::new(
                body.size * 0.9,
                egui::FontFamily::Name(crate::theme::ICONS.into()),
            ),
        )
    } else {
        ("x", body.clone())
    };
    let mut job = LayoutJob::default();
    let format = |font_id, color| egui::TextFormat {
        font_id,
        color,
        valign: egui::Align::Center,
        ..Default::default()
    };
    // An unticked entry keeps the same width, drawn invisibly, so labels line up.
    job.append(
        tick,
        0.0,
        format(
            font,
            if on {
                color
            } else {
                egui::Color32::TRANSPARENT
            },
        ),
    );
    job.append(label, 7.0, format(body, color));
    job
}

/// Width kept free at the left of every entry for an icon or a tick.
const GUTTER: f32 = 22.0;

fn indented(ui: &egui::Ui, label: &str) -> LayoutJob {
    let format = egui::TextFormat {
        font_id: egui::TextStyle::Button.resolve(ui.style()),
        color: egui::Color32::PLACEHOLDER,
        valign: egui::Align::Center,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.append(label, GUTTER, format);
    job
}

fn gutter_icon(ui: &egui::Ui, r: &egui::Response, icon: Option<Icon>, enabled: bool) {
    if let Some(icon) = icon {
        let at = egui::pos2(
            r.rect.left() + ui.spacing().button_padding.x + 8.0,
            r.rect.center().y,
        );
        crate::icons::paint(
            ui.painter(),
            egui::Rect::from_center_size(at, egui::Vec2::splat(16.0)),
            icon,
            enabled,
        );
    }
}

/// The keyboard chip round a menu entry's shortcut, which egui sets at the right.
pub(crate) fn kbd_chip(ui: &egui::Ui, r: &egui::Response, key: &str) {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text = ui
        .painter()
        .layout_no_wrap(key.to_string(), font, egui::Color32::PLACEHOLDER);
    let size = text.size() + egui::vec2(space::S, space::HAIR);
    let right = r.rect.right() - ui.spacing().button_padding.x + space::S / 2.0;
    let rect = egui::Rect::from_min_size(
        egui::pos2(right - size.x, r.rect.center().y - size.y / 2.0),
        size,
    );
    crate::theme::kbd_ring(ui, rect);
}

fn entry(
    ui: &mut egui::Ui,
    s: &AppState,
    label: String,
    cmd: &Command,
    check: Option<bool>,
    out: &mut Option<Command>,
) {
    let mut button = match check {
        Some(on) => egui::Button::new(checked(ui, s.icons, on, &label)),
        None => egui::Button::new(indented(ui, &label)),
    };
    if let Some(key) = cmd.shortcut() {
        button = button.shortcut_text(key);
    }
    let enabled = cmd.enabled(s);
    let r = ui.add_enabled(enabled, button);
    if let Some(key) = cmd.shortcut() {
        kbd_chip(ui, &r, key);
    }
    // The name without the tick glyph and the gutter that are drawn with it.
    r.widget_info(|| match check {
        Some(on) => egui::WidgetInfo::selected(egui::Role::MenuItemCheckBox, enabled, on, &label),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label),
    });
    if check.is_none() {
        gutter_icon(ui, &r, crate::toolbars::icon_for(cmd), enabled);
    }
    if !enabled {
        r.on_disabled_hover_text(cmd.disabled_note());
    } else if r.clicked() {
        *out = Some(cmd.clone());
        ui.close();
    }
}

fn draw(ui: &mut egui::Ui, s: &AppState, list: &[Item], out: &mut Option<Command>) {
    for item in list {
        match item {
            Item::Do(c) => entry(ui, s, c.label(), c, None, out),
            Item::As(label, c) => entry(ui, s, (*label).to_string(), c, None, out),
            Item::Check(c, on) => entry(ui, s, c.label(), c, Some(*on), out),
            Item::CheckAs(label, c, on) => entry(ui, s, (*label).to_string(), c, Some(*on), out),
            Item::Named(label, c, on) => entry(ui, s, label.clone(), c, *on, out),
            Item::Sub(name, inner) => {
                let icon = match *name {
                    "Import" => Some(Icon::Import),
                    "Export" => Some(Icon::Export),
                    "Coord Sys" => Some(Icon::Coord),
                    "Node" => Some(Icon::Node),
                    "Element" => Some(Icon::Element),
                    "Material" => Some(Icon::Material),
                    "Property" => Some(Icon::Property),
                    "Load" => Some(Icon::LoadSet),
                    "Constraint" => Some(Icon::ConstraintSet),
                    "Analysis" => Some(Icon::Analysis),
                    "Output" => Some(Icon::OutputSet),
                    "Orientation" => Some(Icon::ViewIso),
                    "Toolbars" => Some(Icon::ResetLayout),
                    _ => None,
                };
                let label = indented(ui, name);
                let r = ui.menu_button(label, |ui| {
                    ui.set_min_width(190.0);
                    draw(ui, s, inner, out);
                });
                gutter_icon(ui, &r.response, icon, true);
            }
            Item::Sep => {
                ui.separator();
            }
        }
    }
}

/// Draws the menu bar. `force_open` names a menu to hold open (`--show menu:<name>`).
pub fn bar(ui: &mut egui::Ui, s: &AppState, force_open: Option<&str>) -> Option<Command> {
    let mut out = None;
    egui::MenuBar::new().ui(ui, |ui| {
        for name in MENUS {
            let r = ui.menu_button(name, |ui| {
                ui.set_min_width(if name == "File" { 230.0 } else { 200.0 });
                draw(ui, s, &items(name, s), &mut out);
            });
            if force_open.is_some_and(|f| f.eq_ignore_ascii_case(name)) {
                egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&r.response));
            }
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_has_entries() {
        let s = AppState::new(crate::settings::Settings::default(), None);
        for name in MENUS {
            assert!(!items(name, &s).is_empty(), "{name}");
        }
    }
}
