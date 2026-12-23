//! Every visual token, in one place: colour scales, radii, spacing, stroke
//! widths, type sizes, shadows and the data colours of the model. The values
//! follow Nuxt UI's design system; `docs/DESIGN.md` records where each one
//! comes from.

use eframe::egui::{Color32, Shadow};
use serde::{Deserialize, Serialize};

/// One colour as `[lightness, chroma, hue]` in OKLCH, as Tailwind writes it.
pub type Oklch = [f32; 3];

/// Steps 50, 100, 200 to 900 and 950.
pub type Scale = [Oklch; 11];

pub const S50: usize = 0;
pub const S100: usize = 1;
pub const S200: usize = 2;
pub const S300: usize = 3;
pub const S400: usize = 4;
pub const S500: usize = 5;
pub const S600: usize = 6;
pub const S700: usize = 7;
pub const S800: usize = 8;
pub const S900: usize = 9;
pub const S950: usize = 10;

/// Tailwind's default palette, which Nuxt UI takes its colours from.
#[rustfmt::skip]
mod tw {
    use super::Scale;
    pub const SLATE: Scale = [[0.984, 0.003, 247.858], [0.968, 0.007, 247.896], [0.929, 0.013, 255.508], [0.869, 0.022, 252.894], [0.704, 0.04, 256.788], [0.554, 0.046, 257.417], [0.446, 0.043, 257.281], [0.372, 0.044, 257.287], [0.279, 0.041, 260.031], [0.208, 0.042, 265.755], [0.129, 0.042, 264.695]];
    pub const GRAY: Scale = [[0.985, 0.002, 247.839], [0.967, 0.003, 264.542], [0.928, 0.006, 264.531], [0.872, 0.01, 258.338], [0.707, 0.022, 261.325], [0.551, 0.027, 264.364], [0.446, 0.03, 256.802], [0.373, 0.034, 259.733], [0.278, 0.033, 256.848], [0.21, 0.034, 264.665], [0.13, 0.028, 261.692]];
    pub const ZINC: Scale = [[0.985, 0.0, 0.0], [0.967, 0.001, 286.375], [0.92, 0.004, 286.32], [0.871, 0.006, 286.286], [0.705, 0.015, 286.067], [0.552, 0.016, 285.938], [0.442, 0.017, 285.786], [0.37, 0.013, 285.805], [0.274, 0.006, 286.033], [0.21, 0.006, 285.885], [0.141, 0.005, 285.823]];
    pub const NEUTRAL: Scale = [[0.985, 0.0, 0.0], [0.97, 0.0, 0.0], [0.922, 0.0, 0.0], [0.87, 0.0, 0.0], [0.708, 0.0, 0.0], [0.556, 0.0, 0.0], [0.439, 0.0, 0.0], [0.371, 0.0, 0.0], [0.269, 0.0, 0.0], [0.205, 0.0, 0.0], [0.145, 0.0, 0.0]];
    pub const STONE: Scale = [[0.985, 0.001, 106.423], [0.97, 0.001, 106.424], [0.923, 0.003, 48.717], [0.869, 0.005, 56.366], [0.709, 0.01, 56.259], [0.553, 0.013, 58.071], [0.444, 0.011, 73.639], [0.374, 0.01, 67.558], [0.268, 0.007, 34.298], [0.216, 0.006, 56.043], [0.147, 0.004, 49.25]];
    pub const RED: Scale = [[0.971, 0.013, 17.38], [0.936, 0.032, 17.717], [0.885, 0.062, 18.334], [0.808, 0.114, 19.571], [0.704, 0.191, 22.216], [0.637, 0.237, 25.331], [0.577, 0.245, 27.325], [0.505, 0.213, 27.518], [0.444, 0.177, 26.899], [0.396, 0.141, 25.723], [0.258, 0.092, 26.042]];
    pub const ORANGE: Scale = [[0.98, 0.016, 73.684], [0.954, 0.038, 75.164], [0.901, 0.076, 70.697], [0.837, 0.128, 66.29], [0.75, 0.183, 55.934], [0.705, 0.213, 47.604], [0.646, 0.222, 41.116], [0.553, 0.195, 38.402], [0.47, 0.157, 37.304], [0.408, 0.123, 38.172], [0.266, 0.079, 36.259]];
    pub const AMBER: Scale = [[0.987, 0.022, 95.277], [0.962, 0.059, 95.617], [0.924, 0.12, 95.746], [0.879, 0.169, 91.605], [0.828, 0.189, 84.429], [0.769, 0.188, 70.08], [0.666, 0.179, 58.318], [0.555, 0.163, 48.998], [0.473, 0.137, 46.201], [0.414, 0.112, 45.904], [0.279, 0.077, 45.635]];
    pub const YELLOW: Scale = [[0.987, 0.026, 102.212], [0.973, 0.071, 103.193], [0.945, 0.129, 101.54], [0.905, 0.182, 98.111], [0.852, 0.199, 91.936], [0.795, 0.184, 86.047], [0.681, 0.162, 75.834], [0.554, 0.135, 66.442], [0.476, 0.114, 61.907], [0.421, 0.095, 57.708], [0.286, 0.066, 53.813]];
    pub const GREEN: Scale = [[0.982, 0.018, 155.826], [0.962, 0.044, 156.743], [0.925, 0.084, 155.995], [0.871, 0.15, 154.449], [0.792, 0.209, 151.711], [0.723, 0.219, 149.579], [0.627, 0.194, 149.214], [0.527, 0.154, 150.069], [0.448, 0.119, 151.328], [0.393, 0.095, 152.535], [0.266, 0.065, 152.934]];
    pub const EMERALD: Scale = [[0.979, 0.021, 166.113], [0.95, 0.052, 163.051], [0.905, 0.093, 164.15], [0.845, 0.143, 164.978], [0.765, 0.177, 163.223], [0.696, 0.17, 162.48], [0.596, 0.145, 163.225], [0.508, 0.118, 165.612], [0.432, 0.095, 166.913], [0.378, 0.077, 168.94], [0.262, 0.051, 172.552]];
    pub const TEAL: Scale = [[0.984, 0.014, 180.72], [0.953, 0.051, 180.801], [0.91, 0.096, 180.426], [0.855, 0.138, 181.071], [0.777, 0.152, 181.912], [0.704, 0.14, 182.503], [0.6, 0.118, 184.704], [0.511, 0.096, 186.391], [0.437, 0.078, 188.216], [0.386, 0.063, 188.416], [0.277, 0.046, 192.524]];
    pub const CYAN: Scale = [[0.984, 0.019, 200.873], [0.956, 0.045, 203.388], [0.917, 0.08, 205.041], [0.865, 0.127, 207.078], [0.789, 0.154, 211.53], [0.715, 0.143, 215.221], [0.609, 0.126, 221.723], [0.52, 0.105, 223.128], [0.45, 0.085, 224.283], [0.398, 0.07, 227.392], [0.302, 0.056, 229.695]];
    pub const SKY: Scale = [[0.977, 0.013, 236.62], [0.951, 0.026, 236.824], [0.901, 0.058, 230.902], [0.828, 0.111, 230.318], [0.746, 0.16, 232.661], [0.685, 0.169, 237.323], [0.588, 0.158, 241.966], [0.5, 0.134, 242.749], [0.443, 0.11, 240.79], [0.391, 0.09, 240.876], [0.293, 0.066, 243.157]];
    pub const BLUE: Scale = [[0.97, 0.014, 254.604], [0.932, 0.032, 255.585], [0.882, 0.059, 254.128], [0.809, 0.105, 251.813], [0.707, 0.165, 254.624], [0.623, 0.214, 259.815], [0.546, 0.245, 262.881], [0.488, 0.243, 264.376], [0.424, 0.199, 265.638], [0.379, 0.146, 265.522], [0.282, 0.091, 267.935]];
    pub const INDIGO: Scale = [[0.962, 0.018, 272.314], [0.93, 0.034, 272.788], [0.87, 0.065, 274.039], [0.785, 0.115, 274.713], [0.673, 0.182, 276.935], [0.585, 0.233, 277.117], [0.511, 0.262, 276.966], [0.457, 0.24, 277.023], [0.398, 0.195, 277.366], [0.359, 0.144, 278.697], [0.257, 0.09, 281.288]];
    pub const VIOLET: Scale = [[0.969, 0.016, 293.756], [0.943, 0.029, 294.588], [0.894, 0.057, 293.283], [0.811, 0.111, 293.571], [0.702, 0.183, 293.541], [0.606, 0.25, 292.717], [0.541, 0.281, 293.009], [0.491, 0.27, 292.581], [0.432, 0.232, 292.759], [0.38, 0.189, 293.745], [0.283, 0.141, 291.089]];
    pub const PURPLE: Scale = [[0.977, 0.014, 308.299], [0.946, 0.033, 307.174], [0.902, 0.063, 306.703], [0.827, 0.119, 306.383], [0.714, 0.203, 305.504], [0.627, 0.265, 303.9], [0.558, 0.288, 302.321], [0.496, 0.265, 301.924], [0.438, 0.218, 303.724], [0.381, 0.176, 304.987], [0.291, 0.149, 302.717]];
    pub const ROSE: Scale = [[0.969, 0.015, 12.422], [0.941, 0.03, 12.58], [0.892, 0.058, 10.001], [0.81, 0.117, 11.638], [0.712, 0.194, 13.428], [0.645, 0.246, 16.439], [0.586, 0.253, 17.585], [0.514, 0.222, 16.935], [0.455, 0.188, 13.697], [0.41, 0.159, 10.272], [0.271, 0.105, 12.094]];
}

/// The owner's blue, the accent the logo and icons are drawn around.
pub const BRAND: [u8; 3] = [76, 154, 255];

fn linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn gamma(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// OKLCH to 8-bit sRGB, out-of-gamut channels clipped.
pub fn srgb([l, c, h]: Oklch) -> [u8; 3] {
    let (sin, cos) = h.to_radians().sin_cos();
    let (a, b) = (c * cos, c * sin);
    let cube = |x: f32| x * x * x;
    let lc = cube(l + 0.396_337_78 * a + 0.215_803_76 * b);
    let m = cube(l - 0.105_561_346 * a - 0.063_854_17 * b);
    let s = cube(l - 0.089_484_18 * a - 1.291_485_5 * b);
    let rgb = [
        4.076_741_7 * lc - 3.307_711_6 * m + 0.230_969_93 * s,
        -1.268_438 * lc + 2.609_757_4 * m - 0.341_319_4 * s,
        -0.004_196_086 * lc - 0.703_418_6 * m + 1.707_614_7 * s,
    ];
    rgb.map(|v| (gamma(v.clamp(0.0, 1.0)) * 255.0).round().clamp(0.0, 255.0) as u8)
}

fn oklch(rgb: [u8; 3]) -> Oklch {
    let [r, g, b] = rgb.map(|v| linear(f32::from(v) / 255.0));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let light = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let bb = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    [
        light,
        a.hypot(bb),
        bb.atan2(a).to_degrees().rem_euclid(360.0),
    ]
}

/// A 50 to 950 scale around the owner's blue: step 400 is exactly it, the
/// others keep the spacing of Tailwind's blue.
fn brand_scale() -> Scale {
    let anchor = oklch(BRAND);
    let base = tw::BLUE[S400];
    let weight = [0.1, 0.3, 0.6, 0.9, 1.0, 1.0, 1.0, 0.8, 0.6, 0.5, 0.3];
    let mut out = tw::BLUE;
    for (step, w) in out.iter_mut().zip(weight) {
        step[0] += (anchor[0] - base[0]) * w;
        step[1] *= anchor[1] / base[1];
        step[2] += anchor[2] - base[2];
    }
    out
}

macro_rules! choices {
    ($(#[$doc:meta])* $name:ident { $($(#[$attr:meta])* $variant:ident = $label:literal => $scale:expr,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
        pub enum $name {
            #[default]
            $($(#[$attr])* $variant,)*
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant,)*];
            pub fn label(self) -> &'static str {
                match self { $($name::$variant => $label,)* }
            }
            pub fn scale(self) -> Scale {
                match self { $($name::$variant => $scale,)* }
            }
        }
    };
}

choices! {
    /// The accent: the owner's blue, then Nuxt UI's palette choices.
    Primary {
        // The name in settings written before the product was renamed.
        #[serde(alias = "Stressfield")]
        Femos = "FEMOS blue" => brand_scale(),
        Green = "Green" => tw::GREEN,
        Blue = "Blue" => tw::BLUE,
        Violet = "Violet" => tw::VIOLET,
        Purple = "Purple" => tw::PURPLE,
        Indigo = "Indigo" => tw::INDIGO,
        Sky = "Sky" => tw::SKY,
        Cyan = "Cyan" => tw::CYAN,
        Teal = "Teal" => tw::TEAL,
        Emerald = "Emerald" => tw::EMERALD,
        Amber = "Amber" => tw::AMBER,
        Orange = "Orange" => tw::ORANGE,
        Rose = "Rose" => tw::ROSE,
    }
}

choices! {
    /// The greys everything but the accent is made of.
    #[allow(clippy::enum_variant_names)] // Tailwind's grey is called "neutral".
    Neutral {
        Slate = "Slate" => tw::SLATE,
        Gray = "Gray" => tw::GRAY,
        Zinc = "Zinc" => tw::ZINC,
        Neutral = "Neutral" => tw::NEUTRAL,
        Stone = "Stone" => tw::STONE,
    }
}

pub const SUCCESS: Scale = tw::GREEN;
pub const INFO: Scale = tw::BLUE;
pub const WARNING: Scale = tw::YELLOW;
pub const ERROR: Scale = tw::RED;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub enum Density {
    /// The rows of an engineering program.
    #[default]
    Compact,
    /// Nuxt UI's own control heights.
    Comfortable,
}

impl Density {
    pub const ALL: [Density; 2] = [Density::Compact, Density::Comfortable];
    pub fn label(self) -> &'static str {
        match self {
            Density::Compact => "Compact",
            Density::Comfortable => "Comfortable",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub enum FontChoice {
    /// Bundled with the program.
    #[default]
    PublicSans,
    Segoe,
    BuiltIn,
}

impl FontChoice {
    pub const ALL: [FontChoice; 3] = [
        FontChoice::PublicSans,
        FontChoice::Segoe,
        FontChoice::BuiltIn,
    ];
    pub fn label(self) -> &'static str {
        match self {
            FontChoice::PublicSans => "Public Sans",
            FontChoice::Segoe => "Segoe UI (system)",
            FontChoice::BuiltIn => "Built-in",
        }
    }
}

/// The base radius choices, in rem, as Nuxt UI offers them.
pub const RADII: [f32; 5] = [0.0, 0.125, 0.25, 0.375, 0.5];

/// How the program looks, apart from the colours one by one.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// Dark or light as Windows is set, instead of the chosen theme.
    pub follow_system: bool,
    pub primary: Primary,
    pub neutral: Neutral,
    /// The base radius in rem; every other radius is derived from it.
    pub radius: f32,
    pub density: Density,
    pub font: FontChoice,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            follow_system: false,
            primary: Primary::default(),
            neutral: Neutral::default(),
            radius: 0.25,
            density: Density::default(),
            font: FontChoice::default(),
        }
    }
}

impl Appearance {
    pub fn sanitise(&mut self) {
        self.radius = if self.radius.is_finite() {
            self.radius.clamp(0.0, 0.5)
        } else {
            0.25
        };
    }
}

/// Nuxt UI's radius steps, in points.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Radii {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
}

impl Radii {
    pub fn of(rem: f32) -> Radii {
        let base = rem * 16.0;
        Radii {
            xs: base * 0.5,
            sm: base,
            md: base * 1.5,
            lg: base * 2.0,
            xl: base * 3.0,
        }
    }
}

/// The spacing scale, in points.
/// The radius of an edge that is meant to be square.
pub const SQUARE: f32 = 0.0;

pub mod space {
    pub const HAIR: f32 = 1.0;
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const S: f32 = 6.0;
    pub const M: f32 = 8.0;
    pub const L: f32 = 12.0;
    pub const XL: f32 = 16.0;
}

/// Line widths, in points.
pub mod stroke {
    /// Borders and grid lines.
    pub const THIN: f32 = 1.0;
    /// Ticks, focus rings and plotted lines.
    pub const MEDIUM: f32 = 1.5;
    /// Indicators under an active tab, drop guides.
    pub const THICK: f32 = 2.0;
    /// The soft halo round a focused control.
    pub const HALO: f32 = 3.0;
}

/// Type sizes as steps from the chosen font size (Nuxt UI: xs, sm, base).
pub mod type_scale {
    pub const XS: f32 = -1.5;
    pub const MONO: f32 = -0.5;
    pub const TITLE: f32 = 3.5;
}

/// Name of the family headings and titles are set in.
pub const SEMIBOLD: &str = "semibold";
/// Name of the family of buttons, badges and keys (Nuxt UI: `font-medium`).
pub const MEDIUM: &str = "medium";
/// Name of the family of the program's own name.
pub const BOLD: &str = "bold";

/// How strongly a soft fill tints what is under it (Nuxt UI: `/10`, `/15`).
pub const SOFT: f32 = 0.12;
/// The same for a selected row, which has to stand out on black.
pub const SELECTED_DARK: f32 = 0.24;
pub const SELECTED_LIGHT: f32 = 0.15;

/// `shadow-lg`, for popups, modals and floating panes.
pub fn shadow(dark: bool) -> Shadow {
    Shadow {
        offset: [0, 8],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 150 } else { 30 }),
    }
}

/// What a modal dialog dims the window with.
pub fn backdrop(dark: bool, neutral: Color32) -> Color32 {
    if dark {
        Color32::from_black_alpha(170)
    } else {
        neutral.gamma_multiply(0.75)
    }
}

/// The soft shade under a pane being dragged or flown out.
pub fn scrim() -> Color32 {
    Color32::from_black_alpha(80)
}

/// WCAG relative luminance.
pub fn luminance(c: [u8; 3]) -> f32 {
    let [r, g, b] = c.map(|v| linear(f32::from(v) / 255.0));
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast ratio, 1 to 21.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The first step from `from`, going darker (or lighter on a dark ground),
/// that reads at AA against `ground`.
pub fn readable(scale: &Scale, from: usize, ground: [u8; 3]) -> [u8; 3] {
    let dark = luminance(ground) < 0.18;
    let mut i = from;
    loop {
        let c = srgb(scale[i]);
        let end = if dark { i == S50 } else { i == S950 };
        if end || contrast(c, ground) >= 4.5 {
            return c;
        }
        if dark {
            i -= 1;
        } else {
            i += 1;
        }
    }
}

/// `amount` of `over` laid on `under`.
pub fn mix(under: [u8; 3], over: [u8; 3], amount: f32) -> [u8; 3] {
    let mut out = under;
    for (o, v) in out.iter_mut().zip(over) {
        *o = (f32::from(*o) + (f32::from(v) - f32::from(*o)) * amount).round() as u8;
    }
    out
}

/// Colours that mean something in the model: entities, loads, constraints,
/// plotted series. They are data, not decoration, so no theme choice moves them.
pub mod data {
    type C = [u8; 3];

    pub const GREY: C = [128, 128, 128];

    /// Criteria plot, principal stress sense and freebody arrows.
    pub const PASS: C = [86, 160, 96];
    pub const FAIL: C = [224, 62, 62];
    pub const TENSION: C = [255, 92, 92];
    pub const COMPRESSION: C = [76, 154, 255];
    pub const FREEBODY_FORCE: C = [255, 176, 40];
    pub const FREEBODY_MOMENT: C = [200, 110, 230];

    /// Graphics window ground, top and bottom (FEMAP's shading).
    pub const DARK_TOP: C = [24, 50, 102];
    pub const DARK_BOTTOM: C = [0, 0, 0];
    pub const LIGHT_TOP: C = [176, 198, 236];
    pub const LIGHT_BOTTOM: C = [250, 251, 254];

    /// Entities on a dark ground.
    pub mod dark {
        use super::C;
        pub const NODE: C = [230, 232, 236];
        pub const LINE_ELEMENT: C = [255, 196, 66];
        pub const SHELL_ELEMENT: C = [86, 156, 214];
        pub const SOLID_ELEMENT: C = [120, 180, 140];
        pub const CONNECTION: C = [214, 112, 214];
        pub const MASS: C = [240, 130, 80];
        pub const LOAD: C = [255, 92, 92];
        pub const CONSTRAINT: C = [80, 200, 220];
        pub const EDGE: C = [8, 14, 24];
        pub const HIGHLIGHT: C = [255, 222, 40];
        pub const LABEL: C = [236, 238, 242];
        pub const UNDEFORMED: C = [80, 88, 104];
        pub const ELEMENT_LABEL: C = [255, 232, 140];
        pub const LABEL_HALO: C = [0, 0, 0];
        pub const POINT: C = [255, 214, 90];
        pub const CURVE: C = [240, 170, 60];
        pub const SURFACE: C = [70, 160, 190];
        pub const SOLID: C = [120, 165, 200];
    }

    /// Entities on a light ground.
    pub mod light {
        use super::C;
        pub const NODE: C = [40, 46, 58];
        pub const LINE_ELEMENT: C = [176, 116, 0];
        pub const SHELL_ELEMENT: C = [104, 168, 224];
        pub const SOLID_ELEMENT: C = [124, 188, 146];
        pub const CONNECTION: C = [168, 52, 168];
        pub const MASS: C = [206, 92, 40];
        pub const LOAD: C = [206, 34, 44];
        pub const CONSTRAINT: C = [0, 128, 156];
        pub const EDGE: C = [28, 36, 52];
        pub const HIGHLIGHT: C = [255, 122, 0];
        pub const LABEL: C = [20, 24, 32];
        pub const UNDEFORMED: C = [150, 158, 172];
        pub const ELEMENT_LABEL: C = [10, 34, 96];
        pub const LABEL_HALO: C = [255, 255, 255];
        pub const POINT: C = [150, 80, 0];
        pub const CURVE: C = [186, 94, 0];
        pub const SURFACE: C = [60, 140, 180];
        pub const SOLID: C = [125, 170, 210];
    }

    /// Colour-by-property and colour-by-material.
    pub const CATEGORIES: [C; 8] = [
        [86, 156, 214],
        [220, 160, 70],
        [110, 190, 120],
        [200, 100, 110],
        [160, 130, 210],
        [80, 190, 190],
        [190, 190, 90],
        [210, 130, 180],
    ];
    pub const SINGLE: C = [150, 165, 185];
    pub const AXES: [C; 3] = [[230, 70, 70], [60, 190, 90], [76, 140, 255]];
    pub const MOMENT: C = [255, 170, 40];
    pub const PRESSURE: C = [205, 90, 240];
    pub const GRAVITY: C = [90, 190, 235];
    pub const INTERP: C = [60, 200, 100];
    /// Contour extreme markers.
    pub const MAXIMUM: C = [255, 72, 72];
    pub const MINIMUM: C = [70, 140, 255];
    /// Lines of a chart.
    pub const SERIES: [C; 6] = [
        [52, 120, 246],
        [230, 126, 34],
        [39, 174, 96],
        [192, 57, 43],
        [142, 68, 173],
        [22, 160, 160],
    ];
    /// The shade a new CAD shape or colour entry starts with.
    pub const NEW_SHAPE: C = [220, 90, 60];
    pub const NEW_PALETTE_ENTRY: C = [160, 160, 160];
}

/// Inks inside the icon pictures, the same in every theme.
pub mod art {
    use eframe::egui::Color32;
    pub const SHADE: Color32 = Color32::BLACK;
    pub const PAPER: Color32 = Color32::WHITE;
    pub const LABEL_PAPER: Color32 = Color32::from_gray(235);
}
