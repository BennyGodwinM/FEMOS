//! Contour colour maps.

/// A continuous colour map over 0..1.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ColorMap {
    /// Blue, cyan, green, yellow, red: the FEA classic.
    #[default]
    Rainbow,
    /// Dark purple to yellow, perceptually even (approximation of Viridis).
    Viridis,
    /// Smooth high-contrast rainbow (approximation of Turbo).
    Turbo,
    /// Dark to light grey.
    Grey,
    /// Blue through light grey to red, for signed quantities.
    CoolWarm,
    /// Violet, blue, green, yellow to red in eight stops, close to the look of
    /// classic pre/post-processor contour plots.
    Femap,
}

impl ColorMap {
    /// Every map, for pickers.
    pub const ALL: [ColorMap; 6] = [
        ColorMap::Rainbow,
        ColorMap::Viridis,
        ColorMap::Turbo,
        ColorMap::Grey,
        ColorMap::CoolWarm,
        ColorMap::Femap,
    ];

    /// Evenly spaced colour stops.
    fn stops(self) -> &'static [[u8; 3]] {
        match self {
            ColorMap::Rainbow => &[
                [0, 0, 255],
                [0, 255, 255],
                [0, 255, 0],
                [255, 255, 0],
                [255, 0, 0],
            ],
            ColorMap::Viridis => &[
                [68, 1, 84],
                [59, 82, 139],
                [33, 145, 140],
                [94, 201, 98],
                [253, 231, 37],
            ],
            ColorMap::Turbo => &[
                [48, 18, 59],
                [70, 107, 227],
                [40, 187, 236],
                [50, 241, 151],
                [164, 252, 60],
                [238, 207, 58],
                [251, 126, 33],
                [208, 47, 5],
                [122, 4, 3],
            ],
            ColorMap::Grey => &[[40, 40, 40], [230, 230, 230]],
            ColorMap::CoolWarm => &[[59, 76, 192], [221, 221, 221], [180, 4, 38]],
            ColorMap::Femap => &[
                [112, 0, 160],
                [20, 40, 224],
                [0, 150, 240],
                [0, 196, 140],
                [60, 200, 40],
                [236, 232, 0],
                [255, 140, 0],
                [224, 16, 16],
            ],
        }
    }

    /// Colour at `t`, clamped to 0..1.
    pub fn color(self, t: f32) -> [u8; 4] {
        let stops = self.stops();
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        let x = t * (stops.len() - 1) as f32;
        let i = (x as usize).min(stops.len() - 2);
        let f = x - i as f32;
        let mix = |c: usize| {
            let (a, b) = (f32::from(stops[i][c]), f32::from(stops[i + 1][c]));
            (a + (b - a) * f).round() as u8
        };
        [mix(0), mix(1), mix(2), 255]
    }
}

/// A colour map plus how it is applied.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ColorScale {
    /// The map.
    pub map: ColorMap,
    /// Run the map backwards.
    pub reversed: bool,
    /// Colour for vertices whose scalar is NaN while a contour is shown.
    pub no_data: [u8; 4],
}

impl Default for ColorScale {
    fn default() -> Self {
        ColorScale {
            map: ColorMap::default(),
            reversed: false,
            no_data: [128, 128, 128, 255],
        }
    }
}

impl ColorScale {
    /// Colour at `t` in 0..1; NaN gives [`ColorScale::no_data`].
    pub fn color(&self, t: f32) -> [u8; 4] {
        if t.is_nan() {
            return self.no_data;
        }
        let t = t.clamp(0.0, 1.0);
        self.map.color(if self.reversed { 1.0 - t } else { t })
    }

    /// A 1D texture of `width` texels, meant for nearest sampling at the
    /// vertex scalar. With `levels` set the map is cut into that many equal
    /// bands whose first and last take the map's end colours; give a `width`
    /// that is a multiple of the level count for exactly equal bands.
    pub fn texture(&self, levels: Option<u32>, width: usize) -> Vec<[u8; 4]> {
        (0..width)
            .map(|i| {
                let t = match levels {
                    Some(n) => {
                        let n = u64::from(n.max(1));
                        // Band of the texel centre, in integers to stay exact.
                        let band = ((2 * i as u64 + 1) * n / (2 * width as u64)).min(n - 1);
                        if n == 1 {
                            0.5
                        } else {
                            band as f32 / (n - 1) as f32
                        }
                    }
                    None if width > 1 => i as f32 / (width - 1) as f32,
                    None => 0.5,
                };
                self.color(t)
            })
            .collect()
    }
}
