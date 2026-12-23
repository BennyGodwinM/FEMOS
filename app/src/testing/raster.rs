//! A small software rasteriser for what egui tessellates, so the harness can
//! save pictures without a GPU. Paint callbacks (the 3D view) are skipped.

use eframe::egui::{self, epaint::Primitive, Color32, TextureId};
use std::collections::HashMap;

#[derive(Default)]
pub struct Textures(HashMap<TextureId, egui::ColorImage>);

impl Textures {
    pub fn apply(&mut self, delta: &egui::TexturesDelta) {
        for (id, deltas) in &delta.set {
            for d in deltas {
                let egui::ImageData::Color(image) = &d.image;
                match (d.pos, self.0.get_mut(id)) {
                    (Some([x, y]), Some(have)) => {
                        for row in 0..image.resolution()[1] {
                            for col in 0..image.resolution()[0] {
                                let at = (y + row) * have.resolution()[0] + x + col;
                                if let Some(p) = have.pixels_mut().get_mut(at) {
                                    *p = image.pixels()[row * image.resolution()[0] + col];
                                }
                            }
                        }
                    }
                    _ => {
                        self.0.insert(*id, image.as_ref().clone());
                    }
                }
            }
        }
    }

    pub fn render(
        &self,
        meshes: &[egui::ClippedPrimitive],
        [w, h]: [usize; 2],
        ppp: f32,
    ) -> Vec<u8> {
        let mut out = vec![0u8; w * h * 4];
        for p in out.chunks_mut(4) {
            p[3] = 255;
        }
        for m in meshes {
            let Primitive::Mesh(mesh) = &m.primitive else {
                continue;
            };
            let clip = m.clip_rect;
            let texture = self.0.get(&mesh.texture_id);
            for t in mesh.indices.as_chunks::<3>().0 {
                let v = [0, 1, 2].map(|k| mesh.vertices[t[k] as usize]);
                let p = v.map(|v| egui::pos2(v.pos.x * ppp, v.pos.y * ppp));
                let edge = |a: egui::Pos2, b: egui::Pos2, x: f32, y: f32| {
                    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
                };
                let area = edge(p[0], p[1], p[2].x, p[2].y);
                if area.abs() < 1e-6 {
                    continue;
                }
                let lo = |f: fn(&egui::Pos2) -> f32| p.iter().map(f).fold(f32::MAX, f32::min);
                let hi = |f: fn(&egui::Pos2) -> f32| p.iter().map(f).fold(f32::MIN, f32::max);
                let x0 = lo(|p| p.x).max(clip.min.x * ppp).max(0.0).floor() as usize;
                let y0 = lo(|p| p.y).max(clip.min.y * ppp).max(0.0).floor() as usize;
                let x1 = (hi(|p| p.x).min(clip.max.x * ppp).ceil().max(0.0) as usize).min(w);
                let y1 = (hi(|p| p.y).min(clip.max.y * ppp).ceil().max(0.0) as usize).min(h);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                        let b = [
                            edge(p[1], p[2], cx, cy) / area,
                            edge(p[2], p[0], cx, cy) / area,
                            edge(p[0], p[1], cx, cy) / area,
                        ];
                        if b.iter().any(|b| *b < -1e-4) {
                            continue;
                        }
                        let mix = |f: fn(&egui::epaint::Vertex) -> f32| {
                            b[0] * f(&v[0]) + b[1] * f(&v[1]) + b[2] * f(&v[2])
                        };
                        let texel = texture.map_or(Color32::WHITE, |t| {
                            let [tw, th] = t.resolution();
                            let u = (mix(|v| v.uv.x) * tw as f32) as usize;
                            let v = (mix(|v| v.uv.y) * th as f32) as usize;
                            t.pixels()[v.min(th - 1) * tw + u.min(tw - 1)]
                        });
                        let tint = [
                            mix(|v| f32::from(v.color.r())),
                            mix(|v| f32::from(v.color.g())),
                            mix(|v| f32::from(v.color.b())),
                            mix(|v| f32::from(v.color.a())),
                        ];
                        let src = [texel.r(), texel.g(), texel.b(), texel.a()];
                        let src: [f32; 4] =
                            std::array::from_fn(|k| tint[k] * f32::from(src[k]) / 255.0);
                        let px = &mut out[(y * w + x) * 4..(y * w + x) * 4 + 3];
                        for k in 0..3 {
                            // Premultiplied alpha.
                            let under = f32::from(px[k]) * (1.0 - src[3] / 255.0);
                            px[k] = (src[k] + under).min(255.0) as u8;
                        }
                    }
                }
            }
        }
        out
    }
}
