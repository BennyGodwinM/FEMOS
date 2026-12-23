//! FEMAP-style toolbars: named strips with a grip, docked in rows under the
//! menu bar. They are data; every button sends a [`Command`].

use crate::commands::{Command, Stage};
use crate::entity::Kind;
use crate::geometry::FormKind as Form;
use crate::gfx::config::{DisplayMode, MouseTool, SelectMode, View, ViewItem};
use crate::icons::{self, Icon};
use crate::interop::Format;
use crate::meshing::{form::Motion, Preset, Tool as MeshTool};
use crate::model_ops::PropKind;
use crate::panes::entity_editor::draft::DraftKind;
use crate::post::Action as PostAction;
use crate::settings::Pane;
use crate::state::AppState;
use crate::theme::rgb;
use eframe::egui::{self, Frame, Margin, Sense, Stroke};
use serde::{Deserialize, Serialize};

pub struct Entry {
    pub icon: Icon,
    pub cmd: Command,
}

pub enum Tool {
    Button(Entry),
    /// A button with a drop-down arrow beside it listing related commands.
    Drop(Entry, Vec<Entry>),
    Sep,
}

pub struct Bar {
    pub id: &'static str,
    pub title: &'static str,
    /// Dock row it starts on.
    pub row: u8,
    pub tools: Vec<Tool>,
}

/// Where a toolbar is docked and whether it is shown.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub id: String,
    pub row: u8,
    pub visible: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarSettings {
    /// In the order they sit along their rows.
    pub bars: Vec<Place>,
    pub icon_size: f32,
    /// How much colour a disabled button keeps, 0 to 1.
    pub disabled_strength: f32,
}

pub const MOST_ROWS: u8 = 4;

impl Default for ToolbarSettings {
    fn default() -> Self {
        ToolbarSettings {
            bars: bars()
                .iter()
                .map(|b| Place {
                    id: b.id.to_string(),
                    row: b.row,
                    visible: true,
                })
                .collect(),
            icon_size: 18.0,
            disabled_strength: 0.5,
        }
    }
}

impl ToolbarSettings {
    /// Every known toolbar once: the stored order first, new ones at the end.
    pub fn places(&self) -> Vec<Place> {
        let all = bars();
        let mut out: Vec<Place> = Vec::new();
        for p in &self.bars {
            if all.iter().any(|b| b.id == p.id) && !out.iter().any(|o| o.id == p.id) {
                out.push(p.clone());
            }
        }
        for b in &all {
            if !out.iter().any(|o| o.id == b.id) {
                out.push(Place {
                    id: b.id.to_string(),
                    row: b.row,
                    visible: true,
                });
            }
        }
        out
    }

    pub fn shows(&self, id: &str) -> bool {
        self.places().iter().any(|p| p.id == id && p.visible)
    }

    pub fn toggle(&mut self, id: &str) {
        self.bars = self.places();
        if let Some(p) = self.bars.iter_mut().find(|p| p.id == id) {
            p.visible = !p.visible;
        }
    }

    pub fn sanitise(&mut self) {
        let clamp =
            |v: f32, lo: f32, hi: f32, d: f32| if v.is_finite() { v.clamp(lo, hi) } else { d };
        self.icon_size = clamp(self.icon_size, 12.0, 32.0, 18.0);
        self.disabled_strength = clamp(self.disabled_strength, 0.1, 1.0, 0.5);
        self.bars = self.places();
        for p in &mut self.bars {
            p.row = p.row.min(MOST_ROWS - 1);
        }
    }
}

fn entry(icon: Icon, cmd: Command) -> Entry {
    Entry { icon, cmd }
}

pub fn bars() -> Vec<Bar> {
    use Command as C;
    use Icon as I;
    use Stage as S;
    let go = |i: Icon, c: Command| Tool::Button(entry(i, c));
    let plan = |i: Icon, n: &'static str, s: Stage| Tool::Button(entry(i, C::Planned(n, s)));
    let planned = |i: Icon, n: &'static str, s: Stage| entry(i, C::Planned(n, s));
    let tool = |i: Icon, t: MeshTool, p: Preset| {
        Tool::Button(entry(i, C::Mesh(crate::meshing::Action::Open(t, p))))
    };
    let geo = |i: Icon, k: Form| {
        Tool::Button(entry(
            i,
            C::Geometry(crate::geometry::Action::Open(k, false)),
        ))
    };
    let drop = |i: Icon, c: Command, more: Vec<Entry>| Tool::Drop(entry(i, c), more);
    let pane = |i: Icon, p: Pane| Tool::Button(entry(i, C::TogglePane(p)));
    let bar = |id, title, row, tools| Bar {
        id,
        title,
        row,
        tools,
    };
    let kinds = |make: fn(Kind) -> Command| {
        Kind::ALL
            .into_iter()
            .filter(|k| *k != Kind::OutputVector)
            .map(|k| entry(icons::for_kind(k), make(k)))
            .collect()
    };
    let properties = PropKind::ALL
        .into_iter()
        .map(|p| entry(I::Property, C::NewProperty(p)))
        .collect();

    vec![
        bar(
            "standard",
            "Standard",
            0,
            vec![
                go(I::New, C::New),
                go(I::Open, C::Open),
                go(I::Save, C::Save),
                go(I::SaveAs, C::SaveAs),
                Tool::Sep,
                drop(
                    I::Import,
                    C::Import,
                    vec![
                        entry(I::Import, C::Import),
                        entry(I::OutputSet, C::ImportResults),
                        planned(I::GeoSolid, "Import Geometry...", S::Cad),
                    ],
                ),
                drop(
                    I::Export,
                    C::Export(Format::Nastran),
                    vec![
                        entry(I::Export, C::Export(Format::Nastran)),
                        entry(I::Export, C::Export(Format::CalculiX)),
                    ],
                ),
                Tool::Sep,
                go(I::Undo, C::Undo),
                go(I::Redo, C::Redo),
                go(I::Copy, C::CopySelected),
                go(I::Delete, C::DeleteSelected),
                Tool::Sep,
                go(I::Preferences, C::Preferences),
                plan(I::Help, "User Guide", S::Release),
                go(I::About, C::About),
            ],
        ),
        bar(
            "view",
            "View",
            0,
            vec![
                go(I::Redraw, C::Redraw),
                go(I::Autoscale, C::Autoscale),
                go(I::Rotate, C::RotateView),
                go(I::Pan, C::UseTool(MouseTool::Pan)),
                go(I::Zoom, C::UseTool(MouseTool::Zoom)),
                go(I::ZoomWindow, C::UseTool(MouseTool::ZoomWindow)),
                Tool::Sep,
                go(I::ViewSelect, C::ViewSelect),
                go(I::ViewOptions, C::ViewOptions),
                drop(
                    I::ShadedEdges,
                    C::RenderStyle(DisplayMode::ShadedEdges),
                    vec![
                        entry(I::Wireframe, C::RenderStyle(DisplayMode::Wireframe)),
                        entry(I::HiddenLine, C::RenderStyle(DisplayMode::HiddenLine)),
                        entry(I::Shaded, C::RenderStyle(DisplayMode::Shaded)),
                        entry(I::ShadedEdges, C::RenderStyle(DisplayMode::ShadedEdges)),
                    ],
                ),
                go(I::NewView, C::NewView),
            ],
        ),
        bar(
            "orient",
            "View Orient",
            0,
            vec![
                go(I::ViewTop, C::Orient(View::Top)),
                go(I::ViewBottom, C::Orient(View::Bottom)),
                go(I::ViewFront, C::Orient(View::Front)),
                go(I::ViewBack, C::Orient(View::Back)),
                go(I::ViewRight, C::Orient(View::Right)),
                go(I::ViewLeft, C::Orient(View::Left)),
                go(I::ViewIso, C::Orient(View::Isometric)),
                go(I::ViewDimetric, C::Orient(View::Dimetric)),
                go(I::ViewTrimetric, C::Orient(View::Trimetric)),
            ],
        ),
        bar(
            "model",
            "Model",
            1,
            vec![
                go(I::Coord, C::Create(Kind::CoordSys)),
                go(I::Node, C::Create(Kind::Node)),
                go(I::Element, C::NewDraft(DraftKind::Element)),
                go(I::Material, C::Create(Kind::Material)),
                drop(I::Property, C::NewProperty(PropKind::Shell), properties),
                Tool::Sep,
                go(I::LoadSet, C::Create(Kind::LoadSet)),
                go(I::ConstraintSet, C::Create(Kind::ConstraintSet)),
                go(I::Group, C::Create(Kind::Group)),
                go(I::Analysis, C::Analysis(crate::solve::Action::Manager)),
            ],
        ),
        bar(
            "select",
            "Select",
            1,
            vec![
                go(I::Select, C::EditSelected),
                go(I::PickElement, C::PickKind(SelectMode::Element)),
                go(I::PickNode, C::PickKind(SelectMode::Node)),
                go(I::ClearSelection, C::ClearSelection),
                go(I::Visibility, C::ToggleVisibility),
                go(I::ShowAll, C::ShowAll),
                go(I::Activate, C::ActivateSelected),
                drop(I::List, C::List(Kind::Node), kinds(C::List)),
                drop(
                    I::SelectAll,
                    C::SelectKind(Kind::Element),
                    kinds(C::SelectKind),
                ),
                plan(I::Measure, "Measure...", S::Later),
            ],
        ),
        bar(
            "display",
            "Entity Display",
            1,
            vec![
                go(I::Node, C::ToggleView(ViewItem::Nodes)),
                go(I::ElementQuad, C::ToggleView(ViewItem::Elements)),
                go(I::Load, C::ToggleView(ViewItem::Loads)),
                go(I::Constraint, C::ToggleView(ViewItem::Constraints)),
                go(I::Coord, C::ToggleView(ViewItem::CoordSystems)),
                drop(
                    I::Labels,
                    C::ToggleView(ViewItem::NodeLabels),
                    vec![
                        entry(I::Node, C::ToggleView(ViewItem::NodeLabels)),
                        entry(I::ElementQuad, C::ToggleView(ViewItem::ElementLabels)),
                    ],
                ),
            ],
        ),
        bar(
            "post",
            "Post",
            1,
            vec![
                go(I::Analyze, C::Analysis(crate::solve::Action::Analyze)),
                go(I::OutputSet, C::ImportResults),
                go(I::Deform, C::Post(PostAction::ToggleDeform)),
                go(I::Contour, C::Post(PostAction::ToggleContour)),
                go(I::Vector, C::Post(PostAction::OpenPane)),
                go(I::Animate, C::Post(PostAction::ToggleAnimate)),
                go(I::PreviousSet, C::Post(PostAction::PreviousSet)),
                go(I::NextSet, C::Post(PostAction::NextSet)),
                go(I::Markers, C::Post(PostAction::ToggleMarkers)),
            ],
        ),
        bar(
            "script",
            "Script",
            1,
            vec![
                go(I::Script, C::Script(crate::script::Action::OpenPane)),
                go(I::Play, C::Script(crate::script::Action::RunChosen)),
                go(I::Stop, C::Script(crate::script::Action::Stop)),
                go(I::Record, C::Script(crate::script::Action::ToggleRecord)),
            ],
        ),
        bar(
            "geometry",
            "Geometry",
            2,
            vec![
                geo(I::GeoPoint, Form::Point),
                geo(I::GeoCurve, Form::Line),
                geo(I::GeoSurface, Form::Surface),
                plan(I::GeoSolid, "Solid", S::Geometry),
            ],
        ),
        bar(
            "mesh",
            "Solids / Mesh",
            2,
            vec![
                geo(I::MeshControl, Form::SizeCurve),
                geo(I::MeshRegion, Form::MeshSurface),
                tool(I::Mesh, MeshTool::Between, Preset::Keep),
                Tool::Sep,
                tool(I::Extrude, MeshTool::Sweep, Preset::Extrude),
                tool(I::Revolve, MeshTool::Sweep, Preset::Revolve),
                tool(
                    I::Reflect,
                    MeshTool::Transform,
                    Preset::Copy(Motion::Reflect),
                ),
                tool(I::MergeNodes, MeshTool::Merge, Preset::Keep),
                tool(I::MeshQuality, MeshTool::Quality, Preset::Keep),
            ],
        ),
        bar(
            "loads",
            "Loads / Constraints",
            2,
            vec![
                go(I::NodalLoad, C::NewDraft(DraftKind::NodalLoad)),
                go(I::ElementLoad, C::NewDraft(DraftKind::ElementLoad)),
                go(I::Gravity, C::NewDraft(DraftKind::BodyLoad)),
                Tool::Sep,
                go(I::NodalConstraint, C::NewDraft(DraftKind::NodalConstraint)),
                go(I::Equation, C::NewDraft(DraftKind::Equation)),
            ],
        ),
        bar(
            "panes",
            "Panes",
            2,
            vec![
                pane(I::TreePane, Pane::ModelInfo),
                pane(I::EditorPane, Pane::EntityEditor),
                pane(I::ToolboxPane, Pane::MeshingToolbox),
                pane(I::MessagesPane, Pane::Messages),
                pane(I::TablePane, Pane::DataTable),
                pane(I::TablePane, Pane::StrengthChecks),
                pane(I::PostPane, Pane::PostProcessing),
                pane(I::Script, Pane::Script),
                Tool::Sep,
                go(I::ResetLayout, C::ResetLayout),
                go(I::Theme, C::SwitchTheme),
            ],
        ),
    ]
}

/// A menu line with an icon and, when `check` is given, a tick box.
pub fn menu_item(
    ui: &mut egui::Ui,
    icon: Option<Icon>,
    label: &str,
    enabled: bool,
    check: Option<bool>,
) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let color = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color().gamma_multiply(0.7)
    };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let height = (galley.size().y + 6.0).max(22.0);
    let lead = if check.is_some() { 46.0 } else { 26.0 };
    let width = (lead + galley.size().x + 16.0)
        .max(ui.available_width())
        .max(170.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, check == Some(true), label)
    });
    if enabled && response.hovered() {
        ui.painter()
            .rect_filled(rect, 2.0, ui.visuals().widgets.active.weak_bg_fill);
    }
    let mid = rect.center().y;
    let mut x = rect.left() + 4.0;
    if let Some(on) = check {
        let b = egui::Rect::from_center_size(egui::pos2(x + 7.0, mid), egui::Vec2::splat(13.0));
        let visuals = ui.visuals();
        ui.painter().rect(
            b,
            2.0,
            visuals.extreme_bg_color,
            visuals.widgets.inactive.bg_stroke,
            egui::StrokeKind::Inside,
        );
        if on {
            let tick = vec![
                b.min + egui::vec2(3.0, 6.5),
                b.min + egui::vec2(5.5, 9.5),
                b.min + egui::vec2(10.0, 3.5),
            ];
            ui.painter().add(egui::Shape::line(
                tick,
                Stroke::new(1.8, visuals.selection.stroke.color),
            ));
        }
        x += 20.0;
    }
    if let Some(icon) = icon {
        icons::paint(
            ui.painter(),
            egui::Rect::from_center_size(egui::pos2(x + 8.0, mid), egui::Vec2::splat(16.0)),
            icon,
            enabled,
        );
    }
    let indent = if icon.is_some() || check.is_none() {
        22.0
    } else {
        2.0
    };
    ui.painter().galley(
        egui::pos2(x + indent, mid - galley.size().y / 2.0),
        galley,
        color,
    );
    response
}

/// The icon a command wears on the toolbars, for menus to show too.
pub fn icon_for(cmd: &Command) -> Option<Icon> {
    bars()
        .into_iter()
        .flat_map(|b| b.tools)
        .find_map(|t| match t {
            Tool::Button(e) => (e.cmd == *cmd).then_some(e.icon),
            Tool::Drop(e, more) => std::iter::once(e)
                .chain(more)
                .find(|e| e.cmd == *cmd)
                .map(|e| e.icon),
            Tool::Sep => None,
        })
}

fn tip_of(cmd: &Command) -> String {
    let label = cmd.label();
    match cmd.shortcut() {
        Some(k) => format!("{label}  ({k})"),
        None => label,
    }
}

fn is_on(s: &AppState, cmd: &Command) -> bool {
    let v = &s.settings.graphics.view;
    match cmd {
        Command::TogglePane(p) => s.settings.layout.shows(*p),
        Command::Script(crate::script::Action::ToggleRecord) => s.script.recording(),
        Command::ToggleView(i) => i.is_on(v),
        Command::RenderStyle(m) => v.display_mode == *m,
        Command::PickKind(k) => v.select_mode == *k,
        Command::UseTool(t) => {
            let i = s.active_view.min(s.views.len().saturating_sub(1));
            s.views
                .get(i)
                .is_some_and(|view| view.viewport.tool == Some(*t))
        }
        _ => false,
    }
}

fn button(ui: &mut egui::Ui, s: &AppState, e: &Entry, out: &mut Option<Command>) {
    let enabled = e.cmd.enabled(s);
    let size = s.settings.toolbars.icon_size;
    let r = icons::tool_button(ui, e.icon, size, &e.cmd.label(), enabled, is_on(s, &e.cmd));
    let r = if enabled {
        r.on_hover_text(tip_of(&e.cmd))
    } else {
        r.on_hover_text(format!("{}\n{}", tip_of(&e.cmd), e.cmd.disabled_note()))
    };
    if enabled && r.clicked() {
        *out = Some(e.cmd.clone());
    }
}

/// The drop-down arrow beside a button.
fn arrow(ui: &mut egui::Ui, s: &AppState, head: &Entry, more: &[Entry], out: &mut Option<Command>) {
    let h = s.settings.toolbars.icon_size + 6.0;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ARROW, h), Sense::click());
    let label = format!("More: {}", head.cmd.label());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    if r.hovered() {
        ui.painter()
            .rect_filled(rect, 2.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let c = rect.center() + egui::vec2(0.0, 2.0);
    let tri = vec![
        c + egui::vec2(-3.5, -2.0),
        c + egui::vec2(3.5, -2.0),
        c + egui::vec2(0.0, 2.0),
    ];
    ui.painter().add(egui::Shape::convex_polygon(
        tri,
        ui.visuals().text_color(),
        Stroke::NONE,
    ));
    egui::Popup::menu(&r).show(|ui| {
        for e in more {
            let enabled = e.cmd.enabled(s);
            let item = menu_item(ui, Some(e.icon), &e.cmd.label(), enabled, None);
            if !enabled {
                item.on_hover_text(e.cmd.disabled_note());
            } else if item.clicked() {
                *out = Some(e.cmd.clone());
                ui.close();
            }
        }
    });
}

const ARROW: f32 = 11.0;
const GRIP: f32 = 8.0;
const SEP: f32 = 7.0;
const GAP: f32 = 1.0;
const PAD: f32 = 3.0;
const BETWEEN: f32 = 4.0;

fn width(bar: &Bar, size: f32) -> f32 {
    let b = size + 6.0;
    let inner: f32 = bar
        .tools
        .iter()
        .map(|t| match t {
            Tool::Button(_) => b + GAP,
            Tool::Drop(..) => b + ARROW + 2.0 * GAP,
            Tool::Sep => SEP + GAP,
        })
        .sum();
    GRIP + inner + 2.0 * PAD
}

fn strip(ui: &mut egui::Ui, s: &AppState, bar: &Bar, out: &mut Option<Command>) {
    let p = s.palette();
    let size = s.settings.toolbars.icon_size;
    let edge = rgb(p.toolbar_edge);
    let margin = Margin {
        left: PAD as i8,
        right: PAD as i8,
        top: 1,
        bottom: 1,
    };
    Frame::new()
        .fill(rgb(p.toolbar))
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(3.0)
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let (grip, g) =
                    ui.allocate_exact_size(egui::vec2(GRIP, size + 6.0), Sense::hover());
                g.on_hover_text(format!(
                    "{} toolbar. Right-click to show or hide toolbars.",
                    bar.title
                ));
                let mut y = grip.top() + 4.0;
                while y < grip.bottom() - 3.0 {
                    for x in [1.0, 4.0] {
                        let dot = egui::Rect::from_min_size(
                            egui::pos2(grip.left() + x, y),
                            egui::Vec2::splat(2.0),
                        );
                        ui.painter().rect_filled(dot, 0.0, edge);
                    }
                    y += 4.0;
                }
                for tool in &bar.tools {
                    match tool {
                        Tool::Button(e) => button(ui, s, e, out),
                        Tool::Drop(e, more) => {
                            button(ui, s, e, out);
                            arrow(ui, s, e, more, out);
                        }
                        Tool::Sep => {
                            let (r, _) =
                                ui.allocate_exact_size(egui::vec2(SEP, size + 6.0), Sense::hover());
                            ui.painter().vline(
                                r.center().x,
                                r.y_range().shrink(2.0),
                                Stroke::new(1.0, edge),
                            );
                        }
                    }
                }
            });
        });
}

fn list(ui: &mut egui::Ui, s: &AppState, out: &mut Option<Command>) {
    ui.set_min_width(200.0);
    ui.strong("Toolbars");
    ui.separator();
    let places = s.settings.toolbars.places();
    for bar in bars() {
        let on = places.iter().any(|p| p.id == bar.id && p.visible);
        if menu_item(ui, None, bar.title, true, Some(on)).clicked() {
            *out = Some(Command::ToggleToolbar(bar.id));
            ui.close();
        }
    }
    ui.separator();
    if menu_item(ui, Some(Icon::ResetLayout), "Reset Toolbars", true, None).clicked() {
        *out = Some(Command::ResetToolbars);
        ui.close();
    }
}

/// Draws the docked rows. `force_open` holds the show/hide list open
/// (`--show toolbars`).
pub fn show(ui: &mut egui::Ui, s: &AppState, force_open: bool) -> Option<Command> {
    let mut out = None;
    let all = bars();
    let places = s.settings.toolbars.places();
    let size = s.settings.toolbars.icon_size;
    let room = ui.available_width();
    ui.spacing_mut().item_spacing.y = 2.0;
    let mut drawn = false;
    for row in 0..MOST_ROWS {
        // A row that does not fit the window continues on the next line.
        let mut lines: Vec<Vec<&Bar>> = Vec::new();
        let mut used = 0.0;
        for place in places.iter().filter(|p| p.visible && p.row == row) {
            let Some(bar) = all.iter().find(|b| b.id == place.id) else {
                continue;
            };
            let w = width(bar, size);
            if lines.is_empty() || used + w > room {
                lines.push(Vec::new());
                used = 0.0;
            }
            used += w + BETWEEN;
            if let Some(line) = lines.last_mut() {
                line.push(bar);
            }
        }
        for line in lines {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = BETWEEN;
                for bar in line {
                    drawn = true;
                    strip(ui, s, bar, &mut out);
                }
            });
        }
    }
    if !drawn {
        ui.weak("All toolbars are hidden. Right-click here to show them.");
    }

    // Right-click anywhere on the toolbar area, buttons included.
    let area = ui.max_rect().with_max_y(ui.min_rect().bottom()).expand(3.0);
    let clicked = ui.input(|i| i.pointer.secondary_clicked())
        && ui
            .ctx()
            .pointer_interact_pos()
            .is_some_and(|p| area.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
    let id = egui::Id::unique("toolbar-list");
    let mut popup = egui::Popup::new(
        id,
        ui.ctx().clone(),
        egui::PopupAnchor::PointerFixed,
        ui.layer_id(),
    )
    .kind(egui::PopupKind::Menu)
    .layout(egui::Layout::top_down_justified(egui::Align::Min))
    .open_memory(clicked.then_some(egui::SetOpenCommand::Bool(true)));
    if force_open {
        popup = popup
            .open(true)
            .at_position(egui::pos2(area.left() + 320.0, area.bottom() - 4.0));
    }
    popup.show(|ui| list(ui, s, &mut out));
    out
}

/// The Preferences section for toolbars.
pub fn preferences(ui: &mut egui::Ui, t: &mut ToolbarSettings) {
    t.bars = t.places();
    egui::Grid::new("toolbar-sizes")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.label("Toolbar icon size");
            ui.add(egui::Slider::new(&mut t.icon_size, 12.0..=32.0).step_by(1.0));
            ui.end_row();
            ui.label("Colour of disabled icons");
            ui.add(egui::Slider::new(&mut t.disabled_strength, 0.1..=1.0).step_by(0.05));
            ui.end_row();
        });
    ui.add_space(6.0);
    let all = bars();
    let mut swap = None;
    egui::Grid::new("toolbar-places")
        .num_columns(4)
        .striped(true)
        .spacing([14.0, 3.0])
        .show(ui, |ui| {
            for h in ["Toolbar", "Shown", "Row", "Order"] {
                ui.strong(h);
            }
            ui.end_row();
            let count = t.bars.len();
            for (i, p) in t.bars.iter_mut().enumerate() {
                ui.label(
                    all.iter()
                        .find(|b| b.id == p.id)
                        .map_or(p.id.as_str(), |b| b.title),
                );
                ui.checkbox(&mut p.visible, "");
                let mut row = p.row + 1;
                ui.add(egui::DragValue::new(&mut row).range(1..=MOST_ROWS));
                p.row = row - 1;
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("Up")).clicked() {
                        swap = Some((i - 1, i));
                    }
                    if ui
                        .add_enabled(i + 1 < count, egui::Button::new("Down"))
                        .clicked()
                    {
                        swap = Some((i, i + 1));
                    }
                });
                ui.end_row();
            }
        });
    if let Some((a, b)) = swap {
        t.bars.swap(a, b);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui.button("Restore toolbar defaults").clicked() {
            *t = ToolbarSettings::default();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_toolbar_command_has_an_icon() {
        for bar in bars() {
            for tool in &bar.tools {
                let entries: Vec<&Entry> = match tool {
                    Tool::Button(e) => vec![e],
                    Tool::Drop(e, more) => std::iter::once(e).chain(more).collect(),
                    Tool::Sep => vec![],
                };
                for e in entries {
                    assert!(Icon::ALL.contains(&e.icon), "{} {}", bar.id, e.cmd.label());
                }
            }
        }
    }

    #[test]
    fn visibility_survives_a_settings_round_trip() {
        let mut s = crate::settings::Settings::default();
        s.toolbars.toggle("post");
        s.toolbars.toggle("view");
        s.toolbars.toggle("view");
        let text = serde_json::to_string(&s).unwrap_or_default();
        let back: crate::settings::Settings = serde_json::from_str(&text).unwrap_or_default();
        assert!(!back.toolbars.shows("post") && back.toolbars.shows("view"));
        assert_eq!(back.toolbars, s.toolbars);
    }

    #[test]
    fn a_new_toolbar_appears_in_old_settings() {
        let t = ToolbarSettings {
            bars: vec![
                Place {
                    id: "model".into(),
                    row: 0,
                    visible: false,
                },
                Place {
                    id: "gone".into(),
                    row: 0,
                    visible: true,
                },
            ],
            ..ToolbarSettings::default()
        };
        let places = t.places();
        assert_eq!(places.len(), bars().len());
        assert!(!t.shows("model") && t.shows("standard"));
    }

    #[test]
    fn the_command_toggles_a_toolbar() {
        let mut s = AppState::new(crate::settings::Settings::default(), None);
        crate::commands::dispatch(&mut s, Command::ToggleToolbar("mesh"));
        assert!(!s.settings.toolbars.shows("mesh"));
        crate::commands::dispatch(&mut s, Command::ResetToolbars);
        assert!(s.settings.toolbars.shows("mesh"));
    }
}
