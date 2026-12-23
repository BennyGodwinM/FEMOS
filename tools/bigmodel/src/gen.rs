//! Parametric structured meshes. Every id is computed from grid indices, so
//! decks are streamed to disk without holding a model. Units: N, mm, t, s.

use crate::deck::{Bulk, Field, Value};
use std::f64::consts::TAU;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use Value::{Blank, Int, Real, Text};

pub struct Spec<'a> {
    pub model: &'a str,
    pub nodes: usize,
    pub format: &'a str,
    pub field: &'a str,
    pub solid: &'a str,
    pub out: &'a Path,
}

const E: f64 = 72_000.0;
const NU: f64 = 0.33;
const RHO: f64 = 2.7e-9;

pub fn generate(spec: &Spec) -> Result<(), String> {
    let field = match spec.field {
        "small" => Field::Small,
        "large" => Field::Large,
        "free" => Field::Free,
        other => return Err(format!("unknown field format \"{other}\"")),
    };
    let inp = match spec.format {
        "bdf" => false,
        "inp" => true,
        other => return Err(format!("unknown format \"{other}\"")),
    };
    let tet = match spec.solid {
        "hex8" => false,
        "tet10" => true,
        other => return Err(format!("unknown solid \"{other}\"")),
    };
    if !matches!(spec.model, "barrel" | "block") {
        return Err(format!("unknown model \"{}\"", spec.model));
    }
    let io = |e: io::Error| format!("{}: {e}", spec.out.display());
    if let Some(dir) = spec.out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let mut out = BufWriter::with_capacity(1 << 20, File::create(spec.out).map_err(io)?);
    let (nodes, elements) = match (spec.model, inp) {
        ("barrel", false) => Barrel::new(spec.nodes).bdf(&mut Bulk { out: &mut out, field }),
        ("barrel", true) => Barrel::new(spec.nodes).inp(&mut out),
        (_, false) => Block::new(spec.nodes, tet).bdf(&mut Bulk { out: &mut out, field }),
        _ => Block::new(spec.nodes, tet).inp(&mut out),
    }
    .map_err(io)?;
    out.flush().map_err(io)?;
    println!("{}: {nodes} nodes, {elements} elements", spec.out.display());
    Ok(())
}

/// Stiffened cylinder about +Z: CQUAD4 skin, bar stringers and frames, clamped
/// at z = 0, loaded through a rigid spider at z = LENGTH, internal pressure.
struct Barrel {
    /// Nodes around the circumference.
    nc: usize,
    /// Elements along the axis.
    na: usize,
}

const RADIUS: f64 = 2000.0;
const LENGTH: f64 = 6000.0;
const SKIN: f64 = 2.0;
const PRESSURE: f64 = 0.05;
const AXIAL_FORCE: f64 = 100_000.0;
const SIDE_FORCE: f64 = 50_000.0;
/// Circumferential nodes between stringers and axial stations between frames.
const STRINGER_PITCH: usize = 8;
const FRAME_PITCH: usize = 10;
/// Stringer and frame cross-sections (width, height).
const STRINGER: (f64, f64) = (4.0, 40.0);
const FRAME: (f64, f64) = (4.0, 80.0);

impl Barrel {
    fn new(target: usize) -> Barrel {
        // Roughly square elements, nc a multiple of the stringer pitch.
        let ideal = (target as f64 * TAU * RADIUS / LENGTH).sqrt();
        let nc = ((ideal / STRINGER_PITCH as f64).round() as usize).max(2) * STRINGER_PITCH;
        let na = ((target as f64 / nc as f64).round() as usize).saturating_sub(1).max(2);
        Barrel { nc, na }
    }

    /// Skin node at circumferential index `i`, axial station `j`.
    fn id(&self, i: usize, j: usize) -> usize {
        j * self.nc + i % self.nc + 1
    }

    fn skin_nodes(&self) -> usize {
        self.nc * (self.na + 1)
    }

    fn hub(&self) -> usize {
        self.skin_nodes() + 1
    }

    fn angle(&self, i: usize) -> f64 {
        TAU * i as f64 / self.nc as f64
    }

    fn xyz(&self, i: usize, j: usize) -> [f64; 3] {
        let (s, c) = self.angle(i).sin_cos();
        [RADIUS * c, RADIUS * s, LENGTH * j as f64 / self.na as f64]
    }

    fn quads(&self) -> usize {
        self.nc * self.na
    }

    fn quad(&self, i: usize, j: usize) -> [usize; 4] {
        // Normal points outwards.
        [self.id(i, j), self.id(i + 1, j), self.id(i + 1, j + 1), self.id(i, j + 1)]
    }

    fn stringers(&self) -> usize {
        self.nc / STRINGER_PITCH
    }

    /// Stations with a frame; the clamped end needs none.
    fn frames(&self) -> impl Iterator<Item = usize> + '_ {
        (1..=self.na).filter(|&j| j % FRAME_PITCH == 0 || j == self.na)
    }

    fn element_count(&self) -> usize {
        // Plus one rigid spider.
        self.quads() + self.stringers() * self.na + self.frames().count() * self.nc + 1
    }

    fn bdf<W: Write>(&self, b: &mut Bulk<W>) -> io::Result<(usize, usize)> {
        writeln!(
            b.out,
            "SOL 101\nCEND\nTITLE = STIFFENED BARREL\nSPC = 1\nLOAD = 2\nDISPLACEMENT = ALL\nSPCFORCES = ALL\nBEGIN BULK"
        )?;
        b.card("PARAM", &[Text("POST"), Int(0)])?;
        b.card("MAT1", &[Int(1), Real(E), Blank, Real(NU), Real(RHO)])?;
        b.card("PSHELL", &[Int(1), Int(1), Real(SKIN), Int(1), Blank, Int(1)])?;
        for (pid, (w, h)) in [(2, STRINGER), (3, FRAME)] {
            let (i1, i2) = (w * h * h * h / 12.0, h * w * w * w / 12.0);
            b.card("PBAR", &[Int(pid), Int(1), Real(w * h), Real(i1), Real(i2), Real((i1.min(i2)) * 4.0)])?;
        }
        for j in 0..=self.na {
            for i in 0..self.nc {
                let [x, y, z] = self.xyz(i, j);
                b.card("GRID", &[Int(self.id(i, j)), Blank, Real(x), Real(y), Real(z)])?;
            }
        }
        b.card("GRID", &[Int(self.hub()), Blank, Real(0.0), Real(0.0), Real(LENGTH)])?;

        let mut eid = 0;
        for j in 0..self.na {
            for i in 0..self.nc {
                eid += 1;
                let [a, c, d, e] = self.quad(i, j);
                b.card("CQUAD4", &[Int(eid), Int(1), Int(a), Int(c), Int(d), Int(e)])?;
            }
        }
        for k in 0..self.stringers() {
            let i = k * STRINGER_PITCH;
            let (s, c) = self.angle(i).sin_cos();
            for j in 0..self.na {
                eid += 1;
                let ends = [Int(self.id(i, j)), Int(self.id(i, j + 1))];
                b.card("CBAR", &[Int(eid), Int(2), ends[0], ends[1], Real(c), Real(s), Real(0.0)])?;
            }
        }
        for j in self.frames() {
            for i in 0..self.nc {
                eid += 1;
                let ends = [Int(self.id(i, j)), Int(self.id(i + 1, j))];
                b.card("CBAR", &[Int(eid), Int(3), ends[0], ends[1], Real(0.0), Real(0.0), Real(1.0)])?;
            }
        }
        eid += 1;
        let mut rbe = vec![Int(eid), Int(self.hub()), Int(123456)];
        rbe.extend((0..self.nc).map(|i| Int(self.id(i, self.na))));
        b.card("RBE2", &rbe)?;

        b.card("SPC1", &[Int(1), Int(123456), Int(1), Text("THRU"), Int(self.nc)])?;
        b.card("FORCE", &[Int(2), Int(self.hub()), Int(0), Real(1.0), Real(SIDE_FORCE), Real(0.0), Real(AXIAL_FORCE)])?;
        // One entry per element, as pre-processors export it.
        for element in 1..=self.quads() {
            b.card("PLOAD4", &[Int(2), Int(element), Real(PRESSURE)])?;
        }
        writeln!(b.out, "ENDDATA")?;
        Ok((self.hub(), self.element_count()))
    }

    fn inp<W: Write>(&self, o: &mut W) -> io::Result<(usize, usize)> {
        writeln!(o, "*HEADING\nstiffened barrel\n*NODE, NSET=NALL")?;
        for j in 0..=self.na {
            for i in 0..self.nc {
                let [x, y, z] = self.xyz(i, j);
                writeln!(o, "{}, {x:.6}, {y:.6}, {z:.6}", self.id(i, j))?;
            }
        }
        writeln!(o, "{}, 0.0, 0.0, {LENGTH:.1}", self.hub())?;

        let mut eid = 0;
        writeln!(o, "*ELEMENT, TYPE=S4, ELSET=ESKIN")?;
        for j in 0..self.na {
            for i in 0..self.nc {
                eid += 1;
                let [a, b, c, d] = self.quad(i, j);
                writeln!(o, "{eid}, {a}, {b}, {c}, {d}")?;
            }
        }
        for k in 0..self.stringers() {
            let i = k * STRINGER_PITCH;
            writeln!(o, "*ELEMENT, TYPE=B31, ELSET=ESTR{}", k + 1)?;
            for j in 0..self.na {
                eid += 1;
                writeln!(o, "{eid}, {}, {}", self.id(i, j), self.id(i, j + 1))?;
            }
        }
        writeln!(o, "*ELEMENT, TYPE=B31, ELSET=EFRAME")?;
        for j in self.frames() {
            for i in 0..self.nc {
                eid += 1;
                writeln!(o, "{eid}, {}, {}", self.id(i, j), self.id(i + 1, j))?;
            }
        }
        writeln!(o, "*NSET, NSET=NFIX, GENERATE\n1, {}, 1", self.nc)?;
        writeln!(o, "*NSET, NSET=NEND, GENERATE\n{}, {}, 1", self.id(0, self.na), self.skin_nodes())?;
        writeln!(o, "*MATERIAL, NAME=AL\n*ELASTIC\n{E}, {NU}\n*DENSITY\n{RHO:e}")?;
        writeln!(o, "*SHELL SECTION, ELSET=ESKIN, MATERIAL=AL\n{SKIN}")?;
        // The dimensions are (along axis 1, across); axis 1 is radial for
        // stringers and axial for frames.
        for k in 0..self.stringers() {
            let (s, c) = self.angle(k * STRINGER_PITCH).sin_cos();
            writeln!(o, "*BEAM SECTION, ELSET=ESTR{}, MATERIAL=AL, SECTION=RECT", k + 1)?;
            writeln!(o, "{}, {}\n{c:.8}, {s:.8}, 0.", STRINGER.1, STRINGER.0)?;
        }
        writeln!(o, "*BEAM SECTION, ELSET=EFRAME, MATERIAL=AL, SECTION=RECT\n{}, {}\n0., 0., 1.", FRAME.1, FRAME.0)?;
        writeln!(o, "*RIGID BODY, NSET=NEND, REF NODE={}", self.hub())?;
        writeln!(o, "*BOUNDARY\nNFIX, 1, 6")?;
        writeln!(o, "*STEP\n*STATIC")?;
        writeln!(o, "*CLOAD\n{0}, 1, {SIDE_FORCE}\n{0}, 3, {AXIAL_FORCE}", self.hub())?;
        writeln!(o, "*DLOAD\nESKIN, P, {PRESSURE}")?;
        writeln!(o, "*NODE FILE\nU\n*EL FILE\nS\n*END STEP")?;
        Ok((self.hub(), self.element_count()))
    }
}

/// Cantilever block, 4:1:1 along X, clamped at x = 0 and loaded at the far end.
struct Block {
    /// Cells along x, y and z.
    cells: [usize; 3],
    /// Ten-node tetrahedra (six to a cell) instead of one eight-node hexahedron.
    tet: bool,
}

const BLOCK: [f64; 3] = [400.0, 100.0, 100.0];
const TIP_FORCE: f64 = 10_000.0;

impl Block {
    fn new(target: usize, tet: bool) -> Block {
        // Grid points per direction: 4n, n, n with n^3 = target / 4.
        let n = (target as f64 / 4.0).cbrt();
        let step = if tet { 2.0 } else { 1.0 };
        let cells = |points: f64| (((points - 1.0) / step).round() as usize).max(1);
        let across = cells(n);
        Block { cells: [cells(4.0 * n), across, across], tet }
    }

    /// Grid points per cell edge.
    fn order(&self) -> usize {
        if self.tet {
            2
        } else {
            1
        }
    }

    fn points(&self) -> [usize; 3] {
        self.cells.map(|c| c * self.order() + 1)
    }

    fn id(&self, p: [usize; 3]) -> usize {
        let n = self.points();
        p[0] + n[0] * (p[1] + n[1] * p[2]) + 1
    }

    fn node_count(&self) -> usize {
        self.points().iter().product()
    }

    fn element_count(&self) -> usize {
        self.cells.iter().product::<usize>() * if self.tet { 6 } else { 1 }
    }

    fn for_nodes(&self, mut f: impl FnMut(usize, [usize; 3], [f64; 3]) -> io::Result<()>) -> io::Result<()> {
        let n = self.points();
        for k in 0..n[2] {
            for j in 0..n[1] {
                for i in 0..n[0] {
                    let p = [i, j, k];
                    let xyz = [0, 1, 2].map(|a| BLOCK[a] * p[a] as f64 / (n[a] - 1) as f64);
                    f(self.id(p), p, xyz)?;
                }
            }
        }
        Ok(())
    }

    /// Calls `f` with each element's id and nodes (Nastran and Abaqus order
    /// agree for these two types).
    fn for_elements(&self, mut f: impl FnMut(usize, &[usize]) -> io::Result<()>) -> io::Result<()> {
        let mut eid = 0;
        for k in 0..self.cells[2] {
            for j in 0..self.cells[1] {
                for i in 0..self.cells[0] {
                    let base = [i, j, k].map(|c| c * self.order());
                    // Point at `u` half... grid steps from the cell corner.
                    let at = |u: [usize; 3]| self.id([base[0] + u[0], base[1] + u[1], base[2] + u[2]]);
                    if !self.tet {
                        eid += 1;
                        let ring = [[0, 0], [1, 0], [1, 1], [0, 1]];
                        let nodes: [usize; 8] = std::array::from_fn(|n| at([ring[n % 4][0], ring[n % 4][1], n / 4]));
                        f(eid, &nodes)?;
                        continue;
                    }
                    // Kuhn split: one tetrahedron per order of walking the axes.
                    for (axes, odd) in [
                        ([0, 1, 2], false),
                        ([1, 2, 0], false),
                        ([2, 0, 1], false),
                        ([0, 2, 1], true),
                        ([2, 1, 0], true),
                        ([1, 0, 2], true),
                    ] {
                        let mut c = [[0usize; 3]; 4];
                        c[1][axes[0]] = 1;
                        c[2][axes[0]] = 1;
                        c[2][axes[1]] = 1;
                        c[3] = [1, 1, 1];
                        if odd {
                            c.swap(1, 2);
                        }
                        let corner = |n: usize| at(c[n].map(|v| 2 * v));
                        let mid = |a: usize, b: usize| at([0, 1, 2].map(|d| c[a][d] + c[b][d]));
                        eid += 1;
                        f(
                            eid,
                            &[
                                corner(0),
                                corner(1),
                                corner(2),
                                corner(3),
                                mid(0, 1),
                                mid(1, 2),
                                mid(2, 0),
                                mid(0, 3),
                                mid(1, 3),
                                mid(2, 3),
                            ],
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Node ids of the face at the given x grid index.
    fn face(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let n = self.points();
        (0..n[2]).flat_map(move |k| (0..n[1]).map(move |j| self.id([i, j, k])))
    }

    fn tip_load(&self) -> f64 {
        TIP_FORCE / (self.points()[1] * self.points()[2]) as f64
    }

    fn bdf<W: Write>(&self, b: &mut Bulk<W>) -> io::Result<(usize, usize)> {
        writeln!(b.out, "SOL 101\nCEND\nTITLE = SOLID BLOCK\nSPC = 1\nLOAD = 2\nDISPLACEMENT = ALL\nBEGIN BULK")?;
        b.card("MAT1", &[Int(1), Real(E), Blank, Real(NU), Real(RHO)])?;
        // MYSTRAN wants IN on the 8-node hexa and rejects it on the 10-node tetra.
        b.card("PSOLID", &[Int(1), Int(1), Blank, if self.tet { Blank } else { Int(2) }])?;
        self.for_nodes(|id, _, [x, y, z]| b.card("GRID", &[Int(id), Blank, Real(x), Real(y), Real(z)]))?;
        let name = if self.tet { "CTETRA" } else { "CHEXA" };
        let mut card = Vec::with_capacity(12);
        self.for_elements(|eid, nodes| {
            card.clear();
            card.extend([Int(eid), Int(1)]);
            card.extend(nodes.iter().map(|&n| Int(n)));
            b.card(name, &card)
        })?;
        for node in self.face(0) {
            b.card("SPC1", &[Int(1), Int(123), Int(node)])?;
        }
        for node in self.face(self.points()[0] - 1) {
            b.card("FORCE", &[Int(2), Int(node), Int(0), Real(self.tip_load()), Real(0.0), Real(0.0), Real(-1.0)])?;
        }
        writeln!(b.out, "ENDDATA")?;
        Ok((self.node_count(), self.element_count()))
    }

    fn inp<W: Write>(&self, o: &mut W) -> io::Result<(usize, usize)> {
        writeln!(o, "*HEADING\nsolid block\n*NODE, NSET=NALL")?;
        self.for_nodes(|id, _, [x, y, z]| writeln!(o, "{id}, {x:.6}, {y:.6}, {z:.6}"))?;
        writeln!(o, "*ELEMENT, TYPE={}, ELSET=ESOLID", if self.tet { "C3D10" } else { "C3D8" })?;
        self.for_elements(|eid, nodes| {
            write!(o, "{eid}")?;
            for n in nodes {
                write!(o, ", {n}")?;
            }
            writeln!(o)
        })?;
        for (name, i) in [("NFIX", 0), ("NTIP", self.points()[0] - 1)] {
            writeln!(o, "*NSET, NSET={name}")?;
            for node in self.face(i) {
                writeln!(o, "{node},")?;
            }
        }
        writeln!(o, "*MATERIAL, NAME=AL\n*ELASTIC\n{E}, {NU}\n*DENSITY\n{RHO:e}")?;
        writeln!(o, "*SOLID SECTION, ELSET=ESOLID, MATERIAL=AL")?;
        writeln!(o, "*BOUNDARY\nNFIX, 1, 3")?;
        writeln!(o, "*STEP\n*STATIC\n*CLOAD\nNTIP, 3, {:.8}", -self.tip_load())?;
        writeln!(o, "*NODE FILE\nU\n*EL FILE\nS\n*END STEP")?;
        Ok((self.node_count(), self.element_count()))
    }
}
