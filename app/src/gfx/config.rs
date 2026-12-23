//! Every choice the graphics window makes, stored in `settings.graphics.view`.
//! All fields have serde defaults, so older settings files load unchanged.

use crate::settings::Graphics;
use crate::theme::ThemeChoice;
use serde::{Deserialize, Serialize};
use sf_scene::{ColorMap, StandardView};

/// Declares a unit enum with a label and a `--show` / settings key per variant.
macro_rules! choice {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $key:literal, $label:literal;)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
        pub enum $name {
            #[default]
            $($variant,)*
        }

        #[allow(dead_code)] // Not every choice has a `--show` key.
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant,)*];
            pub fn label(self) -> &'static str {
                match self { $($name::$variant => $label,)* }
            }
            pub fn key(self) -> &'static str {
                match self { $($name::$variant => $key,)* }
            }
            pub fn from_key(s: &str) -> Option<$name> {
                $name::ALL.iter().copied().find(|v| v.key() == s)
            }
        }
    };
}

choice!(DisplayMode {
    ShadedEdges = "shaded-edges", "Shaded with edges";
    Shaded = "shaded", "Shaded";
    Wireframe = "wire", "Wireframe";
    HiddenLine = "hidden", "Hidden line";
});

choice!(ColorBy {
    Type = "type", "Element type";
    Property = "property", "Property";
    Material = "material", "Material";
    Group = "group", "Group";
    Id = "id", "Element id";
    Single = "single", "One colour";
});

choice!(SelectMode {
    Element = "element", "Elements";
    Node = "node", "Nodes";
    Point = "point", "Points";
    Solid = "solid", "Solids";
    Curve = "curve", "Curves";
    Surface = "surface", "Surfaces";
});

choice!(
    /// Which load and constraint sets have symbols.
    SymbolSets {
        Active = "active", "Active set only";
        All = "all", "Every set";
    }
);

choice!(View {
    Isometric = "iso", "Isometric";
    Top = "top", "Top (XY)";
    Bottom = "bottom", "Bottom";
    Front = "front", "Front (XZ)";
    Back = "back", "Back";
    Right = "right", "Right (YZ)";
    Left = "left", "Left";
    Dimetric = "dimetric", "Dimetric";
    Trimetric = "trimetric", "Trimetric";
});

impl View {
    pub fn standard(self) -> StandardView {
        match self {
            View::Isometric => StandardView::Isometric,
            View::Top => StandardView::Top,
            View::Bottom => StandardView::Bottom,
            View::Front => StandardView::Front,
            View::Back => StandardView::Back,
            View::Right => StandardView::Right,
            View::Left => StandardView::Left,
            View::Dimetric => StandardView::Dimetric,
            View::Trimetric => StandardView::Trimetric,
        }
    }
}

choice!(
    /// How elemental values become corner values (with "average" on).
    ConversionChoice {
        Average = "average", "Average";
        Max = "max", "Maximum";
        Min = "min", "Minimum";
    }
);

impl ConversionChoice {
    pub fn conversion(self) -> sf_scene::Conversion {
        match self {
            ConversionChoice::Average => sf_scene::Conversion::Average,
            ConversionChoice::Max => sf_scene::Conversion::Max,
            ConversionChoice::Min => sf_scene::Conversion::Min,
        }
    }
}

choice!(SplitChoice {
    Breaks = "breaks", "Property, thickness and normal breaks";
    None = "none", "Nothing";
    Property = "property", "Property boundaries";
    Material = "material", "Material boundaries";
});

impl SplitChoice {
    pub fn split(self) -> sf_scene::Split {
        match self {
            SplitChoice::None => sf_scene::Split::None,
            SplitChoice::Property => sf_scene::Split::Property,
            SplitChoice::Material => sf_scene::Split::Material,
            SplitChoice::Breaks => sf_scene::Split::Breaks,
        }
    }
}

choice!(MapChoice {
    Rainbow = "rainbow", "Rainbow";
    Femap = "femap", "FEMAP-like";
    Viridis = "viridis", "Viridis";
    Turbo = "turbo", "Turbo";
    Grey = "grey", "Grey";
    CoolWarm = "coolwarm", "Cool to warm";
});

impl MapChoice {
    pub fn map(self) -> ColorMap {
        match self {
            MapChoice::Rainbow => ColorMap::Rainbow,
            MapChoice::Femap => ColorMap::Femap,
            MapChoice::Viridis => ColorMap::Viridis,
            MapChoice::Turbo => ColorMap::Turbo,
            MapChoice::Grey => ColorMap::Grey,
            MapChoice::CoolWarm => ColorMap::CoolWarm,
        }
    }
}

choice!(Button {
    None = "none", "Not bound";
    Left = "left", "Left";
    Middle = "middle", "Middle";
    Right = "right", "Right";
});

choice!(
    /// Things the view can show or leave out.
    ViewItem {
        Nodes = "nodes", "Nodes";
        Elements = "elements", "Elements";
        NodeLabels = "node-labels", "Node labels";
        ElementLabels = "element-labels", "Element labels";
        Loads = "loads", "Loads";
        Constraints = "constraints", "Constraints";
        CoordSystems = "coord-systems", "Coordinate systems";
        ViewAxes = "view-axes", "View axes";
        Legend = "legend", "Contour legend";
        Perspective = "perspective", "Perspective";
        Points = "points", "Geometry points";
        Curves = "curves", "Geometry curves";
        Surfaces = "surfaces", "Geometry surfaces";
    }
);

impl ViewItem {
    pub fn flag(self, v: &mut ViewConfig) -> &mut bool {
        match self {
            ViewItem::Nodes => &mut v.show_nodes,
            ViewItem::Elements => &mut v.show_elements,
            ViewItem::NodeLabels => &mut v.show_node_labels,
            ViewItem::ElementLabels => &mut v.show_element_labels,
            ViewItem::Loads => &mut v.show_loads,
            ViewItem::Constraints => &mut v.show_constraints,
            ViewItem::CoordSystems => &mut v.show_coord_systems,
            ViewItem::ViewAxes => &mut v.show_view_axes,
            ViewItem::Legend => &mut v.show_legend,
            ViewItem::Perspective => &mut v.perspective,
            ViewItem::Points => &mut v.show_points,
            ViewItem::Curves => &mut v.show_curves,
            ViewItem::Surfaces => &mut v.show_surfaces,
        }
    }

    pub fn is_on(self, v: &ViewConfig) -> bool {
        match self {
            ViewItem::Nodes => v.show_nodes,
            ViewItem::Elements => v.show_elements,
            ViewItem::NodeLabels => v.show_node_labels,
            ViewItem::ElementLabels => v.show_element_labels,
            ViewItem::Loads => v.show_loads,
            ViewItem::Constraints => v.show_constraints,
            ViewItem::CoordSystems => v.show_coord_systems,
            ViewItem::ViewAxes => v.show_view_axes,
            ViewItem::Legend => v.show_legend,
            ViewItem::Perspective => v.perspective,
            ViewItem::Points => v.show_points,
            ViewItem::Curves => v.show_curves,
            ViewItem::Surfaces => v.show_surfaces,
        }
    }
}

/// A toolbar tool that takes over the left button until switched off.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseTool {
    Pan,
    Zoom,
    /// Zooms to the next box dragged, then switches itself off.
    ZoomWindow,
}

/// A mouse button with the modifier keys held.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Chord {
    pub button: Button,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Chord {
    pub const fn new(button: Button) -> Chord {
        Chord {
            button,
            shift: false,
            ctrl: false,
            alt: false,
        }
    }
    const fn shift(mut self) -> Chord {
        self.shift = true;
        self
    }
    const fn ctrl(mut self) -> Chord {
        self.ctrl = true;
        self
    }
    const fn alt(mut self) -> Chord {
        self.alt = true;
        self
    }
    pub fn text(self) -> String {
        if self.button == Button::None {
            return self.button.label().into();
        }
        let mods = [
            (self.ctrl, "Ctrl+"),
            (self.shift, "Shift+"),
            (self.alt, "Alt+"),
        ];
        let mut s: String = mods.iter().filter(|m| m.0).map(|m| m.1).collect();
        s.push_str(self.button.label());
        s.push_str(" drag");
        s
    }
}

/// What a drag does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Rotate,
    Pan,
    Zoom,
    Select,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Mouse {
    pub rotate: Chord,
    pub rotate_alt: Chord,
    pub pan: Chord,
    pub pan_alt: Chord,
    pub zoom: Chord,
    pub zoom_alt: Chord,
    /// Click picks, drag boxes; Ctrl with either adds or removes.
    pub select: Chord,
    pub wheel_reverse: bool,
}

impl Default for Mouse {
    fn default() -> Self {
        Mouse {
            rotate: Chord::new(Button::Middle),
            rotate_alt: Chord::new(Button::Left).alt(),
            pan: Chord::new(Button::Middle).shift(),
            pan_alt: Chord::new(Button::Right),
            zoom: Chord::new(Button::Middle).ctrl(),
            zoom_alt: Chord::new(Button::Right).shift(),
            select: Chord::new(Button::Left),
            wheel_reverse: false,
        }
    }
}

impl Mouse {
    pub fn slots(&mut self) -> [(&'static str, &mut Chord); 7] {
        [
            ("Rotate", &mut self.rotate),
            ("Rotate (second)", &mut self.rotate_alt),
            ("Pan", &mut self.pan),
            ("Pan (second)", &mut self.pan_alt),
            ("Zoom", &mut self.zoom),
            ("Zoom (second)", &mut self.zoom_alt),
            ("Pick / box select", &mut self.select),
        ]
    }

    /// What a drag or click with `pressed` does. Camera actions need the exact
    /// modifiers; selection also accepts an extra Ctrl (add or remove).
    pub fn action(&self, pressed: Chord) -> Option<Action> {
        if pressed.button == Button::None {
            return None;
        }
        let camera = [
            (self.rotate, Action::Rotate),
            (self.rotate_alt, Action::Rotate),
            (self.pan, Action::Pan),
            (self.pan_alt, Action::Pan),
            (self.zoom, Action::Zoom),
            (self.zoom_alt, Action::Zoom),
        ];
        if let Some((_, a)) = camera.iter().find(|(c, _)| *c == pressed) {
            return Some(*a);
        }
        let without_ctrl = Chord {
            ctrl: self.select.ctrl,
            ..pressed
        };
        (without_ctrl == self.select).then_some(Action::Select)
    }
}

/// Colours of one theme beyond the ones `Graphics` already had.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Extra {
    pub edge: [u8; 3],
    pub highlight: [u8; 3],
    pub label: [u8; 3],
    pub undeformed: [u8; 3],
    pub element_label: [u8; 3],
    /// Shadow under entity numbers, so they read on faces and background alike.
    pub label_halo: [u8; 3],
}

/// The colours the light theme uses in place of the dark-theme element colours.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Elements {
    pub node: [u8; 3],
    pub line_element: [u8; 3],
    pub shell_element: [u8; 3],
    pub solid_element: [u8; 3],
    pub connection: [u8; 3],
    pub mass: [u8; 3],
    pub load: [u8; 3],
    pub constraint: [u8; 3],
}

impl Default for Extra {
    fn default() -> Self {
        Extra {
            edge: [8, 14, 24],
            highlight: [255, 222, 40],
            label: [236, 238, 242],
            undeformed: [80, 88, 104],
            element_label: [255, 232, 140],
            label_halo: [0, 0, 0],
        }
    }
}

impl Default for Elements {
    fn default() -> Self {
        Elements {
            node: [40, 46, 58],
            line_element: [176, 116, 0],
            shell_element: [104, 168, 224],
            solid_element: [124, 188, 146],
            connection: [168, 52, 168],
            mass: [206, 92, 40],
            load: [206, 34, 44],
            constraint: [0, 128, 156],
        }
    }
}

/// The colours in force for one theme.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Colors {
    pub top: [u8; 3],
    pub bottom: [u8; 3],
    pub element: Elements,
    pub extra: Extra,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewConfig {
    pub display_mode: DisplayMode,
    pub color_by: ColorBy,
    /// Colours cycled through when colouring by property or material.
    pub palette: Vec<[u8; 3]>,
    pub single_color: [u8; 3],
    pub default_view: View,
    pub perspective: bool,
    pub fov_deg: f32,
    /// Radians per point dragged.
    pub rotate_speed: f32,
    /// Orbit the model centre rather than the screen centre.
    pub rotate_about_center: bool,
    /// Magnification per wheel notch.
    pub zoom_step: f32,
    /// Magnification per point of a zoom drag, as a power of e.
    pub drag_zoom_speed: f32,
    pub fit_margin: f32,
    /// Degrees per press in the Rotate window.
    pub rotate_step_deg: f32,

    pub show_elements: bool,
    pub show_nodes: bool,
    pub show_node_labels: bool,
    pub show_element_labels: bool,
    pub show_loads: bool,
    pub show_constraints: bool,
    pub show_coord_systems: bool,
    pub show_basic_triad: bool,
    pub show_view_axes: bool,
    pub show_legend: bool,
    pub show_title: bool,
    pub load_values: bool,
    pub constraint_labels: bool,
    pub symbol_sets: SymbolSets,
    /// Opacity of symbols and highlights where faces hide them; 0 hides them.
    pub hidden_opacity: f32,
    /// Symbol length as a fraction of the model diagonal.
    pub symbol_size: f32,
    pub scale_arrows: bool,
    pub arrow_head: f32,
    pub shrink: f32,
    pub free_edges_only: bool,

    pub edge_width: f32,
    pub line_width: f32,
    pub connector_width: f32,
    pub symbol_width: f32,
    pub highlight_width: f32,
    pub node_size: f32,
    pub selected_node_size: f32,
    pub mass_size: f32,
    /// How strongly selected faces are tinted with the highlight colour.
    pub highlight_fill: f32,

    pub ambient: f32,
    pub diffuse: f32,
    /// How much lighting darkens contour colours (0 = exactly the legend colour).
    pub contour_lighting: f32,

    pub contour_map: MapChoice,
    /// Number of colour bands; 0 for a continuous map.
    pub contour_levels: u32,
    pub contour_reversed: bool,
    pub contour_average: bool,
    pub contour_conversion: ConversionChoice,
    /// Boundaries averaging does not cross.
    pub contour_split: SplitChoice,
    /// Contour the corner values where the solver reports them.
    pub contour_corners: bool,
    /// Average shell components after turning them to a common direction.
    pub contour_common_axes: bool,
    pub no_data: [u8; 3],
    pub legend_width: f32,
    /// Legend bar height as a fraction of the window.
    pub legend_height: f32,
    /// Largest deflection drawn, as a fraction of the model diagonal.
    pub deform_fraction: f32,
    pub show_undeformed: bool,

    /// Labels are not drawn when more than this many would be on screen.
    pub label_limit: usize,
    pub labels_visible_only: bool,
    pub label_size: f32,
    /// Size of the view-axes triad in the corner.
    pub axes_size: f32,
    pub axis_colors: [[u8; 3]; 3],
    pub moment_color: [u8; 3],
    pub pressure_color: [u8; 3],
    pub gravity_color: [u8; 3],
    pub interp_color: [u8; 3],

    pub show_points: bool,
    pub show_curves: bool,
    pub show_surfaces: bool,
    /// Colours and sizes of geometry.
    pub geometry: crate::geometry::settings::Look,

    pub select_mode: SelectMode,
    pub pick_tolerance: f32,
    /// Box selection takes elements it only touches.
    pub box_touching: bool,
    /// Box selection leaves out what faces hide.
    pub box_visible_only: bool,
    pub mouse: Mouse,

    pub dark: Extra,
    pub light: Extra,
    pub light_elements: Elements,
}

impl Default for ViewConfig {
    fn default() -> Self {
        ViewConfig {
            display_mode: DisplayMode::ShadedEdges,
            color_by: ColorBy::Type,
            palette: vec![
                [86, 156, 214],
                [220, 160, 70],
                [110, 190, 120],
                [200, 100, 110],
                [160, 130, 210],
                [80, 190, 190],
                [190, 190, 90],
                [210, 130, 180],
            ],
            single_color: [150, 165, 185],
            default_view: View::Isometric,
            perspective: false,
            fov_deg: 30.0,
            rotate_speed: 0.008,
            rotate_about_center: true,
            zoom_step: 1.15,
            drag_zoom_speed: 0.008,
            fit_margin: 1.08,
            rotate_step_deg: 15.0,
            show_elements: true,
            show_nodes: false,
            show_node_labels: false,
            show_element_labels: false,
            show_loads: true,
            show_constraints: true,
            show_coord_systems: true,
            show_basic_triad: false,
            show_view_axes: true,
            show_legend: true,
            show_title: true,
            load_values: false,
            constraint_labels: false,
            symbol_sets: SymbolSets::Active,
            hidden_opacity: 0.4,
            symbol_size: 0.05,
            scale_arrows: false,
            arrow_head: 0.25,
            shrink: 0.0,
            free_edges_only: false,
            edge_width: 1.0,
            line_width: 3.0,
            connector_width: 1.6,
            symbol_width: 1.4,
            highlight_width: 2.5,
            node_size: 5.0,
            selected_node_size: 11.0,
            mass_size: 10.0,
            highlight_fill: 0.65,
            ambient: 0.45,
            diffuse: 0.6,
            contour_lighting: 0.3,
            contour_map: MapChoice::Rainbow,
            contour_levels: 12,
            contour_reversed: false,
            contour_average: true,
            contour_conversion: ConversionChoice::Average,
            contour_split: SplitChoice::Breaks,
            contour_corners: false,
            contour_common_axes: true,
            no_data: [128, 128, 128],
            legend_width: 18.0,
            legend_height: 0.6,
            deform_fraction: 0.05,
            show_undeformed: true,
            label_limit: 1500,
            labels_visible_only: true,
            label_size: 11.0,
            axes_size: 34.0,
            axis_colors: [[230, 70, 70], [60, 190, 90], [76, 140, 255]],
            moment_color: [255, 170, 40],
            pressure_color: [205, 90, 240],
            gravity_color: [90, 190, 235],
            interp_color: [60, 200, 100],
            show_points: true,
            show_curves: true,
            show_surfaces: true,
            geometry: Default::default(),
            select_mode: SelectMode::Element,
            pick_tolerance: 8.0,
            box_touching: false,
            box_visible_only: false,
            mouse: Mouse::default(),
            dark: Extra::default(),
            light: Extra {
                edge: [28, 36, 52],
                highlight: [255, 122, 0],
                label: [20, 24, 32],
                undeformed: [150, 158, 172],
                element_label: [10, 34, 96],
                label_halo: [255, 255, 255],
            },
            light_elements: Elements::default(),
        }
    }
}

impl ViewConfig {
    /// Keeps a hand-edited file from breaking the view.
    pub fn sanitise(&mut self) {
        self.geometry.sanitise();
        let d = ViewConfig::default();
        let fix = |v: &mut f32, lo: f32, hi: f32, d: f32| {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { d }
        };
        fix(&mut self.fov_deg, 5.0, 120.0, d.fov_deg);
        fix(&mut self.rotate_speed, 0.0005, 0.1, d.rotate_speed);
        fix(&mut self.zoom_step, 1.01, 3.0, d.zoom_step);
        fix(&mut self.drag_zoom_speed, 0.0005, 0.1, d.drag_zoom_speed);
        fix(&mut self.fit_margin, 1.0, 2.0, d.fit_margin);
        fix(&mut self.rotate_step_deg, 1.0, 180.0, d.rotate_step_deg);
        fix(&mut self.hidden_opacity, 0.0, 1.0, d.hidden_opacity);
        fix(&mut self.symbol_size, 0.005, 0.5, d.symbol_size);
        fix(&mut self.arrow_head, 0.05, 0.6, d.arrow_head);
        fix(&mut self.shrink, 0.0, 0.9, d.shrink);
        for (v, default) in [
            (&mut self.edge_width, d.edge_width),
            (&mut self.line_width, d.line_width),
            (&mut self.connector_width, d.connector_width),
            (&mut self.symbol_width, d.symbol_width),
            (&mut self.highlight_width, d.highlight_width),
        ] {
            fix(v, 0.5, 12.0, default);
        }
        fix(&mut self.node_size, 1.0, 30.0, d.node_size);
        fix(
            &mut self.selected_node_size,
            1.0,
            40.0,
            d.selected_node_size,
        );
        fix(&mut self.mass_size, 1.0, 40.0, d.mass_size);
        fix(&mut self.highlight_fill, 0.0, 1.0, d.highlight_fill);
        fix(&mut self.ambient, 0.0, 1.0, d.ambient);
        fix(&mut self.diffuse, 0.0, 1.0, d.diffuse);
        fix(&mut self.contour_lighting, 0.0, 1.0, d.contour_lighting);
        fix(&mut self.legend_width, 6.0, 60.0, d.legend_width);
        fix(&mut self.legend_height, 0.2, 0.9, d.legend_height);
        fix(&mut self.deform_fraction, 0.0, 1.0, d.deform_fraction);
        fix(&mut self.label_size, 6.0, 30.0, d.label_size);
        fix(&mut self.axes_size, 10.0, 120.0, d.axes_size);
        fix(&mut self.pick_tolerance, 1.0, 50.0, d.pick_tolerance);
        self.contour_levels = self.contour_levels.min(64);
        self.label_limit = self.label_limit.min(100_000);
    }
}

pub fn colors(g: &Graphics, theme: ThemeChoice) -> Colors {
    match theme {
        ThemeChoice::Dark => Colors {
            top: g.dark_top,
            bottom: g.dark_bottom,
            element: Elements {
                node: g.node,
                line_element: g.line_element,
                shell_element: g.shell_element,
                solid_element: g.solid_element,
                connection: g.connection,
                mass: g.mass,
                load: g.load,
                constraint: g.constraint,
            },
            extra: g.view.dark,
        },
        ThemeChoice::Light => Colors {
            top: g.light_top,
            bottom: g.light_bottom,
            element: g.view.light_elements,
            extra: g.view.light,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bindings_resolve() {
        let m = Mouse::default();
        assert_eq!(m.action(Chord::new(Button::Middle)), Some(Action::Rotate));
        assert_eq!(
            m.action(Chord::new(Button::Middle).shift()),
            Some(Action::Pan)
        );
        assert_eq!(
            m.action(Chord::new(Button::Middle).ctrl()),
            Some(Action::Zoom)
        );
        assert_eq!(m.action(Chord::new(Button::Left)), Some(Action::Select));
        assert_eq!(
            m.action(Chord::new(Button::Left).ctrl()),
            Some(Action::Select)
        );
        assert_eq!(
            m.action(Chord::new(Button::Left).alt()),
            Some(Action::Rotate)
        );
        assert_eq!(m.action(Chord::new(Button::Left).shift()), None);
        assert_eq!(m.action(Chord::new(Button::None)), None);
    }

    #[test]
    fn bindings_round_trip_and_old_files_load() {
        let mut g = Graphics::default();
        g.view.mouse.rotate = Chord::new(Button::Right).alt();
        g.view.display_mode = DisplayMode::HiddenLine;
        let text = serde_json::to_string(&g).unwrap_or_default();
        assert_eq!(serde_json::from_str::<Graphics>(&text).ok(), Some(g));
        // A file written before `view` existed, and one with a partial view.
        let old: Option<Graphics> = serde_json::from_str(r#"{"node":[1,2,3]}"#).ok();
        assert!(old.is_some_and(|g| g.node == [1, 2, 3] && g.view == ViewConfig::default()));
        let part: Option<Graphics> =
            serde_json::from_str(r#"{"view":{"mouse":{"wheel_reverse":true}}}"#).ok();
        assert!(part.is_some_and(
            |g| g.view.mouse.wheel_reverse && g.view.mouse.pan == Mouse::default().pan
        ));
    }

    #[test]
    fn sanitise_repairs_nonsense() {
        let mut v = ViewConfig {
            zoom_step: f32::NAN,
            node_size: -4.0,
            ..ViewConfig::default()
        };
        v.sanitise();
        assert_eq!(
            (v.zoom_step, v.node_size),
            (ViewConfig::default().zoom_step, 1.0)
        );
    }
}
