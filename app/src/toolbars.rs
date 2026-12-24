//! FEMAP-style toolbars: named strips with a grip, docked in rows along any
//! edge or floating as small palettes. They are data; every button sends a
//! [`Command`]. What is on each bar can be chosen, and new bars made.

use crate::commands::Command;
use crate::dock::bars::{self as docking, BarHit, Dest};
use crate::dock::{Drag, Moving};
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
use crate::theme::{rgb, Palette};
use crate::theme::{space, stroke};
use eframe::egui::{self, pos2, vec2, Frame, Id, Margin, Order, Rect, Sense, Stroke};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone)]
pub struct Entry {
    pub icon: Icon,
    pub cmd: Command,
}

#[derive(Clone)]
pub enum Tool {
    Button(Entry),
    /// A button with a drop-down arrow beside it listing related commands.
    Drop(Entry, Vec<Entry>),
    Sep,
}

pub struct Bar {
    pub id: String,
    pub title: String,
    /// Dock row it starts on.
    pub row: u8,
    pub tools: Vec<Tool>,
}

/// The edge a toolbar is docked to, or floating.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Edge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
    Float,
}

/// Where a toolbar is and whether it is shown.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub id: String,
    pub row: u8,
    pub visible: bool,
    pub edge: Edge,
    /// Where it floats, from the top left below the menu bar.
    pub pos: [f32; 2],
}

/// A toolbar the user made.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomBar {
    pub id: String,
    pub title: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarSettings {
    /// In the order they sit along their rows.
    pub bars: Vec<Place>,
    pub icon_size: f32,
    /// How much colour a disabled button keeps, 0 to 1.
    pub disabled_strength: f32,
    /// Toolbars the user made.
    pub custom: Vec<CustomBar>,
    /// The command keys on a bar, where they are not the built-in ones.
    pub contents: BTreeMap<String, Vec<String>>,
}

pub const MOST_ROWS: u8 = 4;

/// A separator in a bar's list of command keys.
pub const SEPARATOR: &str = "-";

impl Default for ToolbarSettings {
    fn default() -> Self {
        ToolbarSettings {
            bars: bars()
                .iter()
                .map(|b| Place {
                    id: b.id.clone(),
                    row: b.row,
                    visible: true,
                    ..Place::default()
                })
                .collect(),
            icon_size: 18.0,
            disabled_strength: 0.5,
            custom: Vec::new(),
            contents: BTreeMap::new(),
        }
    }
}

/// The name a command is stored under.
pub fn key_of(cmd: &Command) -> String {
    match cmd {
        Command::Script(crate::script::Action::RunFile(p)) => format!("script:{}", p.display()),
        _ => crate::script::app_api::name_of(cmd).unwrap_or_else(|| format!("cmd:{}", cmd.label())),
    }
}

/// Every command a toolbar can carry, scripts apart, by key.
pub fn registry() -> &'static [(String, Command)] {
    static ALL: OnceLock<Vec<(String, Command)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out: Vec<(String, Command)> = Vec::new();
        let on_bars = bars()
            .into_iter()
            .flat_map(|b| b.tools)
            .flat_map(|t| match t {
                Tool::Button(e) => vec![e.cmd],
                Tool::Drop(e, more) => std::iter::once(e).chain(more).map(|e| e.cmd).collect(),
                Tool::Sep => Vec::new(),
            });
        let named = crate::script::app_api::table().into_iter().map(|t| t.1);
        for cmd in on_bars.chain(named) {
            if matches!(cmd, Command::Planned(..)) {
                continue;
            }
            let key = key_of(&cmd);
            if !out.iter().any(|o| o.0 == key) {
                out.push((key, cmd));
            }
        }
        out
    })
}

/// The button for a stored key, if it still names something.
pub fn entry_of(key: &str) -> Option<Entry> {
    let cmd = match key.strip_prefix("script:") {
        Some(path) => Command::Script(crate::script::Action::RunFile(PathBuf::from(path))),
        None => registry().iter().find(|r| r.0 == key)?.1.clone(),
    };
    let icon = icon_for(&cmd).unwrap_or(Icon::Script);
    Some(Entry { icon, cmd })
}

impl ToolbarSettings {
    /// The built-in bars with the user's changes, then the user's own.
    pub fn all_bars(&self) -> Vec<Bar> {
        let mut out = bars();
        out.extend(self.custom.iter().map(|c| Bar {
            id: c.id.clone(),
            title: c.title.clone(),
            row: 2,
            tools: Vec::new(),
        }));
        for bar in &mut out {
            if let Some(keys) = self.contents.get(&bar.id) {
                bar.tools = keys
                    .iter()
                    .filter_map(|k| {
                        if k == SEPARATOR {
                            Some(Tool::Sep)
                        } else {
                            entry_of(k).map(Tool::Button)
                        }
                    })
                    .collect();
            }
        }
        out
    }

    /// The keys on a bar as it stands.
    pub fn keys_of(&self, id: &str) -> Vec<String> {
        if let Some(keys) = self.contents.get(id) {
            return keys.clone();
        }
        bars()
            .iter()
            .filter(|b| b.id == id)
            .flat_map(|b| &b.tools)
            .map(|t| match t {
                Tool::Button(e) | Tool::Drop(e, _) => key_of(&e.cmd),
                Tool::Sep => SEPARATOR.to_string(),
            })
            .collect()
    }

    /// Makes a toolbar, floating so that it is seen. Returns its id.
    pub fn create(&mut self, title: &str) -> Option<String> {
        let title = title.trim();
        if title.is_empty() || self.custom.len() >= 32 {
            return None;
        }
        let id = (1..)
            .map(|n| format!("custom-{n}"))
            .find(|id| !self.custom.iter().any(|c| &c.id == id))?;
        self.bars = self.places();
        self.custom.push(CustomBar {
            id: id.clone(),
            title: title.to_string(),
        });
        self.contents.insert(id.clone(), Vec::new());
        self.bars.push(Place {
            id: id.clone(),
            row: 2,
            visible: true,
            edge: Edge::Float,
            pos: [420.0, 120.0],
        });
        Some(id)
    }

    pub fn remove_custom(&mut self, id: &str) {
        if self.custom.iter().any(|c| c.id == id) {
            self.custom.retain(|c| c.id != id);
            self.contents.remove(id);
            self.bars.retain(|p| p.id != id);
        }
    }

    /// Every known toolbar once: the stored order first, new ones at the end.
    pub fn places(&self) -> Vec<Place> {
        let all: Vec<(String, u8)> = bars()
            .into_iter()
            .map(|b| (b.id, b.row))
            .chain(self.custom.iter().map(|c| (c.id.clone(), 2)))
            .collect();
        let mut out: Vec<Place> = Vec::new();
        for p in &self.bars {
            if all.iter().any(|b| b.0 == p.id) && !out.iter().any(|o| o.id == p.id) {
                out.push(p.clone());
            }
        }
        for (id, row) in all {
            if !out.iter().any(|o| o.id == id) {
                out.push(Place {
                    id,
                    row,
                    visible: true,
                    ..Place::default()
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
        self.custom.truncate(32);
        self.bars = self.places();
        for p in &mut self.bars {
            p.row = p.row.min(MOST_ROWS - 1);
            for v in &mut p.pos {
                *v = clamp(*v, 0.0, 10_000.0, 40.0);
            }
        }
    }
}

fn entry(icon: Icon, cmd: Command) -> Entry {
    Entry { icon, cmd }
}

pub fn bars() -> Vec<Bar> {
    use Command as C;
    use Icon as I;
    let go = |i: Icon, c: Command| Tool::Button(entry(i, c));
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
    let bar = |id: &str, title: &str, row, tools| Bar {
        id: id.to_string(),
        title: title.to_string(),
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
                        entry(I::GeoSolid, C::Gmsh(crate::gmsh::Action::ImportPick)),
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
                go(I::Help, C::Tool(crate::tools::Action::Help(None))),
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
                go(
                    I::Measure,
                    C::Tool(crate::tools::Action::Open(crate::tools::Dialog::Measure)),
                ),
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
                go(I::Criteria, C::Post(PostAction::ToggleCriteria)),
                go(I::VectorPlot, C::Post(PostAction::ToggleVectors)),
                go(I::Freebody, C::Post(PostAction::ToggleFreebody)),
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
                go(
                    I::GeoSolid,
                    C::Geometry(crate::geometry::Action::Open(
                        crate::geometry::form::FormKind::Box,
                        false,
                    )),
                ),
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
    response.widget_info(|| match check {
        // Only a tick entry has a state: a plain entry must stay "invocable".
        Some(on) => egui::WidgetInfo::selected(egui::Role::MenuItemCheckBox, enabled, on, label),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, label),
    });
    if enabled && response.hovered() {
        ui.painter().rect_filled(
            rect,
            crate::theme::radii(ui.ctx()).sm,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let mid = rect.center().y;
    let mut x = rect.left() + 4.0;
    if let Some(on) = check {
        let b = egui::Rect::from_center_size(egui::pos2(x + 7.0, mid), egui::Vec2::splat(13.0));
        let t = crate::theme::current(ui.ctx());
        let (fill, edge) = if on {
            (t.p.accent, t.p.accent)
        } else {
            (t.p.input, t.p.border_accented)
        };
        ui.painter().rect(
            b,
            t.r.sm.min(4.0),
            rgb(fill),
            Stroke::new(stroke::THIN, rgb(edge)),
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
                Stroke::new(stroke::MEDIUM, rgb(t.p.on_accent)),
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

const ARROW: f32 = 11.0;
const GRIP: f32 = 8.0;
const SEP: f32 = 7.0;
const GAP: f32 = 1.0;
const PAD: f32 = 3.0;
const BETWEEN: f32 = 4.0;
/// Widest floating toolbar before its buttons wrap.
const PALETTE_WIDTH: f32 = 320.0;

/// What the toolbars asked for in a frame.
#[derive(Default)]
struct Out {
    command: Option<Command>,
    /// The bar whose grip or title is being dragged.
    grabbed: Option<String>,
    /// A bar double-clicked: to float it, or to dock it.
    toggled: Option<String>,
}

/// The drop-down arrow beside a button, or under it on an upright bar.
fn arrow(
    ui: &mut egui::Ui,
    s: &AppState,
    head: &Entry,
    more: &[Entry],
    upright: bool,
    out: &mut Out,
) {
    let side = s.settings.toolbars.icon_size + 6.0;
    let extent = if upright {
        vec2(side, ARROW)
    } else {
        vec2(ARROW, side)
    };
    let (rect, r) = ui.allocate_exact_size(extent, Sense::click());
    let label = format!("More: {}", head.cmd.label());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    if r.hovered() {
        ui.painter().rect_filled(
            rect,
            crate::theme::radii(ui.ctx()).sm,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let c = rect.center() + vec2(0.0, if upright { 0.0 } else { 2.0 });
    let tri = vec![
        c + vec2(-3.5, -2.0),
        c + vec2(3.5, -2.0),
        c + vec2(0.0, 2.0),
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
                out.command = Some(e.cmd.clone());
                ui.close();
            }
        }
    });
}

/// The length of a docked bar along its own direction.
fn length(bar: &Bar, size: f32) -> f32 {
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

/// The dotted handle. Dragging it moves the bar, a double click floats it.
fn grip(ui: &mut egui::Ui, p: &Palette, bar: &Bar, side: f32, upright: bool, out: &mut Out) {
    let extent = if upright {
        vec2(side, GRIP)
    } else {
        vec2(GRIP, side)
    };
    let (rect, r) = ui.allocate_exact_size(extent, Sense::click_and_drag());
    let label = format!("Move {} toolbar", bar.title);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    let edge = rgb(if r.hovered() {
        p.accent
    } else {
        p.toolbar_edge
    });
    let long = if upright { rect.width() } else { rect.height() };
    let mut along = 4.0;
    while along < long - 3.0 {
        for across in [1.0, 4.0] {
            let at = if upright {
                pos2(rect.left() + along, rect.top() + across)
            } else {
                pos2(rect.left() + across, rect.top() + along)
            };
            ui.painter()
                .rect_filled(Rect::from_min_size(at, egui::Vec2::splat(2.0)), 0.0, edge);
        }
        along += 4.0;
    }
    if r.drag_started_by(egui::PointerButton::Primary) {
        out.grabbed = Some(bar.id.clone());
    }
    if r.double_clicked() {
        out.toggled = Some(bar.id.clone());
    }
    r.on_hover_text(format!(
        "{} toolbar. Drag to move it; right-click to show or hide toolbars.",
        bar.title
    ));
}

/// The buttons of a bar, in the direction the `ui` lays out.
fn tools(ui: &mut egui::Ui, s: &AppState, p: &Palette, bar: &Bar, upright: bool, out: &mut Out) {
    let side = s.settings.toolbars.icon_size + 6.0;
    let edge = rgb(p.toolbar_edge);
    for tool in &bar.tools {
        match tool {
            Tool::Button(e) => button(ui, s, e, &mut out.command),
            Tool::Drop(e, more) => {
                button(ui, s, e, &mut out.command);
                arrow(ui, s, e, more, upright, out);
            }
            Tool::Sep => {
                let extent = if upright {
                    vec2(side, SEP)
                } else {
                    vec2(SEP, side)
                };
                let (r, _) = ui.allocate_exact_size(extent, Sense::hover());
                if upright {
                    ui.painter().hline(
                        r.x_range().shrink(2.0),
                        r.center().y,
                        Stroke::new(stroke::THIN, edge),
                    );
                } else {
                    ui.painter().vline(
                        r.center().x,
                        r.y_range().shrink(2.0),
                        Stroke::new(stroke::THIN, edge),
                    );
                }
            }
        }
    }
}

/// One docked bar. Returns where it was drawn.
fn strip(ui: &mut egui::Ui, s: &AppState, bar: &Bar, upright: bool, out: &mut Out) -> Rect {
    let p = s.palette();
    let side = s.settings.toolbars.icon_size + 6.0;
    let (across, along) = (1, PAD as i8);
    let margin = if upright {
        Margin::symmetric(across, along)
    } else {
        Margin::symmetric(along, across)
    };
    Frame::new()
        .fill(rgb(p.toolbar))
        .stroke(Stroke::new(stroke::THIN, rgb(p.toolbar_edge)))
        .corner_radius(crate::theme::radii(ui.ctx()).md)
        .inner_margin(margin)
        .show(ui, |ui| {
            let body = |ui: &mut egui::Ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
                grip(ui, &p, bar, side, upright, out);
                tools(ui, s, &p, bar, upright, out);
            };
            if upright {
                ui.vertical(body);
            } else {
                ui.horizontal(body);
            }
        })
        .response
        .rect
}

fn list(ui: &mut egui::Ui, s: &AppState, out: &mut Out) {
    ui.set_min_width(200.0);
    ui.strong("Toolbars");
    ui.separator();
    let places = s.settings.toolbars.places();
    for bar in s.settings.toolbars.all_bars() {
        let on = places.iter().any(|p| p.id == bar.id && p.visible);
        if menu_item(ui, None, &bar.title, true, Some(on)).clicked() {
            out.command = Some(Command::ToggleToolbar(bar.id.clone()));
            ui.close();
        }
    }
    ui.separator();
    if menu_item(ui, Some(Icon::Preferences), "Customize...", true, None).clicked() {
        out.command = Some(Command::Window(crate::dock::Action::Customize));
        ui.close();
    }
    if menu_item(ui, Some(Icon::ResetLayout), "Reset Toolbars", true, None).clicked() {
        out.command = Some(Command::ResetToolbars);
        ui.close();
    }
}

/// The rows of one edge, each wrapped to the room there is.
fn rows(
    ui: &mut egui::Ui,
    s: &AppState,
    all: &[Bar],
    places: &[Place],
    edge: Edge,
    hits: &mut Vec<BarHit>,
    out: &mut Out,
) {
    let upright = matches!(edge, Edge::Left | Edge::Right);
    let size = s.settings.toolbars.icon_size;
    let room = if upright {
        ui.available_height()
    } else {
        ui.available_width()
    };
    // Row 0 is the one at the edge of the window.
    let inward = matches!(edge, Edge::Top | Edge::Left);
    for k in 0..MOST_ROWS {
        let row = if inward { k } else { MOST_ROWS - 1 - k };
        let mut lines: Vec<Vec<&Bar>> = Vec::new();
        let mut used = 0.0;
        for place in places
            .iter()
            .filter(|p| p.visible && p.edge == edge && p.row == row)
        {
            let Some(bar) = all.iter().find(|b| b.id == place.id) else {
                continue;
            };
            let w = length(bar, size);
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
            let body = |ui: &mut egui::Ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::splat(BETWEEN);
                for bar in line {
                    let rect = strip(ui, s, bar, upright, out);
                    hits.push(BarHit {
                        id: bar.id.clone(),
                        rect,
                        edge,
                        row,
                    });
                }
            };
            if upright {
                ui.vertical(body);
            } else {
                ui.horizontal(body);
            }
        }
    }
}

/// The show/hide list on a right click anywhere on a toolbar area.
fn context_list(ui: &egui::Ui, s: &AppState, edge: Edge, force_open: bool, out: &mut Out) {
    let area = ui.max_rect().with_max_y(ui.min_rect().bottom()).expand(3.0);
    let clicked = ui.input(|i| i.pointer.secondary_clicked())
        && ui
            .ctx()
            .pointer_interact_pos()
            .is_some_and(|p| area.contains(p) && ui.ctx().layer_id_at(p) == Some(ui.layer_id()));
    let id = Id::unique(("toolbar-list", edge as u8));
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
            .at_position(pos2(area.left() + 320.0, area.bottom() - 4.0));
    }
    popup.show(|ui| list(ui, s, out));
}

/// The floating palettes.
fn floating(
    ctx: &egui::Context,
    s: &AppState,
    all: &[Bar],
    places: &[Place],
    window: Rect,
    out: &mut Out,
) {
    let p = s.palette();
    let size = s.settings.toolbars.icon_size;
    for place in places.iter().filter(|p| p.visible && p.edge == Edge::Float) {
        let Some(bar) = all.iter().find(|b| b.id == place.id) else {
            continue;
        };
        let width = (length(bar, size) - GRIP).clamp(110.0, PALETTE_WIDTH);
        let lines = ((length(bar, size) - GRIP) / width).ceil().max(1.0);
        let height = 24.0 + lines * (size + 7.0);
        let at = crate::dock::geom::keep_inside(
            place.pos,
            [width + 6.0, height],
            window,
            vec2(110.0, 40.0),
        )
        .min;
        egui::Area::new(Id::unique(("floating-toolbar", &bar.id)))
            .order(Order::Middle)
            .fixed_pos(at)
            .constrain(false)
            .fade_in(false)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(rgb(p.toolbar))
                    .stroke(Stroke::new(stroke::THIN, rgb(p.border_accented)))
                    .corner_radius(crate::theme::radii(ui.ctx()).md)
                    .inner_margin(Margin::same(space::XXS as i8))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
                        let (title, r) =
                            ui.allocate_exact_size(vec2(width, 19.0), Sense::click_and_drag());
                        r.widget_info(|| {
                            let name = format!("{} toolbar caption", bar.title);
                            egui::WidgetInfo::labeled(egui::Role::TitleBar, true, name)
                        });
                        ui.painter().rect_filled(
                            title,
                            crate::theme::radii(ui.ctx()).sm,
                            rgb(p.caption),
                        );
                        ui.painter_at(title.with_max_x(title.right() - 20.0)).text(
                            title.left_center() + vec2(6.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            &bar.title,
                            egui::TextStyle::Small.resolve(ui.style()),
                            rgb(p.caption_text),
                        );
                        let close = Rect::from_center_size(
                            title.right_center() - vec2(10.0, 0.0),
                            egui::Vec2::splat(16.0),
                        );
                        let x = ui.interact(close, ui.scope_id().with("close"), Sense::click());
                        let label = format!("Close {} toolbar", bar.title);
                        x.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, &label)
                        });
                        icons::paint(ui.painter(), close.shrink(2.0), Icon::Close, true);
                        if x.clicked() {
                            out.command = Some(Command::ToggleToolbar(bar.id.clone()));
                        }
                        if r.drag_started_by(egui::PointerButton::Primary) {
                            out.grabbed = Some(bar.id.clone());
                        }
                        if r.double_clicked() {
                            out.toggled = Some(bar.id.clone());
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
                            if bar.tools.is_empty() {
                                ui.weak("Empty. Use Customize.");
                            }
                            tools(ui, s, &p, bar, false, out);
                        });
                    });
            });
    }
}

/// Draws the toolbars along the edges of `ui` and the floating ones, and moves
/// any being dragged. `force_open` holds the show/hide list open
/// (`--show toolbars`).
pub fn show(ui: &mut egui::Ui, s: &mut AppState, force_open: bool) -> Vec<Command> {
    let mut out = Out::default();
    let mut commands = Vec::new();
    let window = ui.available_rect_before_wrap();
    let all = s.settings.toolbars.all_bars();
    let places = s.settings.toolbars.places();
    let p = s.palette();
    let mut hits = std::mem::take(&mut s.dock.toolbars.hits);
    hits.clear();
    let shown = |edge: Edge| places.iter().any(|p| p.visible && p.edge == edge);
    let frame = Frame::new()
        .fill(rgb(p.bar))
        .stroke(Stroke::new(stroke::THIN, rgb(p.border)))
        .inner_margin(Margin::same(space::XS as i8));
    let state = &*s;
    egui::Panel::top("toolbars")
        .resizable(false)
        .frame(frame)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            rows(ui, state, &all, &places, Edge::Top, &mut hits, &mut out);
            if !places.iter().any(|p| p.visible) {
                ui.weak("All toolbars are hidden. Right-click here to show them.");
            }
            commands.extend(crate::script::toolbar(ui, state));
            context_list(ui, state, Edge::Top, force_open, &mut out);
        });
    if shown(Edge::Bottom) {
        egui::Panel::bottom("toolbars-bottom")
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                rows(ui, state, &all, &places, Edge::Bottom, &mut hits, &mut out);
                context_list(ui, state, Edge::Bottom, false, &mut out);
            });
    }
    for (edge, id) in [
        (Edge::Left, "toolbars-left"),
        (Edge::Right, "toolbars-right"),
    ] {
        if !shown(edge) {
            continue;
        }
        let panel = if edge == Edge::Left {
            egui::Panel::left(id)
        } else {
            egui::Panel::right(id)
        };
        // As narrow as its columns.
        let size = state.settings.toolbars.icon_size;
        let mut columns: Vec<u8> = places
            .iter()
            .filter(|p| p.visible && p.edge == edge)
            .map(|p| p.row)
            .collect();
        columns.sort_unstable();
        columns.dedup();
        let count = columns.len() as f32;
        panel
            .resizable(false)
            .exact_size(count * (size + 10.0) + (count - 1.0).max(0.0) * BETWEEN + 8.0)
            .frame(frame)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = BETWEEN;
                    rows(ui, state, &all, &places, edge, &mut hits, &mut out);
                });
                context_list(ui, state, edge, false, &mut out);
            });
    }
    floating(ui.ctx(), state, &all, &places, window, &mut out);
    s.dock.toolbars.hits = hits;
    s.dock.toolbars.window = Some(window);

    if let Some(id) = out.grabbed {
        let from = ui
            .input(|i| i.pointer.press_origin().or(i.pointer.latest_pos()))
            .unwrap_or_default();
        s.dock.drag = Some(Drag {
            moving: Moving::Toolbar(id),
            from,
            live: false,
            grab: None,
            staged: None,
        });
    }
    if let Some(id) = out.toggled {
        toggle_float(s, &id);
    }
    drag(ui.ctx(), s);
    commands.extend(out.command);
    commands
}

/// Floats a docked bar, or docks a floating one on its own row at the top.
pub fn toggle_float(s: &mut AppState, id: &str) {
    let mut places = s.settings.toolbars.places();
    let row = s
        .settings
        .toolbars
        .all_bars()
        .iter()
        .find(|b| b.id == id)
        .map_or(0, |b| b.row);
    let Some(place) = places.iter().find(|p| p.id == id) else {
        return;
    };
    let dest = if place.edge == Edge::Float {
        Dest::Dock {
            edge: Edge::Top,
            row,
            before: None,
        }
    } else {
        Dest::Float([160.0, 90.0])
    };
    docking::move_bar(&mut places, id, &dest);
    s.settings.toolbars.bars = places;
    s.save_settings();
}

/// Where the dragged bar would land, as a shape to show.
fn preview(window: Rect, hits: &[BarHit], dest: &Dest) -> Rect {
    match dest {
        Dest::Float(pos) => {
            Rect::from_min_size(window.min + vec2(pos[0], pos[1]), vec2(200.0, 44.0))
        }
        Dest::Dock { edge, row, before } => {
            let upright = matches!(edge, Edge::Left | Edge::Right);
            let row_hits = || hits.iter().filter(|h| h.edge == *edge && h.row == *row);
            if let Some(h) = before
                .as_ref()
                .and_then(|b| row_hits().find(|h| &h.id == b))
            {
                return if upright {
                    Rect::from_min_size(h.rect.min - vec2(0.0, 3.0), vec2(h.rect.width(), 5.0))
                } else {
                    Rect::from_min_size(h.rect.min - vec2(3.0, 0.0), vec2(5.0, h.rect.height()))
                };
            }
            if let Some(end) = row_hits().map(|h| h.rect).reduce(Rect::union) {
                return if upright {
                    Rect::from_min_size(end.left_bottom(), vec2(end.width(), 24.0))
                } else {
                    Rect::from_min_size(end.right_top(), vec2(60.0, end.height()))
                };
            }
            let thick = 28.0;
            match edge {
                Edge::Left => window.with_max_x(window.left() + thick),
                Edge::Right => window.with_min_x(window.right() - thick),
                Edge::Bottom => window.with_min_y(window.bottom() - thick),
                _ => {
                    let y = hits
                        .iter()
                        .filter(|h| h.edge == Edge::Top)
                        .fold(window.top(), |y, h| y.max(h.rect.bottom()));
                    Rect::from_min_size(pos2(window.left(), y), vec2(window.width(), thick))
                }
            }
        }
    }
}

/// Moves a toolbar drag on; drops it when the button is let go.
fn drag(ctx: &egui::Context, s: &mut AppState) {
    let Some(mut d) = s.dock.drag.take() else {
        return;
    };
    let Moving::Toolbar(id) = d.moving.clone() else {
        s.dock.drag = Some(d);
        return;
    };
    let (at, down, screen) = ctx.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.viewport_rect(),
        )
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return;
    }
    let at = d.staged.or(at);
    let down = down || d.staged.is_some();
    let Some(at) = at else {
        if down {
            s.dock.drag = Some(d);
        }
        return;
    };
    d.live |= at.distance(d.from) >= s.settings.chrome.drag_threshold;
    let window = s.dock.toolbars.window.unwrap_or(screen);
    let dest = docking::destination(at, window, &s.dock.toolbars.hits, &id);
    if down {
        if d.live {
            let p = s.palette();
            let painter = ctx.layer_painter(egui::LayerId::new(
                Order::Tooltip,
                Id::unique("toolbar-guide"),
            ));
            painter.rect(
                preview(window, &s.dock.toolbars.hits, &dest),
                crate::theme::radii(ctx).sm,
                rgb(p.accent).gamma_multiply(0.3),
                Stroke::new(stroke::THICK, rgb(p.accent)),
                egui::StrokeKind::Inside,
            );
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        ctx.request_repaint();
        s.dock.drag = Some(d);
    } else if d.live && screen.contains(at) {
        let mut places = s.settings.toolbars.places();
        docking::move_bar(&mut places, &id, &dest);
        s.settings.toolbars.bars = places;
        s.save_settings();
    }
}

/// The Preferences section for toolbars.
pub fn preferences(ui: &mut egui::Ui, t: &mut ToolbarSettings) {
    t.bars = t.places();
    egui::Grid::new("toolbar-sizes")
        .num_columns(2)
        .spacing([space::L, 4.0])
        .show(ui, |ui| {
            ui.label("Toolbar icon size");
            ui.add(crate::numbers::slider(ui, &mut t.icon_size, 12.0..=32.0).step_by(1.0));
            ui.end_row();
            ui.label("Colour of disabled icons");
            ui.add(crate::numbers::slider(ui, &mut t.disabled_strength, 0.1..=1.0).step_by(0.05));
            ui.end_row();
        });
    ui.add_space(space::S);
    let all = t.all_bars();
    let mut swap = None;
    egui::Grid::new("toolbar-places")
        .num_columns(5)
        .striped(true)
        .spacing([space::XL, 3.0])
        .show(ui, |ui| {
            for h in ["Toolbar", "Shown", "Edge", "Row", "Order"] {
                ui.strong(h);
            }
            ui.end_row();
            let count = t.bars.len();
            for (i, p) in t.bars.iter_mut().enumerate() {
                ui.label(
                    all.iter()
                        .find(|b| b.id == p.id)
                        .map_or(p.id.as_str(), |b| b.title.as_str()),
                );
                crate::theme::switch(ui, &mut p.visible, "");
                egui::ComboBox::from_id_salt(("toolbar-edge", i))
                    .width(70.0)
                    .selected_text(format!("{:?}", p.edge))
                    .show_ui(ui, |ui| {
                        for e in [
                            Edge::Top,
                            Edge::Bottom,
                            Edge::Left,
                            Edge::Right,
                            Edge::Float,
                        ] {
                            ui.selectable_value(&mut p.edge, e, format!("{e:?}"));
                        }
                    });
                let mut row = p.row + 1;
                ui.add(crate::numbers::drag(ui, &mut row).range(1..=MOST_ROWS));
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
    ui.add_space(space::XS);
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
                    ..Place::default()
                },
                Place {
                    id: "gone".into(),
                    row: 0,
                    visible: true,
                    ..Place::default()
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
        crate::commands::dispatch(&mut s, Command::ToggleToolbar("mesh".into()));
        assert!(!s.settings.toolbars.shows("mesh"));
        crate::commands::dispatch(&mut s, Command::ResetToolbars);
        assert!(s.settings.toolbars.shows("mesh"));
    }

    #[test]
    fn bars_can_be_made_filled_and_removed() {
        let mut t = ToolbarSettings::default();
        assert_eq!(t.create("  "), None);
        let id = t.create("Mine").unwrap_or_default();
        assert!(t.shows(&id));
        let keys = vec![
            "autoscale".to_string(),
            SEPARATOR.to_string(),
            "script:a.rhai".to_string(),
            "no_such_command".to_string(),
        ];
        t.contents.insert(id.clone(), keys);
        let bar = t.all_bars().into_iter().find(|b| b.id == id);
        assert_eq!(bar.map(|b| b.tools.len()), Some(3));
        let text = serde_json::to_string(&t).unwrap_or_default();
        let back: ToolbarSettings = serde_json::from_str(&text).unwrap_or_default();
        assert_eq!(back, t);
        t.remove_custom(&id);
        t.remove_custom("standard");
        assert_eq!(t.places().len(), bars().len());
    }

    #[test]
    fn every_built_in_button_can_be_stored_and_found_again() {
        let t = ToolbarSettings::default();
        for bar in bars() {
            for key in t.keys_of(&bar.id) {
                let planned = key.starts_with("cmd:") && entry_of(&key).is_none();
                assert!(
                    key == SEPARATOR || planned || entry_of(&key).is_some(),
                    "{key}"
                );
            }
        }
    }

    #[test]
    fn a_bar_floats_and_docks_again() {
        let mut s = AppState::new(crate::settings::Settings::default(), None);
        let edge = |s: &AppState| {
            let places = s.settings.toolbars.places();
            places.iter().find(|p| p.id == "post").map(|p| p.edge)
        };
        toggle_float(&mut s, "post");
        assert_eq!(edge(&s), Some(Edge::Float));
        toggle_float(&mut s, "post");
        assert_eq!(edge(&s), Some(Edge::Top));
    }
}
