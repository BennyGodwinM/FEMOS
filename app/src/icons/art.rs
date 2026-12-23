//! The drawings. All original, on a 16 x 16 grid.

use super::canvas::{Canvas, P};
use super::Icon;
use crate::theme::tokens::art::{LABEL_PAPER, PAPER, SHADE};
use crate::theme::{rgb, Palette};
use eframe::egui::Color32;

struct Inks {
    ink: Color32,
    face: Color32,
    x: Color32,
    y: Color32,
    z: Color32,
    node: Color32,
    elem: Color32,
    mat: Color32,
    prop: Color32,
    load: Color32,
    con: Color32,
    group: Color32,
    run: Color32,
    out: Color32,
    geo: Color32,
    link: Color32,
    file: Color32,
}

impl Inks {
    fn of(p: &Palette) -> Inks {
        Inks {
            ink: rgb(p.ic_ink),
            face: rgb(p.ic_face),
            x: rgb(p.ic_x),
            y: rgb(p.ic_y),
            z: rgb(p.ic_z),
            node: rgb(p.ic_node),
            elem: rgb(p.ic_element),
            mat: rgb(p.ic_material),
            prop: rgb(p.ic_property),
            load: rgb(p.ic_load),
            con: rgb(p.ic_constraint),
            group: rgb(p.ic_group),
            run: rgb(p.ic_analysis),
            out: rgb(p.ic_output),
            geo: rgb(p.ic_geometry),
            link: rgb(p.ic_connection),
            file: rgb(p.ic_folder),
        }
    }
}

fn shade(c: Color32, k: f32) -> Color32 {
    if k >= 0.0 {
        c.lerp_to_gamma(PAPER, k)
    } else {
        c.lerp_to_gamma(SHADE, -k)
    }
}

/// A small square node marker.
fn knot(c: &Canvas, p: P, col: Color32) {
    c.rect(p.0 - 1.5, p.1 - 1.5, p.0 + 1.5, p.1 + 1.5, col);
}

/// A sheet of paper with a folded corner.
fn page(c: &Canvas, k: &Inks, x: f32, y: f32) {
    c.poly(
        &[
            (x, y),
            (x + 6.0, y),
            (x + 9.0, y + 3.0),
            (x + 9.0, y + 12.0),
            (x, y + 12.0),
        ],
        k.face,
        k.ink,
    );
    c.line(
        &[(x + 6.0, y), (x + 6.0, y + 3.0), (x + 9.0, y + 3.0)],
        k.ink,
        1.0,
    );
}

/// An isometric cube. `lit` picks the highlighted face: 0 top, 1 left, 2 right.
fn cube(c: &Canvas, k: &Inks, lit: Option<usize>, col: Color32) {
    let faces: [[P; 4]; 3] = [
        [(8.0, 1.5), (14.0, 4.5), (8.0, 7.5), (2.0, 4.5)],
        [(2.0, 4.5), (8.0, 7.5), (8.0, 14.5), (2.0, 11.5)],
        [(8.0, 7.5), (14.0, 4.5), (14.0, 11.5), (8.0, 14.5)],
    ];
    for (i, f) in faces.iter().enumerate() {
        let fill = match lit {
            Some(l) if l == i => col,
            Some(_) => shade(k.face, -0.15 * i as f32),
            None => shade(col, 0.3 - 0.3 * i as f32),
        };
        c.poly(f, fill, k.ink);
    }
}

/// The plate of a mesh: a filled quad split into cells.
fn mesh_cells(c: &Canvas, k: &Inks, col: Color32, nx: u32, ny: u32) {
    let (x0, y0, x1, y1) = (2.0, 3.0, 14.0, 13.0);
    c.rect(x0, y0, x1, y1, shade(col, -0.25));
    for i in 0..=nx {
        let x = x0 + (x1 - x0) * i as f32 / nx as f32;
        c.line(&[(x, y0), (x, y1)], shade(col, 0.45), 1.0);
    }
    for j in 0..=ny {
        let y = y0 + (y1 - y0) * j as f32 / ny as f32;
        c.line(&[(x0, y), (x1, y)], shade(col, 0.45), 1.0);
    }
    let _ = k;
}

/// Contour bands across a plate, blue to red.
fn bands(c: &Canvas, k: &Inks, x0: f32, y0: f32, x1: f32, y1: f32) {
    let colours = [k.z, k.con, k.y, k.node, k.group, k.x];
    let w = (x1 - x0) / colours.len() as f32;
    for (i, col) in colours.into_iter().enumerate() {
        let a = x0 + w * i as f32;
        c.rect(a, y0, a + w, y1, col);
    }
}

fn magnifier(c: &Canvas, k: &Inks) {
    c.disc((6.5, 6.5), 4.5, shade(k.con, -0.45));
    c.ring((6.5, 6.5), 4.5, k.ink, 1.3);
    c.line(&[(10.0, 10.0), (14.0, 14.0)], k.file, 2.6);
}

fn eye(c: &Canvas, k: &Inks) {
    let top = [
        (1.5, 8.0),
        (4.0, 5.0),
        (8.0, 3.8),
        (12.0, 5.0),
        (14.5, 8.0),
        (12.0, 11.0),
        (8.0, 12.2),
        (4.0, 11.0),
    ];
    c.poly(&top, k.face, k.ink);
    c.disc((8.0, 8.0), 2.8, k.z);
    c.disc((8.0, 8.0), 1.2, SHADE);
}

fn window(c: &Canvas, k: &Inks) {
    c.boxed(1.5, 2.0, 14.5, 14.0, k.face, k.ink);
    c.rect(2.0, 2.5, 14.0, 5.0, k.z);
}

fn gear(c: &Canvas, k: &Inks) {
    let metal = k.face.lerp_to_gamma(k.ink, 0.35);
    for i in 0..8 {
        let a = (i as f32 * 45.0).to_radians();
        c.line(
            &[
                (8.0 + 3.5 * a.cos(), 8.0 + 3.5 * a.sin()),
                (8.0 + 6.8 * a.cos(), 8.0 + 6.8 * a.sin()),
            ],
            metal,
            2.4,
        );
    }
    c.disc((8.0, 8.0), 4.8, metal);
    c.ring((8.0, 8.0), 4.8, k.ink, 1.0);
    c.disc((8.0, 8.0), 2.0, k.z);
}

/// A cube with one of its six faces coloured: the standard views. The three
/// faces turned away are coloured through the wire frame.
fn view_cube(c: &Canvas, k: &Inks, face: [P; 4], col: Color32, hidden: bool) {
    let outline = [
        (8.0, 1.0),
        (14.5, 4.5),
        (14.5, 11.5),
        (8.0, 15.0),
        (1.5, 11.5),
        (1.5, 4.5),
    ];
    c.fill(&outline, shade(k.face, -0.45));
    c.fill(&face, col);
    let inner: [P; 3] = if hidden {
        [(8.0, 1.0), (1.5, 11.5), (14.5, 11.5)]
    } else {
        [(1.5, 4.5), (14.5, 4.5), (8.0, 15.0)]
    };
    for corner in inner {
        c.line(&[(8.0, 8.0), corner], k.ink, 1.0);
    }
    c.closed(&outline, k.ink, 1.0);
}
pub fn draw(c: &Canvas, p: &Palette, icon: Icon) {
    use Icon as I;
    let k = &Inks::of(p);
    match icon {
        I::Coord => {
            c.arrow((6.0, 10.0), (15.0, 10.0), k.x, 1.6, 3.8);
            c.arrow((6.0, 10.0), (6.0, 1.0), k.y, 1.6, 3.8);
            c.arrow((6.0, 10.0), (1.5, 14.8), k.z, 1.6, 3.8);
            c.disc((6.0, 10.0), 1.6, k.ink);
        }
        I::Node => {
            c.boxed(4.0, 4.0, 12.0, 12.0, k.node, shade(k.node, -0.45));
            c.rect(5.0, 5.0, 8.0, 8.0, shade(k.node, 0.6));
        }
        I::Element => {
            mesh_cells(c, k, k.elem, 2, 2);
            for q in [(2.5, 3.5), (13.5, 3.5), (2.5, 12.5), (13.5, 12.5)] {
                knot(c, q, k.node);
            }
        }
        I::ElementQuad => {
            c.poly(
                &[(2.5, 4.5), (12.0, 2.5), (14.0, 12.0), (3.5, 13.5)],
                shade(k.elem, -0.2),
                shade(k.elem, 0.5),
            );
            for q in [(2.5, 4.5), (12.0, 2.5), (14.0, 12.0), (3.5, 13.5)] {
                knot(c, q, k.node);
            }
        }
        I::ElementTri => {
            c.poly(
                &[(8.0, 2.0), (14.0, 13.0), (2.0, 13.0)],
                shade(k.elem, -0.2),
                shade(k.elem, 0.5),
            );
            for q in [(8.0, 2.5), (13.5, 13.0), (2.5, 13.0)] {
                knot(c, q, k.node);
            }
        }
        I::ElementBar => {
            c.line(&[(3.0, 13.0), (13.0, 3.0)], k.elem, 3.0);
            knot(c, (3.0, 13.0), k.node);
            knot(c, (13.0, 3.0), k.node);
        }
        I::ElementSolid => cube(c, k, None, k.elem),
        I::ElementTet => {
            c.poly(
                &[(8.0, 1.5), (7.0, 14.5), (1.5, 11.0)],
                shade(k.elem, 0.25),
                k.ink,
            );
            c.poly(
                &[(8.0, 1.5), (14.5, 10.0), (7.0, 14.5)],
                shade(k.elem, -0.3),
                k.ink,
            );
        }
        I::ElementWedge => {
            c.poly(
                &[(1.5, 13.0), (5.0, 5.0), (8.5, 13.0)],
                shade(k.elem, 0.25),
                k.ink,
            );
            c.poly(
                &[(5.0, 5.0), (11.0, 2.5), (14.5, 10.5), (8.5, 13.0)],
                shade(k.elem, -0.3),
                k.ink,
            );
        }
        I::Mass => {
            c.disc((8.0, 8.0), 6.0, k.group);
            c.fill(&[(8.0, 8.0), (8.0, 2.0), (12.2, 3.8), (14.0, 8.0)], SHADE);
            c.fill(&[(8.0, 8.0), (8.0, 14.0), (3.8, 12.2), (2.0, 8.0)], SHADE);
            c.ring((8.0, 8.0), 6.0, k.ink, 1.0);
        }
        I::Rigid => {
            for q in [
                (2.0, 3.0),
                (14.0, 3.0),
                (2.0, 13.0),
                (14.0, 13.0),
                (8.0, 1.5),
            ] {
                c.line(&[(8.0, 9.0), q], k.link, 1.3);
                knot(c, q, k.node);
            }
            c.disc((8.0, 9.0), 2.4, k.link);
        }
        I::Interp => {
            for q in [(2.5, 3.0), (8.0, 2.0), (13.5, 3.0)] {
                c.arrow(q, (8.0, 12.0), k.link, 1.1, 3.0);
                knot(c, q, k.node);
            }
            c.disc((8.0, 12.5), 2.2, k.node);
        }
        I::Spring => {
            c.line(
                &[
                    (1.5, 8.0),
                    (3.5, 8.0),
                    (5.0, 4.0),
                    (7.0, 12.0),
                    (9.0, 4.0),
                    (11.0, 12.0),
                    (12.5, 8.0),
                    (14.5, 8.0),
                ],
                k.elem,
                1.5,
            );
            knot(c, (2.0, 8.0), k.node);
            knot(c, (14.0, 8.0), k.node);
        }
        I::Material => {
            c.disc((8.0, 8.0), 6.5, shade(k.mat, -0.35));
            c.disc((7.3, 7.3), 5.0, k.mat);
            c.disc((6.2, 6.2), 2.8, shade(k.mat, 0.35));
            c.disc((5.6, 5.6), 1.1, shade(k.mat, 0.8));
        }
        I::Property => {
            // An I-section.
            c.boxed(3.0, 2.0, 13.0, 5.0, k.prop, shade(k.prop, 0.45));
            c.boxed(3.0, 11.0, 13.0, 14.0, k.prop, shade(k.prop, 0.45));
            c.rect(6.5, 5.0, 9.5, 11.0, k.prop);
        }
        I::LoadSet => {
            for x in [3.5, 8.0, 12.5] {
                c.arrow((x, 1.5), (x, 11.0), k.load, 1.5, 3.8);
            }
            c.boxed(1.5, 11.5, 14.5, 14.5, k.face, k.ink);
        }
        // Two sets of arrows of different strength over one bar.
        I::LoadCombination => {
            c.arrow((3.0, 1.5), (3.0, 11.0), k.load, 1.5, 3.8);
            c.arrow((6.5, 5.0), (6.5, 11.0), k.load, 1.5, 3.2);
            c.arrow((10.0, 1.5), (10.0, 11.0), k.ink, 1.5, 3.8);
            c.arrow((13.5, 5.0), (13.5, 11.0), k.ink, 1.5, 3.2);
            c.boxed(1.5, 11.5, 14.5, 14.5, k.face, k.ink);
        }
        I::Load => {
            c.arrow((3.0, 2.0), (11.5, 11.0), k.load, 2.2, 5.5);
            knot(c, (12.5, 12.5), k.node);
        }
        I::Moment => {
            c.arc((8.0, 8.0), 5.0, 30.0, 300.0, k.load, 1.9);
            c.head((9.0, 3.0), (13.2, 5.0), k.load, 4.6);
            knot(c, (8.0, 8.0), k.node);
        }
        I::Pressure => {
            c.poly(
                &[(1.5, 12.0), (5.0, 9.5), (14.5, 9.5), (11.0, 12.0)],
                k.face,
                k.ink,
            );
            for x in [4.5, 8.0, 11.5] {
                c.arrow((x, 1.5), (x, 9.5), k.load, 1.2, 3.4);
            }
        }
        I::Gravity => {
            c.disc((8.0, 4.5), 3.3, k.group);
            c.arrow((8.0, 7.0), (8.0, 15.0), k.load, 2.0, 4.5);
        }
        I::Temperature => {
            c.boxed(6.0, 1.5, 10.0, 11.0, k.face, k.ink);
            c.rect(7.0, 5.0, 9.0, 11.0, k.load);
            c.disc((8.0, 11.8), 3.2, k.load);
            c.ring((8.0, 11.8), 3.2, k.ink, 1.0);
        }
        I::ConstraintSet => {
            c.poly(
                &[(8.0, 3.0), (13.0, 11.0), (3.0, 11.0)],
                k.con,
                shade(k.con, 0.45),
            );
            knot(c, (8.0, 3.0), k.node);
            c.line(&[(1.5, 12.0), (14.5, 12.0)], k.ink, 1.2);
            for x in [3.0, 7.0, 11.0] {
                c.line(&[(x + 2.0, 12.5), (x, 15.0)], k.ink, 1.0);
            }
        }
        I::Constraint => {
            c.poly(
                &[(8.0, 2.0), (14.0, 13.5), (2.0, 13.5)],
                shade(k.con, -0.2),
                shade(k.con, 0.5),
            );
            c.disc((8.0, 3.5), 2.2, k.node);
        }
        I::Group => {
            c.line(
                &[(4.0, 1.5), (1.5, 1.5), (1.5, 14.5), (4.0, 14.5)],
                k.ink,
                1.3,
            );
            c.line(
                &[(12.0, 1.5), (14.5, 1.5), (14.5, 14.5), (12.0, 14.5)],
                k.ink,
                1.3,
            );
            c.boxed(3.5, 3.5, 8.5, 8.5, k.group, shade(k.group, 0.45));
            c.poly(
                &[(10.0, 4.0), (13.0, 9.0), (7.5, 9.0)],
                k.elem,
                shade(k.elem, 0.45),
            );
            c.disc((7.5, 11.0), 2.4, k.prop);
        }
        I::Analysis => {
            c.disc((8.0, 8.0), 6.8, shade(k.run, -0.45));
            c.ring((8.0, 8.0), 6.8, k.run, 1.2);
            c.fill(&[(6.0, 4.5), (12.0, 8.0), (6.0, 11.5)], k.run);
        }
        I::OutputSet => {
            bands(c, k, 1.5, 3.0, 14.5, 13.0);
            c.closed(
                &[(1.5, 3.0), (14.5, 3.0), (14.5, 13.0), (1.5, 13.0)],
                k.ink,
                1.0,
            );
        }
        I::OutputVector => {
            c.arrow((2.0, 14.0), (13.5, 2.5), k.out, 2.0, 5.0);
            c.disc((3.0, 13.0), 2.2, k.z);
        }
        I::GeoPoint => {
            c.line(&[(8.0, 1.5), (8.0, 14.5)], k.ink, 1.0);
            c.line(&[(1.5, 8.0), (14.5, 8.0)], k.ink, 1.0);
            c.disc((8.0, 8.0), 3.4, k.geo);
        }
        I::GeoCurve => {
            c.line(
                &[
                    (2.0, 13.0),
                    (3.0, 8.0),
                    (5.5, 5.5),
                    (8.0, 7.0),
                    (10.5, 8.5),
                    (13.0, 7.0),
                    (14.0, 3.0),
                ],
                k.geo,
                1.8,
            );
            knot(c, (2.0, 13.0), k.node);
            knot(c, (14.0, 3.0), k.node);
        }
        I::GeoSurface => {
            c.poly(
                &[(1.5, 11.0), (5.0, 3.5), (14.5, 5.0), (11.0, 13.5)],
                shade(k.geo, -0.15),
                shade(k.geo, 0.45),
            );
            c.line(&[(3.5, 7.0), (13.0, 9.0)], shade(k.geo, 0.45), 1.0);
        }
        I::GeoSolid => cube(c, k, None, k.geo),
        I::Connection => {
            c.boxed(1.5, 2.0, 10.0, 7.0, k.face, k.ink);
            c.boxed(6.0, 9.0, 14.5, 14.0, k.face, k.ink);
            c.line(&[(8.0, 4.5), (8.0, 11.5)], k.link, 2.0);
            c.disc((8.0, 4.5), 2.0, k.link);
            c.disc((8.0, 11.5), 2.0, k.link);
        }
        I::Model => cube(c, k, Some(0), k.prop),
        I::Mesh => mesh_cells(c, k, k.elem, 3, 3),
        I::New => {
            page(c, k, 2.0, 2.5);
            c.disc((11.5, 4.5), 3.6, k.file);
            c.line(&[(11.5, 2.5), (11.5, 6.5)], SHADE, 1.2);
            c.line(&[(9.5, 4.5), (13.5, 4.5)], SHADE, 1.2);
        }
        I::Open => {
            c.poly(
                &[
                    (1.5, 3.0),
                    (6.0, 3.0),
                    (7.5, 5.0),
                    (13.0, 5.0),
                    (13.0, 13.0),
                    (1.5, 13.0),
                ],
                shade(k.file, -0.3),
                shade(k.file, -0.5),
            );
            c.poly(
                &[(4.0, 7.5), (15.0, 7.5), (12.5, 13.5), (1.5, 13.5)],
                k.file,
                shade(k.file, 0.4),
            );
        }
        I::Save | I::SaveAs => {
            c.poly(
                &[
                    (2.0, 2.0),
                    (12.0, 2.0),
                    (14.0, 4.0),
                    (14.0, 14.0),
                    (2.0, 14.0),
                ],
                k.z,
                shade(k.z, 0.45),
            );
            c.rect(4.5, 2.5, 10.5, 6.0, shade(k.face, 0.5));
            c.rect(8.0, 3.0, 9.5, 5.5, k.z);
            c.rect(4.0, 8.5, 12.0, 13.5, LABEL_PAPER);
            c.line(&[(5.0, 10.5), (11.0, 10.5)], k.z, 1.0);
            if icon == I::SaveAs {
                c.line(&[(8.0, 13.5), (14.0, 7.5)], k.file, 2.6);
                c.fill(&[(6.8, 14.8), (7.3, 12.6), (9.0, 14.3)], k.ink);
            }
        }
        I::Import => {
            page(c, k, 5.5, 2.0);
            c.arrow((0.8, 8.0), (10.5, 8.0), k.run, 2.4, 4.8);
        }
        I::Export => {
            page(c, k, 1.5, 2.0);
            c.arrow((5.5, 8.0), (15.2, 8.0), k.group, 2.4, 4.8);
        }
        I::Undo => {
            c.arc((8.5, 9.5), 4.8, 200.0, 400.0, k.z, 2.0);
            c.head((5.5, 3.5), (2.8, 9.8), k.z, 5.4);
        }
        I::Redo => {
            c.arc((7.5, 9.5), 4.8, 140.0, 340.0, k.run, 2.0);
            c.head((10.5, 3.5), (13.2, 9.8), k.run, 5.4);
        }
        I::Copy => {
            page(c, k, 1.5, 1.5);
            page(c, k, 5.5, 3.0);
        }
        I::Delete => {
            c.line(&[(3.5, 3.5), (12.5, 12.5)], k.x, 2.6);
            c.line(&[(12.5, 3.5), (3.5, 12.5)], k.x, 2.6);
        }
        I::Preferences => gear(c, k),
        I::Help | I::About => {
            c.disc((8.0, 8.0), 6.8, k.z);
            c.ring((8.0, 8.0), 6.8, shade(k.z, 0.5), 1.0);
            let w = PAPER;
            if icon == I::Help {
                c.line(
                    &[
                        (5.8, 6.0),
                        (6.6, 4.4),
                        (8.2, 4.0),
                        (9.8, 4.8),
                        (10.0, 6.4),
                        (8.2, 8.0),
                        (8.1, 9.4),
                    ],
                    w,
                    1.6,
                );
                c.disc((8.1, 11.8), 1.1, w);
            } else {
                c.disc((8.0, 4.6), 1.2, w);
                c.line(&[(8.0, 7.2), (8.0, 12.2)], w, 2.0);
            }
        }
        I::Redraw => {
            c.arc((8.0, 8.0), 5.2, 200.0, 340.0, k.run, 2.0);
            c.head((11.0, 3.5), (13.6, 7.6), k.run, 4.4);
            c.arc((8.0, 8.0), 5.2, 20.0, 160.0, k.run, 2.0);
            c.head((5.0, 12.5), (2.4, 8.4), k.run, 4.4);
        }
        I::Autoscale => {
            c.boxed(5.0, 5.0, 11.0, 11.0, k.elem, shade(k.elem, 0.45));
            for (a, b, d) in [
                ((1.5, 5.0), (1.5, 1.5), (5.0, 1.5)),
                ((11.0, 1.5), (14.5, 1.5), (14.5, 5.0)),
                ((14.5, 11.0), (14.5, 14.5), (11.0, 14.5)),
                ((5.0, 14.5), (1.5, 14.5), (1.5, 11.0)),
            ] {
                c.line(&[a, b, d], k.ink, 1.5);
            }
        }
        I::Rotate => {
            c.boxed(5.5, 5.5, 10.5, 10.5, k.elem, shade(k.elem, 0.45));
            c.arc((8.0, 8.0), 6.2, 110.0, 380.0, k.z, 1.7);
            c.head((13.0, 8.0), (14.0, 12.6), k.z, 4.4);
        }
        I::Pan => {
            for tip in [(8.0, 0.8), (8.0, 15.2), (0.8, 8.0), (15.2, 8.0)] {
                c.arrow((8.0, 8.0), tip, k.ink, 1.5, 3.8);
            }
            c.disc((8.0, 8.0), 2.2, k.z);
        }
        I::Zoom => {
            magnifier(c, k);
            c.line(&[(4.5, 6.5), (8.5, 6.5)], k.ink, 1.2);
            c.line(&[(6.5, 4.5), (6.5, 8.5)], k.ink, 1.2);
        }
        I::ZoomWindow => {
            c.closed(
                &[(1.0, 1.0), (15.0, 1.0), (15.0, 12.0), (1.0, 12.0)],
                k.group,
                1.2,
            );
            magnifier(c, k);
        }
        I::ViewSelect => {
            cube(c, k, None, k.geo);
            c.disc((11.5, 11.5), 3.8, k.file);
            c.fill(&[(10.0, 10.0), (13.8, 11.5), (10.0, 13.0)], SHADE);
        }
        I::ViewOptions => {
            for (y, x, col) in [(3.5, 10.0, k.x), (8.0, 5.0, k.y), (12.5, 9.0, k.z)] {
                c.line(&[(1.5, y), (14.5, y)], k.ink, 1.2);
                c.boxed(x - 1.6, y - 2.2, x + 1.6, y + 2.2, col, shade(col, 0.45));
            }
        }
        I::ViewTop => view_cube(
            c,
            k,
            [(8.0, 1.0), (14.5, 4.5), (8.0, 8.0), (1.5, 4.5)],
            k.z,
            false,
        ),
        I::ViewBottom => view_cube(
            c,
            k,
            [(8.0, 8.0), (14.5, 11.5), (8.0, 15.0), (1.5, 11.5)],
            k.z,
            true,
        ),
        I::ViewFront => view_cube(
            c,
            k,
            [(1.5, 4.5), (8.0, 8.0), (8.0, 15.0), (1.5, 11.5)],
            k.y,
            false,
        ),
        I::ViewBack => view_cube(
            c,
            k,
            [(8.0, 1.0), (14.5, 4.5), (14.5, 11.5), (8.0, 8.0)],
            k.y,
            true,
        ),
        I::ViewRight => view_cube(
            c,
            k,
            [(8.0, 8.0), (14.5, 4.5), (14.5, 11.5), (8.0, 15.0)],
            k.x,
            false,
        ),
        I::ViewLeft => view_cube(
            c,
            k,
            [(8.0, 1.0), (8.0, 8.0), (1.5, 11.5), (1.5, 4.5)],
            k.x,
            true,
        ),
        I::ViewIso => cube(c, k, None, k.z),
        I::ViewDimetric => {
            c.poly(
                &[(2.0, 4.0), (5.5, 2.0), (14.5, 3.0), (11.0, 5.5)],
                shade(k.z, 0.3),
                k.ink,
            );
            c.poly(
                &[(2.0, 4.0), (11.0, 5.5), (11.0, 14.0), (2.0, 12.0)],
                k.z,
                k.ink,
            );
            c.poly(
                &[(11.0, 5.5), (14.5, 3.0), (14.5, 11.0), (11.0, 14.0)],
                shade(k.z, -0.35),
                k.ink,
            );
        }
        I::ViewTrimetric => {
            c.poly(
                &[(1.5, 5.0), (8.0, 1.5), (14.5, 4.5), (7.0, 8.5)],
                shade(k.z, 0.3),
                k.ink,
            );
            c.poly(
                &[(1.5, 5.0), (7.0, 8.5), (7.0, 14.5), (2.5, 11.0)],
                k.z,
                k.ink,
            );
            c.poly(
                &[(7.0, 8.5), (14.5, 4.5), (13.0, 11.0), (7.0, 14.5)],
                shade(k.z, -0.35),
                k.ink,
            );
        }
        I::Wireframe => {
            c.closed(
                &[(2.0, 5.0), (10.0, 5.0), (10.0, 14.0), (2.0, 14.0)],
                k.ink,
                1.0,
            );
            c.closed(
                &[(6.0, 2.0), (14.0, 2.0), (14.0, 11.0), (6.0, 11.0)],
                k.ink,
                1.0,
            );
            for (a, b) in [
                ((2.0, 5.0), (6.0, 2.0)),
                ((10.0, 5.0), (14.0, 2.0)),
                ((10.0, 14.0), (14.0, 11.0)),
                ((2.0, 14.0), (6.0, 11.0)),
            ] {
                c.line(&[a, b], k.ink, 1.0);
            }
        }
        I::HiddenLine => {
            for f in [
                [(8.0, 1.5), (14.0, 4.5), (8.0, 7.5), (2.0, 4.5)],
                [(2.0, 4.5), (8.0, 7.5), (8.0, 14.5), (2.0, 11.5)],
                [(8.0, 7.5), (14.0, 4.5), (14.0, 11.5), (8.0, 14.5)],
            ] {
                c.closed(&f, k.ink, 1.0);
            }
        }
        I::Shaded => {
            c.fill(
                &[(8.0, 1.5), (14.0, 4.5), (8.0, 7.5), (2.0, 4.5)],
                shade(k.elem, 0.35),
            );
            c.fill(&[(2.0, 4.5), (8.0, 7.5), (8.0, 14.5), (2.0, 11.5)], k.elem);
            c.fill(
                &[(8.0, 7.5), (14.0, 4.5), (14.0, 11.5), (8.0, 14.5)],
                shade(k.elem, -0.4),
            );
        }
        I::ShadedEdges => cube(c, k, None, k.run),
        I::Labels => {
            c.poly(
                &[
                    (1.5, 4.0),
                    (10.0, 4.0),
                    (14.5, 8.0),
                    (10.0, 12.0),
                    (1.5, 12.0),
                ],
                k.file,
                shade(k.file, 0.45),
            );
            c.line(&[(4.0, 6.5), (6.5, 9.5)], SHADE, 1.2);
            c.line(&[(6.5, 6.5), (4.0, 9.5)], SHADE, 1.2);
            c.disc((10.0, 8.0), 1.2, SHADE);
        }
        I::Select | I::SelectAll | I::ClearSelection => {
            if icon != I::Select {
                for (a, b) in [
                    ((1.0, 1.0), (15.0, 1.0)),
                    ((15.0, 1.0), (15.0, 15.0)),
                    ((15.0, 15.0), (1.0, 15.0)),
                    ((1.0, 15.0), (1.0, 1.0)),
                ] {
                    for i in 0..3 {
                        let at = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                        let t = i as f32 / 3.0;
                        c.line(&[at(t + 0.04), at(t + 0.22)], k.con, 1.2);
                    }
                }
            }
            c.fill(&[(5.0, 2.5), (5.0, 12.0), (7.5, 9.8)], PAPER);
            c.fill(&[(5.0, 2.5), (7.5, 9.8), (11.5, 9.3)], PAPER);
            c.line(&[(8.0, 9.5), (9.8, 13.5)], PAPER, 2.0);
            c.closed(
                &[(5.0, 2.5), (11.5, 9.3), (7.5, 9.8), (5.0, 12.0)],
                SHADE,
                1.0,
            );
            if icon == I::ClearSelection {
                c.line(&[(9.5, 2.0), (14.0, 6.5)], k.x, 1.8);
                c.line(&[(14.0, 2.0), (9.5, 6.5)], k.x, 1.8);
            }
        }
        I::PickNode | I::PickElement => {
            if icon == I::PickNode {
                c.boxed(8.5, 1.5, 14.5, 7.5, k.node, shade(k.node, -0.45));
            } else {
                c.poly(
                    &[(6.5, 2.5), (14.0, 1.5), (15.0, 8.0), (8.0, 9.0)],
                    shade(k.elem, -0.15),
                    shade(k.elem, 0.5),
                );
            }
            c.fill(&[(2.0, 4.0), (2.0, 13.5), (4.5, 11.3)], PAPER);
            c.fill(&[(2.0, 4.0), (4.5, 11.3), (8.5, 10.8)], PAPER);
            c.line(&[(5.0, 11.0), (6.8, 15.0)], PAPER, 2.0);
            c.closed(
                &[(2.0, 4.0), (8.5, 10.8), (4.5, 11.3), (2.0, 13.5)],
                SHADE,
                1.0,
            );
        }
        I::Visibility => {
            eye(c, k);
            c.line(&[(2.5, 14.0), (13.5, 2.0)], k.x, 1.6);
        }
        I::ShowAll => eye(c, k),
        I::List => {
            c.boxed(1.5, 1.5, 14.5, 14.5, k.face, k.ink);
            for (y, col) in [(4.5, k.x), (8.0, k.run), (11.5, k.z)] {
                c.rect(3.0, y - 1.0, 5.0, y + 1.0, col);
                c.line(&[(6.5, y), (13.0, y)], k.ink, 1.2);
            }
        }
        I::Measure => {
            c.poly(
                &[(1.0, 11.0), (11.0, 1.0), (15.0, 5.0), (5.0, 15.0)],
                k.file,
                shade(k.file, -0.5),
            );
            for i in 1..5 {
                let t = i as f32 * 2.0;
                c.line(&[(1.0 + t, 11.0 - t), (3.0 + t, 13.0 - t)], SHADE, 1.0);
            }
        }
        I::Activate => {
            c.line(&[(4.0, 1.5), (4.0, 15.0)], k.ink, 1.4);
            c.poly(
                &[(4.5, 2.0), (14.5, 5.0), (4.5, 8.5)],
                k.run,
                shade(k.run, 0.45),
            );
        }
        I::Deform => {
            c.line(&[(1.5, 4.0), (14.5, 4.0)], k.ink, 1.0);
            c.line(
                &[
                    (1.5, 4.0),
                    (5.0, 5.0),
                    (8.5, 7.0),
                    (11.5, 9.5),
                    (14.0, 13.0),
                ],
                k.out,
                2.4,
            );
            c.rect(0.8, 1.5, 2.2, 7.0, k.con);
        }
        I::Contour => {
            c.disc((8.0, 8.0), 6.8, k.z);
            c.disc((8.6, 8.4), 5.4, k.y);
            c.disc((9.2, 8.8), 3.8, k.node);
            c.disc((9.8, 9.2), 2.0, k.x);
        }
        I::PostPane => {
            c.boxed(1.5, 1.5, 14.5, 14.5, k.face, k.ink);
            c.disc((7.0, 9.0), 4.6, k.z);
            c.disc((7.6, 9.3), 3.0, k.node);
            c.disc((8.2, 9.6), 1.6, k.x);
            c.arrow((9.0, 7.0), (14.0, 2.0), k.group, 1.6, 3.6);
        }
        I::PreviousSet | I::NextSet => {
            let flip = icon == I::PreviousSet;
            let x = |v: f32| if flip { 16.0 - v } else { v };
            c.poly(
                &[(x(2.0), 3.0), (x(9.0), 8.0), (x(2.0), 13.0)],
                k.out,
                shade(k.out, -0.45),
            );
            c.poly(
                &[(x(9.0), 3.0), (x(14.0), 8.0), (x(9.0), 13.0)],
                k.out,
                shade(k.out, -0.45),
            );
        }
        I::Play => {
            c.poly(
                &[(4.0, 2.0), (13.5, 8.0), (4.0, 14.0)],
                k.run,
                shade(k.run, -0.45),
            );
        }
        I::Script => {
            page(c, k, 3.5, 2.0);
            c.line(&[(7.0, 7.0), (5.5, 9.0), (7.0, 11.0)], k.z, 1.3);
            c.line(&[(9.0, 7.0), (10.5, 9.0), (9.0, 11.0)], k.z, 1.3);
        }
        I::Stop => c.boxed(3.5, 3.5, 12.5, 12.5, k.x, shade(k.x, -0.45)),
        I::Record => {
            c.disc((8.0, 8.0), 5.0, k.x);
            c.ring((8.0, 8.0), 5.0, shade(k.x, -0.45), 1.0);
        }
        I::Pause => {
            c.rect(3.5, 2.5, 6.5, 13.5, k.ink);
            c.rect(9.5, 2.5, 12.5, 13.5, k.ink);
        }
        I::StepBack | I::StepForward => {
            let flip = icon == I::StepBack;
            let x = |v: f32| if flip { 16.0 - v } else { v };
            c.poly(
                &[(x(3.0), 3.0), (x(10.0), 8.0), (x(3.0), 13.0)],
                k.run,
                shade(k.run, -0.45),
            );
            c.line(&[(x(12.0), 3.0), (x(12.0), 13.0)], k.ink, 2.0);
        }
        I::Summary => {
            c.boxed(2.5, 1.5, 13.5, 14.5, k.file, shade(k.file, -0.5));
            c.line(
                &[
                    (10.5, 4.0),
                    (5.5, 4.0),
                    (8.5, 8.0),
                    (5.5, 12.0),
                    (10.5, 12.0),
                ],
                k.x,
                1.4,
            );
        }
        I::Markers => {
            c.poly(
                &[(5.0, 1.0), (9.0, 5.0), (5.0, 9.0), (1.0, 5.0)],
                k.x,
                shade(k.x, -0.45),
            );
            c.poly(
                &[(11.0, 7.0), (15.0, 11.0), (11.0, 15.0), (7.0, 11.0)],
                k.z,
                shade(k.z, -0.45),
            );
        }
        // A passing and a failing element.
        I::Criteria => {
            c.boxed(1.5, 4.0, 7.5, 12.0, k.run, shade(k.run, -0.5));
            c.boxed(8.5, 4.0, 14.5, 12.0, k.x, shade(k.x, -0.5));
        }
        // Arrows of different lengths from a line of grids.
        I::VectorPlot => {
            c.line(&[(2.0, 13.5), (14.0, 13.5)], k.ink, 1.4);
            for (x, top) in [(3.5, 7.0), (8.0, 2.0), (12.5, 5.0)] {
                c.line(&[(x, 13.0), (x, top + 2.0)], k.z, 1.4);
                c.fill(&[(x - 2.0, top + 3.0), (x, top), (x + 2.0, top + 3.0)], k.z);
            }
        }
        // A cut piece with the force on its face.
        I::Freebody => {
            c.boxed(1.5, 5.0, 8.5, 13.0, k.file, shade(k.file, -0.5));
            c.line(&[(8.5, 9.0), (13.0, 9.0)], k.x, 1.6);
            c.fill(&[(12.0, 6.8), (15.0, 9.0), (12.0, 11.2)], k.x);
        }
        I::Animate => {
            c.boxed(1.5, 2.5, 14.5, 13.5, shade(k.out, -0.45), k.ink);
            for x in [3.0, 6.5, 10.0, 13.0] {
                c.rect(x - 0.6, 3.5, x + 0.6, 4.8, k.ink);
                c.rect(x - 0.6, 11.2, x + 0.6, 12.5, k.ink);
            }
            c.fill(&[(6.0, 5.8), (11.0, 8.0), (6.0, 10.2)], PAPER);
        }
        I::Analyze => {
            c.fill(&[(3.0, 1.5), (14.0, 8.0), (3.0, 14.5)], k.run);
            c.closed(
                &[(3.0, 1.5), (14.0, 8.0), (3.0, 14.5)],
                shade(k.run, 0.5),
                1.0,
            );
        }
        I::MeshControl => {
            c.line(&[(1.5, 10.0), (14.5, 10.0)], k.geo, 1.8);
            for x in [2.0, 5.0, 8.0, 11.0, 14.0] {
                c.disc((x, 10.0), 1.4, k.node);
            }
            c.arrow((8.0, 4.0), (1.8, 4.0), k.ink, 1.0, 3.0);
            c.arrow((8.0, 4.0), (14.2, 4.0), k.ink, 1.0, 3.0);
        }
        I::MeshRegion => {
            mesh_cells(c, k, k.elem, 3, 2);
            c.closed(
                &[(2.0, 3.0), (14.0, 3.0), (14.0, 13.0), (2.0, 13.0)],
                k.geo,
                1.8,
            );
        }
        I::Extrude => {
            c.poly(
                &[(1.5, 11.0), (7.0, 9.0), (12.0, 11.5), (6.5, 14.0)],
                k.elem,
                k.ink,
            );
            c.arrow((7.0, 10.0), (13.5, 1.5), k.group, 2.0, 4.6);
        }
        I::Revolve => {
            c.line(&[(3.0, 1.0), (3.0, 15.0)], k.ink, 1.0);
            c.boxed(5.0, 6.0, 9.0, 13.0, k.elem, shade(k.elem, 0.45));
            c.arc((3.0, 8.0), 9.0, 290.0, 400.0, k.group, 1.8);
            c.head((9.5, 11.5), (8.5, 15.2), k.group, 4.2);
        }
        I::Reflect => {
            c.poly(
                &[(1.0, 13.0), (6.0, 3.0), (6.0, 13.0)],
                k.elem,
                shade(k.elem, 0.45),
            );
            c.poly(
                &[(15.0, 13.0), (10.0, 3.0), (10.0, 13.0)],
                shade(k.elem, -0.4),
                k.ink,
            );
            c.line(&[(8.0, 1.0), (8.0, 15.0)], k.group, 1.2);
        }
        I::MergeNodes => {
            c.arrow((1.0, 8.0), (6.5, 8.0), k.ink, 1.3, 3.4);
            c.arrow((15.0, 8.0), (9.5, 8.0), k.ink, 1.3, 3.4);
            c.boxed(6.0, 6.0, 10.0, 10.0, k.node, shade(k.node, -0.45));
        }
        I::MeshQuality => {
            c.poly(
                &[(1.5, 3.0), (13.0, 1.5), (10.0, 9.0), (2.0, 10.0)],
                shade(k.elem, -0.3),
                shade(k.elem, 0.4),
            );
            c.line(&[(6.0, 11.0), (8.8, 14.2), (14.8, 7.0)], k.run, 2.2);
        }
        I::Vector => {
            c.arrow((2.0, 14.0), (14.0, 2.0), k.group, 1.8, 5.0);
            c.line(&[(2.0, 14.0), (14.0, 14.0), (14.0, 2.0)], k.ink, 1.0);
        }
        I::NodalLoad => {
            c.arrow((8.0, 0.8), (8.0, 10.5), k.load, 2.0, 4.6);
            c.boxed(5.5, 10.5, 10.5, 15.0, k.node, shade(k.node, -0.45));
        }
        I::ElementLoad => {
            c.boxed(
                2.0,
                10.0,
                14.0,
                14.5,
                shade(k.elem, -0.2),
                shade(k.elem, 0.45),
            );
            c.arrow((8.0, 0.8), (8.0, 10.0), k.load, 2.0, 4.6);
        }
        I::NodalConstraint => {
            c.boxed(5.5, 1.5, 10.5, 6.0, k.node, shade(k.node, -0.45));
            c.poly(
                &[(8.0, 6.0), (13.5, 14.0), (2.5, 14.0)],
                k.con,
                shade(k.con, 0.45),
            );
        }
        I::Equation => {
            c.boxed(1.5, 2.0, 14.5, 14.0, shade(k.con, -0.45), k.ink);
            c.line(&[(4.5, 6.5), (11.5, 6.5)], PAPER, 1.4);
            c.line(&[(4.5, 9.5), (11.5, 9.5)], PAPER, 1.4);
        }
        I::TreePane => {
            window(c, k);
            c.line(&[(4.0, 6.5), (4.0, 12.0), (7.0, 12.0)], k.ink, 1.0);
            c.line(&[(4.0, 9.0), (7.0, 9.0)], k.ink, 1.0);
            c.rect(7.0, 7.8, 12.0, 10.0, k.run);
            c.rect(7.0, 11.0, 11.0, 13.0, k.load);
        }
        I::EditorPane => {
            window(c, k);
            c.line(&[(6.5, 5.0), (6.5, 14.0)], k.ink, 1.0);
            for y in [8.0, 11.0] {
                c.line(&[(1.5, y), (14.5, y)], k.ink, 1.0);
            }
            c.rect(7.5, 5.8, 12.5, 7.4, k.prop);
            c.rect(7.5, 8.8, 11.0, 10.4, k.z);
        }
        I::ToolboxPane => {
            c.line(
                &[(5.5, 6.0), (5.5, 2.5), (10.5, 2.5), (10.5, 6.0)],
                k.ink,
                1.4,
            );
            c.boxed(1.5, 5.5, 14.5, 14.0, k.x, shade(k.x, 0.45));
            c.line(&[(1.5, 9.0), (14.5, 9.0)], shade(k.x, -0.45), 1.2);
            c.rect(6.5, 7.8, 9.5, 10.5, k.file);
        }
        I::MessagesPane => {
            c.boxed(1.5, 2.0, 14.5, 11.5, k.face, k.ink);
            c.fill(&[(4.0, 11.0), (8.0, 11.0), (3.5, 15.0)], k.face);
            c.line(&[(4.0, 5.0), (12.0, 5.0)], k.z, 1.3);
            c.line(&[(4.0, 8.5), (10.0, 8.5)], k.group, 1.3);
        }
        I::TablePane => {
            c.boxed(1.5, 2.0, 14.5, 14.0, k.face, k.ink);
            c.rect(2.0, 2.5, 14.0, 5.5, k.run);
            for y in [5.5, 8.5, 11.5] {
                c.line(&[(1.5, y), (14.5, y)], k.ink, 1.0);
            }
            for x in [6.0, 10.5] {
                c.line(&[(x, 2.0), (x, 14.0)], k.ink, 1.0);
            }
        }
        I::Theme => {
            c.disc((8.0, 8.0), 6.5, k.file);
            let half: Vec<P> = Canvas::arc_points((8.0, 8.0), 6.5, 90.0, 270.0);
            c.fill(&half, shade(k.z, -0.5));
            c.ring((8.0, 8.0), 6.5, k.ink, 1.0);
        }
        I::ResetLayout => {
            window(c, k);
            c.line(&[(6.0, 5.0), (6.0, 14.0)], k.ink, 1.0);
            c.line(&[(6.0, 10.0), (14.5, 10.0)], k.ink, 1.0);
        }
        I::ExpandAll | I::CollapseAll => {
            c.boxed(1.5, 1.5, 11.0, 11.0, shade(k.face, -0.2), k.ink);
            c.boxed(5.0, 5.0, 14.5, 14.5, k.face, k.ink);
            c.line(&[(7.0, 9.75), (12.5, 9.75)], k.ink, 1.4);
            if icon == I::ExpandAll {
                c.line(&[(9.75, 7.0), (9.75, 12.5)], k.ink, 1.4);
            }
        }
        I::NewView => {
            window(c, k);
            c.disc((11.5, 11.0), 3.8, k.run);
            c.line(&[(11.5, 9.0), (11.5, 13.0)], SHADE, 1.2);
            c.line(&[(9.5, 11.0), (13.5, 11.0)], SHADE, 1.2);
        }
        I::View => {
            window(c, k);
            c.arrow((5.0, 11.0), (12.0, 11.0), k.x, 1.3, 3.0);
            c.arrow((5.0, 11.0), (5.0, 5.8), k.y, 1.3, 3.0);
        }
        I::Close => {
            c.line(&[(4.0, 4.0), (12.0, 12.0)], k.ink, 1.5);
            c.line(&[(12.0, 4.0), (4.0, 12.0)], k.ink, 1.5);
        }
        I::Pin => {
            c.closed(
                &[(5.5, 2.0), (10.5, 2.0), (10.5, 8.5), (5.5, 8.5)],
                k.ink,
                1.2,
            );
            c.line(&[(9.0, 2.0), (9.0, 8.5)], k.ink, 1.4);
            c.line(&[(3.5, 9.0), (12.5, 9.0)], k.ink, 1.4);
            c.line(&[(8.0, 9.0), (8.0, 14.5)], k.ink, 1.2);
        }
        I::Unpin => {
            c.closed(
                &[(7.5, 5.5), (14.0, 5.5), (14.0, 10.5), (7.5, 10.5)],
                k.ink,
                1.2,
            );
            c.line(&[(7.0, 3.5), (7.0, 12.5)], k.ink, 1.4);
            c.line(&[(1.5, 8.0), (7.0, 8.0)], k.ink, 1.2);
        }
        I::ChevronRight => c.line(&[(6.0, 3.5), (11.0, 8.0), (6.0, 12.5)], k.ink, 1.5),
        I::ChevronDown => c.line(&[(3.5, 6.0), (8.0, 11.0), (12.5, 6.0)], k.ink, 1.5),
    }
}
