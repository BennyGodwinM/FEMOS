//! An incremental Delaunay tetrahedralisation (Bowyer-Watson) with exact
//! predicates, and the local reconnections used to recover a boundary and to
//! improve quality.

use sf_geom::vec::*;
use sf_geom::V3;
use std::collections::HashMap;

pub const NONE: u32 = u32::MAX;

/// The face opposite each vertex of a positive tetrahedron, turned outward.
pub const FACE: [[usize; 3]; 4] = [[1, 2, 3], [2, 0, 3], [0, 1, 3], [0, 2, 1]];

fn c3(p: V3) -> robust::Coord3D<f64> {
    robust::Coord3D {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

/// Positive when `d` is on the side of `abc` its right-hand normal points to.
pub fn orient(a: V3, b: V3, c: V3, d: V3) -> f64 {
    -robust::orient3d(c3(a), c3(b), c3(c), c3(d))
}

/// Positive when `e` is inside the sphere through a positive tetrahedron.
pub fn in_sphere(a: V3, b: V3, c: V3, d: V3, e: V3) -> f64 {
    robust::insphere(c3(a), c3(c), c3(b), c3(d), c3(e))
}

pub fn face_key(a: u32, b: u32, c: u32) -> [u32; 3] {
    let mut k = [a, b, c];
    k.sort_unstable();
    k
}

#[derive(Clone, Copy, Debug)]
pub struct Tet {
    pub v: [u32; 4],
    /// The neighbour across the face opposite each vertex.
    pub n: [u32; 4],
    pub alive: bool,
}

impl Tet {
    pub fn face(&self, i: usize) -> [u32; 3] {
        FACE[i].map(|k| self.v[k])
    }
    pub fn has(&self, v: u32) -> bool {
        self.v.contains(&v)
    }
}

pub struct Mesh {
    pub points: Vec<V3>,
    pub tets: Vec<Tet>,
    free: Vec<u32>,
    /// One tetrahedron holding each vertex.
    vertex_tet: Vec<u32>,
    mark: Vec<u32>,
    stamp: u32,
    last: u32,
    seed: u64,
}

impl Mesh {
    /// A single tetrahedron far around the box `lo`..`hi`; its corners are
    /// vertices 0 to 3.
    pub fn around(lo: V3, hi: V3) -> Mesh {
        let mid = scale(add(lo, hi), 0.5);
        let r = dist(lo, hi).max(1e-9) * 1e3;
        let corners = [
            [1.0, 1.0, 1.0],
            [1.0, -1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
        ];
        let points: Vec<V3> = corners.iter().map(|&c| add(mid, scale(c, r))).collect();
        let mut v = [0, 1, 2, 3];
        if orient(points[0], points[1], points[2], points[3]) < 0.0 {
            v.swap(0, 1);
        }
        Mesh {
            points,
            tets: vec![Tet {
                v,
                n: [NONE; 4],
                alive: true,
            }],
            free: Vec::new(),
            vertex_tet: vec![0; 4],
            mark: vec![0],
            stamp: 0,
            last: 0,
            seed: 0x2545_F491_4F6C_DD1D,
        }
    }

    pub fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    pub fn p(&self, v: u32) -> V3 {
        self.points[v as usize]
    }

    fn orient_face(&self, t: u32, i: usize, p: V3) -> f64 {
        let [a, b, c] = self.tets[t as usize].face(i).map(|v| self.p(v));
        orient(a, b, c, p)
    }

    /// The tetrahedron holding `p`; `None` when the walk fails.
    fn locate(&mut self, p: V3) -> Option<u32> {
        let mut t = self.last;
        if !self.tets.get(t as usize).is_some_and(|x| x.alive) {
            t = self.tets.iter().position(|x| x.alive)? as u32;
        }
        let limit = self.tets.len() + 64;
        for _ in 0..limit {
            let first = (self.random() % 4) as usize;
            let next = (0..4)
                .map(|k| (first + k) % 4)
                .find(|&i| self.orient_face(t, i, p) > 0.0);
            match next {
                None => return Some(t),
                Some(i) => {
                    let n = self.tets[t as usize].n[i];
                    if n == NONE {
                        return None;
                    }
                    t = n;
                }
            }
        }
        // The walk circled: look everywhere.
        (0..self.tets.len() as u32).find(|&t| {
            self.tets[t as usize].alive && (0..4).all(|i| self.orient_face(t, i, p) <= 0.0)
        })
    }

    fn sphere_holds(&self, t: u32, p: V3) -> bool {
        let [a, b, c, d] = self.tets[t as usize].v.map(|v| self.p(v));
        in_sphere(a, b, c, d, p) > 0.0
    }

    /// Adds a point. `None` when it coincides with a vertex or cannot be
    /// located; the mesh is then unchanged.
    pub fn insert(&mut self, p: V3) -> Option<u32> {
        let start = self.locate(p)?;
        if self.tets[start as usize].v.iter().any(|&v| self.p(v) == p) {
            return None;
        }
        self.stamp += 1;
        let stamp = self.stamp;
        self.mark[start as usize] = stamp;
        let mut cavity = vec![start];
        let mut k = 0;
        while k < cavity.len() {
            let t = cavity[k];
            k += 1;
            for i in 0..4 {
                let n = self.tets[t as usize].n[i];
                if n != NONE && self.mark[n as usize] != stamp {
                    // Also taken when `p` is not strictly inside the face, so
                    // that no flat or inverted tetrahedron is made.
                    if self.sphere_holds(n, p) || self.orient_face(t, i, p) >= 0.0 {
                        self.mark[n as usize] = stamp;
                        cavity.push(n);
                    }
                }
            }
        }
        // Grow until the cavity is star shaped about `p`.
        let mut k = 0;
        while k < cavity.len() {
            let t = cavity[k];
            k += 1;
            for i in 0..4 {
                let n = self.tets[t as usize].n[i];
                if n != NONE && self.mark[n as usize] != stamp && self.orient_face(t, i, p) >= 0.0 {
                    self.mark[n as usize] = stamp;
                    cavity.push(n);
                    k = 0;
                }
            }
        }
        let new = self.points.len() as u32;
        self.points.push(p);
        self.vertex_tet.push(NONE);
        let mut made = Vec::new();
        for &t in &cavity {
            let tet = self.tets[t as usize];
            for i in 0..4 {
                let n = tet.n[i];
                if n == NONE || self.mark[n as usize] != stamp {
                    let [a, b, c] = tet.face(i);
                    made.push([a, c, b, new]);
                }
            }
        }
        self.replace(&cavity, &made);
        Some(new)
    }

    /// Removes `old` and puts `new` in their place, joined to what surrounded
    /// them. Returns the new tetrahedra.
    pub fn replace(&mut self, old: &[u32], new: &[[u32; 4]]) -> Vec<u32> {
        self.stamp += 1;
        let stamp = self.stamp;
        for &t in old {
            self.mark[t as usize] = stamp;
        }
        let mut open: HashMap<[u32; 3], (u32, usize)> = HashMap::with_capacity(new.len() * 3);
        for &t in old {
            let tet = self.tets[t as usize];
            for i in 0..4 {
                let n = tet.n[i];
                if n != NONE && self.mark[n as usize] != stamp {
                    let [a, b, c] = tet.face(i);
                    if let Some(j) = self.tets[n as usize].n.iter().position(|&x| x == t) {
                        open.insert(face_key(a, b, c), (n, j));
                    }
                }
            }
        }
        for &t in old {
            self.tets[t as usize].alive = false;
            self.free.push(t);
        }
        let mut ids = Vec::with_capacity(new.len());
        for &v in new {
            let tet = Tet {
                v,
                n: [NONE; 4],
                alive: true,
            };
            let t = match self.free.pop() {
                Some(t) => {
                    self.tets[t as usize] = tet;
                    t
                }
                None => {
                    self.tets.push(tet);
                    self.mark.push(0);
                    (self.tets.len() - 1) as u32
                }
            };
            ids.push(t);
            for &x in &v {
                self.vertex_tet[x as usize] = t;
            }
            for i in 0..4 {
                let [a, b, c] = tet.face(i);
                match open.remove(&face_key(a, b, c)) {
                    Some((n, j)) => {
                        self.tets[t as usize].n[i] = n;
                        self.tets[n as usize].n[j] = t;
                    }
                    None => {
                        open.insert(face_key(a, b, c), (t, i));
                    }
                }
            }
        }
        if let Some(&t) = ids.first() {
            self.last = t;
        }
        ids
    }

    /// The tetrahedra around a vertex.
    pub fn star(&mut self, v: u32) -> Vec<u32> {
        let mut start = self.vertex_tet[v as usize];
        if !self
            .tets
            .get(start as usize)
            .is_some_and(|t| t.alive && t.has(v))
        {
            match self.tets.iter().position(|t| t.alive && t.has(v)) {
                Some(t) => start = t as u32,
                None => return Vec::new(),
            }
            self.vertex_tet[v as usize] = start;
        }
        self.stamp += 1;
        let stamp = self.stamp;
        self.mark[start as usize] = stamp;
        let mut out = vec![start];
        let mut k = 0;
        while k < out.len() {
            let tet = self.tets[out[k] as usize];
            k += 1;
            for i in 0..4 {
                let n = tet.n[i];
                if tet.v[i] != v && n != NONE && self.mark[n as usize] != stamp {
                    self.mark[n as usize] = stamp;
                    out.push(n);
                }
            }
        }
        out
    }

    /// The tetrahedra around the edge `uv` in order and the vertices around it,
    /// with `(u, v, r[i], r[i+1])` positive. `None` when the edge is absent or
    /// open. The first two items of the result are the edge as oriented.
    pub fn ring(&mut self, u: u32, v: u32) -> Option<(u32, u32, Vec<u32>, Vec<u32>)> {
        let first = self
            .star(u)
            .into_iter()
            .find(|&t| self.tets[t as usize].has(v))?;
        let t = self.tets[first as usize];
        let others: Vec<u32> = t.v.iter().copied().filter(|&x| x != u && x != v).collect();
        let (mut a, mut b) = (others[0], others[1]);
        let (mut u, mut v) = (u, v);
        if orient(self.p(u), self.p(v), self.p(a), self.p(b)) < 0.0 {
            std::mem::swap(&mut u, &mut v);
        }
        let mut tets = vec![first];
        let mut ring = vec![a];
        let mut at = first;
        loop {
            let tet = self.tets[at as usize];
            let i = tet.v.iter().position(|&x| x == a)?;
            let next = tet.n[i];
            if next == NONE || tets.len() > 64 {
                return None;
            }
            if next == first {
                break;
            }
            let c = self.tets[next as usize]
                .v
                .iter()
                .copied()
                .find(|&x| x != u && x != v && x != b)?;
            tets.push(next);
            ring.push(b);
            a = b;
            b = c;
            at = next;
        }
        Some((u, v, tets, ring))
    }
}

/// The best way to span the ring round a removed edge with triangles, each
/// giving a tetrahedron to either end. `quality` returns a negative number for
/// an unusable one. A required diagonal (ring indices) must appear.
pub fn triangulate_ring(
    mesh: &Mesh,
    u: u32,
    v: u32,
    ring: &[u32],
    required: Option<(usize, usize)>,
    quality: impl Fn(&Mesh, [u32; 4]) -> f64,
) -> Option<(f64, Vec<[u32; 4]>)> {
    let n = ring.len();
    if !(3..=12).contains(&n) {
        return None;
    }
    let shift = required.map_or(0, |r| r.0);
    let at = |i: usize| ring[(i + shift) % n];
    let split = required.map(|(a, b)| (b + n - a) % n);
    let tri = |i: usize, k: usize, j: usize| -> (f64, [[u32; 4]; 2]) {
        let t = [[at(i), at(k), at(j), v], [at(i), at(j), at(k), u]];
        let q = quality(mesh, t[0]).min(quality(mesh, t[1]));
        (q, t)
    };
    // Vertices are 0..=n with n standing for vertex 0 again.
    let mut best = vec![vec![(f64::INFINITY, 0usize); n + 1]; n + 1];
    for len in 2..n {
        for i in 0..=n - len {
            let j = i + len;
            if j >= n && i == 0 {
                continue;
            }
            let mut b = (f64::NEG_INFINITY, 0);
            for k in i + 1..j {
                let q = best[i][k].0.min(best[k][j].0).min(tri(i, k, j % n).0);
                if q > b.0 {
                    b = (q, k);
                }
            }
            best[i][j] = b;
        }
    }
    fn emit(
        i: usize,
        j: usize,
        best: &[Vec<(f64, usize)>],
        n: usize,
        tri: &dyn Fn(usize, usize, usize) -> (f64, [[u32; 4]; 2]),
        out: &mut Vec<[u32; 4]>,
    ) {
        if j < i + 2 {
            return;
        }
        let k = best[i][j].1;
        out.extend(tri(i, k, j % n).1);
        emit(i, k, best, n, tri, out);
        emit(k, j, best, n, tri, out);
    }
    let mut out = Vec::new();
    let q = match split {
        // Two polygons either side of the required diagonal.
        Some(s) if s >= 2 && s + 2 <= n => {
            let mut b = (f64::NEG_INFINITY, 0);
            for k in s + 1..n {
                let q = best[s][k].0.min(best[k][n].0).min(tri(s, k, 0).0);
                if q > b.0 {
                    b = (q, k);
                }
            }
            emit(0, s, &best, n, &tri, &mut out);
            out.extend(tri(s, b.1, 0).1);
            emit(s, b.1, &best, n, &tri, &mut out);
            emit(b.1, n, &best, n, &tri, &mut out);
            best[0][s].0.min(b.0)
        }
        Some(_) => return None,
        None => {
            // Close the polygon on the edge from vertex n-1 to vertex 0.
            let mut b = (f64::NEG_INFINITY, 0);
            for k in 1..n - 1 {
                let q = best[0][k].0.min(best[k][n - 1].0).min(tri(0, k, n - 1).0);
                if q > b.0 {
                    b = (q, k);
                }
            }
            out.extend(tri(0, b.1, n - 1).1);
            emit(0, b.1, &best, n, &tri, &mut out);
            emit(b.1, n - 1, &best, n, &tri, &mut out);
            b.0
        }
    };
    Some((q, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicates_have_the_stated_signs() {
        let (a, b, c, d) = ([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        assert!(orient(a, b, c, d) > 0.0);
        assert!(in_sphere(a, b, c, d, [0.25, 0.25, 0.25]) > 0.0);
        assert!(in_sphere(a, b, c, d, [2.0, 2.0, 2.0]) < 0.0);
    }

    #[test]
    fn points_inserted_give_a_delaunay_mesh() {
        let mut m = Mesh::around([0.0; 3], [1.0; 3]);
        // A grid, the worst case for cospherical points.
        for i in 0..5 {
            for j in 0..5 {
                for k in 0..5 {
                    let p = [f64::from(i) / 4.0, f64::from(j) / 4.0, f64::from(k) / 4.0];
                    assert!(m.insert(p).is_some());
                }
            }
        }
        for (t, tet) in m.tets.iter().enumerate() {
            if !tet.alive {
                continue;
            }
            let [a, b, c, d] = tet.v.map(|v| m.p(v));
            assert!(orient(a, b, c, d) > 0.0);
            for &n in &tet.n {
                if n != NONE {
                    assert!(m.tets[n as usize].alive);
                    assert!(m.tets[n as usize].n.contains(&(t as u32)));
                }
            }
        }
    }
}
