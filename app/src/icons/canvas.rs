//! A tiny vector canvas over the egui painter. Coordinates are on a 16 x 16
//! design grid and are snapped to physical pixels so edges stay sharp at any
//! UI scale.

use eframe::egui::{self, pos2, Color32, Painter, Pos2, Shape, Stroke};

pub type P = (f32, f32);

pub struct Canvas<'a> {
    pub painter: &'a Painter,
    pub min: Pos2,
    /// Points per design unit.
    pub unit: f32,
    pub ppp: f32,
    /// How much colour and strength is left (1 = enabled).
    pub strength: f32,
    pub ground: Color32,
}

impl Canvas<'_> {
    fn colour(&self, c: Color32) -> Color32 {
        if self.strength >= 1.0 {
            return c;
        }
        let k = self.strength.clamp(0.0, 1.0);
        let luma =
            (0.3 * f32::from(c.r()) + 0.59 * f32::from(c.g()) + 0.11 * f32::from(c.b())) as u8;
        // Keep some hue, then sink the result towards the background.
        c.lerp_to_gamma(Color32::from_gray(luma), 1.0 - k)
            .lerp_to_gamma(self.ground, (1.0 - k) * 0.55)
    }

    fn width_px(&self, w: f32) -> f32 {
        (w * self.unit * self.ppp).round().max(1.0)
    }

    /// A point on the pixel grid: on pixel centres for odd stroke widths, on
    /// pixel edges otherwise.
    fn at(&self, p: P, centre: bool) -> Pos2 {
        let snap = |v: f32| {
            let px = v * self.ppp;
            let px = if centre { px.floor() + 0.5 } else { px.round() };
            px / self.ppp
        };
        pos2(
            snap(self.min.x + p.0 * self.unit),
            snap(self.min.y + p.1 * self.unit),
        )
    }

    fn points(&self, pts: &[P], centre: bool) -> Vec<Pos2> {
        pts.iter().map(|&p| self.at(p, centre)).collect()
    }

    fn stroke(&self, c: Color32, w: f32) -> (Stroke, bool) {
        let px = self.width_px(w);
        (
            Stroke::new(px / self.ppp, self.colour(c)),
            px as i32 % 2 == 1,
        )
    }

    pub fn line(&self, pts: &[P], c: Color32, w: f32) {
        let (s, centre) = self.stroke(c, w);
        self.painter.add(Shape::line(self.points(pts, centre), s));
    }

    pub fn closed(&self, pts: &[P], c: Color32, w: f32) {
        let (s, centre) = self.stroke(c, w);
        self.painter
            .add(Shape::closed_line(self.points(pts, centre), s));
    }

    /// Fills a convex outline given clockwise or anticlockwise.
    pub fn fill(&self, pts: &[P], c: Color32) {
        self.painter.add(Shape::convex_polygon(
            self.points(pts, false),
            self.colour(c),
            Stroke::NONE,
        ));
    }

    /// A filled convex outline with an edge.
    pub fn poly(&self, pts: &[P], fill: Color32, edge: Color32) {
        let (s, centre) = self.stroke(edge, 1.0);
        self.painter.add(Shape::convex_polygon(
            self.points(pts, centre),
            self.colour(fill),
            s,
        ));
    }

    pub fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, fill: Color32) {
        self.fill(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], fill);
    }

    pub fn boxed(&self, x0: f32, y0: f32, x1: f32, y1: f32, fill: Color32, edge: Color32) {
        self.poly(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], fill, edge);
    }

    pub fn disc(&self, c: P, r: f32, fill: Color32) {
        let centre = self.min + egui::vec2(c.0 * self.unit, c.1 * self.unit);
        self.painter
            .circle_filled(centre, r * self.unit, self.colour(fill));
    }

    pub fn ring(&self, c: P, r: f32, col: Color32, w: f32) {
        let centre = self.min + egui::vec2(c.0 * self.unit, c.1 * self.unit);
        let (s, _) = self.stroke(col, w);
        self.painter.circle_stroke(centre, r * self.unit, s);
    }

    /// Points along a circle from `a0` to `a1` degrees (0 = east, clockwise on screen).
    pub fn arc_points(c: P, r: f32, a0: f32, a1: f32) -> Vec<P> {
        const N: usize = 20;
        (0..=N)
            .map(|i| {
                let a = (a0 + (a1 - a0) * i as f32 / N as f32).to_radians();
                (c.0 + r * a.cos(), c.1 + r * a.sin())
            })
            .collect()
    }

    pub fn arc(&self, c: P, r: f32, a0: f32, a1: f32, col: Color32, w: f32) {
        // Snapping would make a curve ragged, so the points are used as they are.
        let pts = Self::arc_points(c, r, a0, a1)
            .iter()
            .map(|p| self.min + egui::vec2(p.0 * self.unit, p.1 * self.unit))
            .collect();
        let (s, _) = self.stroke(col, w);
        self.painter.add(Shape::line(pts, s));
    }

    /// A filled arrow head with its tip at `tip`, pointing away from `from`.
    pub fn head(&self, from: P, tip: P, c: Color32, size: f32) {
        let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
        let len = dx.hypot(dy).max(0.001);
        let (ux, uy) = (dx / len, dy / len);
        let base = (tip.0 - ux * size, tip.1 - uy * size);
        let half = size * 0.62;
        self.fill(
            &[
                tip,
                (base.0 - uy * half, base.1 + ux * half),
                (base.0 + uy * half, base.1 - ux * half),
            ],
            c,
        );
    }

    pub fn arrow(&self, from: P, tip: P, c: Color32, w: f32, size: f32) {
        let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
        let len = dx.hypot(dy).max(0.001);
        let stop = (tip.0 - dx / len * size * 0.7, tip.1 - dy / len * size * 0.7);
        self.line(&[from, stop], c, w);
        self.head(from, tip, c, size);
    }
}
