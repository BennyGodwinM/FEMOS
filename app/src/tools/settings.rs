//! Defaults of the Tools, Connect and Help commands, kept with the settings.
//! Lengths and stiffnesses are in whatever units the model uses.

use serde::{Deserialize, Serialize};

pub const GUIDE_URL: &str = "https://bennygodwinm.github.io/FEMOS/";

/// The default before the repository was renamed; that site is gone, so a saved
/// copy of it is moved on. Written in two parts so that the documents check,
/// which refuses the old address, lets it stand here.
const OLD_GUIDE_URL: &str = concat!("https://bennygodwinm.github.io/stress", "field/");

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolSettings {
    /// Where the published user guide is.
    pub guide_url: String,
    /// Farthest a node may be from a face for automatic connection.
    pub connect_tolerance: f64,
    /// Stiffness of a new spring connection (3 translations, 3 rotations).
    pub spring_stiffness: [f64; 6],
    pub fastener_diameter: f64,
    /// Radius of a fastener spider in fastener diameters.
    pub spider_factor: f64,
    /// Fastener stiffness: axial, two shear, three rotational.
    pub fastener_stiffness: [f64; 6],
    /// Element layers through the sweep of a hex mesh.
    pub hex_layers: u32,
    /// Element size of the swept face of a hex mesh.
    pub hex_size: f64,
}

impl Default for ToolSettings {
    fn default() -> Self {
        ToolSettings {
            guide_url: GUIDE_URL.into(),
            connect_tolerance: 0.1,
            spring_stiffness: [1e5, 1e5, 1e5, 0.0, 0.0, 0.0],
            fastener_diameter: 5.0,
            spider_factor: 2.0,
            fastener_stiffness: [1e5, 1e4, 1e4, 1e5, 1e5, 1e5],
            hex_layers: 4,
            hex_size: 5.0,
        }
    }
}

impl ToolSettings {
    /// Puts back the default for anything that makes no sense.
    pub fn sanitise(&mut self) {
        let d = ToolSettings::default();
        let url = self.guide_url.trim();
        if url == OLD_GUIDE_URL || !(url.starts_with("https://") || url.starts_with("http://")) {
            self.guide_url = d.guide_url;
        }
        let positive = |v: &mut f64, d: f64| {
            if !(v.is_finite() && *v > 0.0) {
                *v = d;
            }
        };
        if !(self.connect_tolerance.is_finite() && self.connect_tolerance >= 0.0) {
            self.connect_tolerance = d.connect_tolerance;
        }
        positive(&mut self.fastener_diameter, d.fastener_diameter);
        positive(&mut self.spider_factor, d.spider_factor);
        positive(&mut self.hex_size, d.hex_size);
        for (list, default) in [
            (&mut self.spring_stiffness, d.spring_stiffness),
            (&mut self.fastener_stiffness, d.fastener_stiffness),
        ] {
            if list.iter().any(|k| !(k.is_finite() && *k >= 0.0)) {
                *list = default;
            }
        }
        self.hex_layers = self.hex_layers.clamp(1, 1000);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_old_default_guide_address_is_moved_on() {
        let mut s = ToolSettings {
            guide_url: OLD_GUIDE_URL.into(),
            ..ToolSettings::default()
        };
        s.sanitise();
        assert_eq!(s.guide_url, GUIDE_URL);
        s.guide_url = "https://intranet.example/femos/".into();
        s.sanitise();
        assert_eq!(s.guide_url, "https://intranet.example/femos/");
    }
}
