//! Procedural mesh kit for the Tokyo-3 skyline.
//!
//! Pure CPU geometry (glam only, no GPU types) so generators stay unit
//! testable and the same code runs native and on wasm32. Everything is
//! flat-shaded: each face owns its vertices, which is what the G1 cel ramp
//! wants and keeps the hull/ink pass honest.
//!
//! The renderer (src/render/skyline.rs) turns a [Mesh] into a Blade
//! procedural model. Each vertex carries its surface class in the UV
//! channel (see [Surf]) and the shader picks a procedural look from it.

pub mod skyline;
pub mod scars;
pub mod units;

use std::collections::HashMap;

use glam::{Vec2, Vec3};

/// Surface class, encoded into UV.x as 50 + class (Kenney / mech UVs stay in
/// 0..1, so the shader can tell procedural geometry apart by UV.x >= 49.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surf {
    /// Pale armoured concrete: ribbon window bands + lit panes.
    Concrete,
    /// Cyan curtain glass: sky reflection, mullions, floor lines.
    Glass,
    /// Plain painted surface: no façade pattern (steel, far silhouettes).
    Plain,
    /// Self-lit (beacons, hazard lamps, city lights): flat emissive.
    Lamp,
    /// Unit (mech / Angel) armour: lit like a unit, never a façade.
    Unit,
}

impl Surf {
    pub fn uv_tag(self) -> f32 {
        50.0 + match self {
            Surf::Concrete => 1.0,
            Surf::Glass => 2.0,
            Surf::Plain => 3.0,
            Surf::Lamp => 4.0,
            Surf::Unit => 5.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vert {
    pub pos: Vec3,
    pub normal: Vec3,
    pub surf: Surf,
    /// 0..1 per-building random, drives window occupancy in the shader.
    pub seed: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub verts: Vec<Vert>,
    pub indices: Vec<u32>,
    /// Inverted-hull outline copy (shader flag): normals are welded-smooth.
    pub hull: bool,
}

/// Small deterministic generator (xorshift32): city layouts must be stable
/// across runs, platforms and the unit tests.
#[derive(Clone, Copy, Debug)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(2_654_435_761).wrapping_add(0x9E37_79B9) | 1)
    }
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }
    pub fn chance(&mut self, p: f32) -> bool {
        self.f() < p
    }
}

impl Mesh {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn append(&mut self, other: &Mesh) {
        let base = self.verts.len() as u32;
        self.verts.extend_from_slice(&other.verts);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// One flat quad. 'inside' is any point inside the (convex) solid; the
    /// winding is flipped when needed so the face always points away from it.
    pub fn quad(&mut self, q: [Vec3; 4], inside: Vec3, surf: Surf, seed: f32) {
        let mut n = (q[1] - q[0]).cross(q[2] - q[0]);
        if n.length_squared() < 1e-12 {
            n = (q[2] - q[0]).cross(q[3] - q[0]);
        }
        let mut q = q;
        if n.dot(q[0] - inside) < 0.0 {
            q.swap(1, 3);
            n = -n;
        }
        let normal = n.normalize_or_zero();
        let base = self.verts.len() as u32;
        for p in q {
            self.verts.push(Vert { pos: p, normal, surf, seed });
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn tri(&mut self, t: [Vec3; 3], inside: Vec3, surf: Surf, seed: f32) {
        let mut t = t;
        let mut n = (t[1] - t[0]).cross(t[2] - t[0]);
        if n.dot(t[0] - inside) < 0.0 {
            t.swap(1, 2);
            n = -n;
        }
        let normal = n.normalize_or_zero();
        let base = self.verts.len() as u32;
        for p in t {
            self.verts.push(Vert { pos: p, normal, surf, seed });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    /// Axis-aligned box from min to max corner.
    pub fn cuboid(&mut self, min: Vec3, max: Vec3, surf: Surf, seed: f32) {
        self.cuboid_faces(min, max, surf, seed, true, true);
    }

    pub fn cuboid_faces(&mut self, min: Vec3, max: Vec3, surf: Surf, seed: f32, top: bool, bottom: bool) {
        let c = (min + max) * 0.5;
        let p = |x: bool, y: bool, z: bool| {
            Vec3::new(
                if x { max.x } else { min.x },
                if y { max.y } else { min.y },
                if z { max.z } else { min.z },
            )
        };
        let faces = [
            [p(true, false, false), p(true, true, false), p(true, true, true), p(true, false, true)],
            [p(false, false, false), p(false, true, false), p(false, true, true), p(false, false, true)],
            [p(false, false, true), p(false, true, true), p(true, true, true), p(true, false, true)],
            [p(false, false, false), p(false, true, false), p(true, true, false), p(true, false, false)],
        ];
        for f in faces {
            self.quad(f, c, surf, seed);
        }
        if top {
            self.quad(
                [p(false, true, false), p(true, true, false), p(true, true, true), p(false, true, true)],
                c,
                surf,
                seed,
            );
        }
        if bottom {
            self.quad(
                [p(false, false, false), p(true, false, false), p(true, false, true), p(false, false, true)],
                c,
                surf,
                seed,
            );
        }
    }

    /// Extruded convex polygon (footprint in the XZ plane) from y0 to y1.
    pub fn prism(&mut self, poly: &[Vec2], y0: f32, y1: f32, surf: Surf, seed: f32, caps: bool) {
        let n = poly.len();
        if n < 3 {
            return;
        }
        let centroid = poly.iter().copied().sum::<Vec2>() / n as f32;
        let inside = Vec3::new(centroid.x, (y0 + y1) * 0.5, centroid.y);
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            self.quad(
                [
                    Vec3::new(a.x, y0, a.y),
                    Vec3::new(a.x, y1, a.y),
                    Vec3::new(b.x, y1, b.y),
                    Vec3::new(b.x, y0, b.y),
                ],
                inside,
                surf,
                seed,
            );
        }
        if caps {
            for i in 1..n - 1 {
                for &y in &[y0, y1] {
                    self.tri(
                        [
                            Vec3::new(poly[0].x, y, poly[0].y),
                            Vec3::new(poly[i].x, y, poly[i].y),
                            Vec3::new(poly[i + 1].x, y, poly[i + 1].y),
                        ],
                        inside,
                        surf,
                        seed,
                    );
                }
            }
        }
    }

    /// Axis-aligned rectangle footprint with its corners cut by 'cut'.
    pub fn chamfered(&mut self, min: Vec3, max: Vec3, cut: f32, surf: Surf, seed: f32) {
        let c = cut.min((max.x - min.x).min(max.z - min.z) * 0.45);
        let poly = [
            Vec2::new(min.x + c, min.z),
            Vec2::new(max.x - c, min.z),
            Vec2::new(max.x, min.z + c),
            Vec2::new(max.x, max.z - c),
            Vec2::new(max.x - c, max.z),
            Vec2::new(min.x + c, max.z),
            Vec2::new(min.x, max.z - c),
            Vec2::new(min.x, min.z + c),
        ];
        self.prism(&poly, min.y, max.y, surf, seed, true);
    }

    /// Regular n-gon cylinder standing on 'base'.
    pub fn cylinder(&mut self, base: Vec3, radius: f32, height: f32, sides: usize, surf: Surf, seed: f32) {
        let poly: Vec<Vec2> = (0..sides)
            .map(|i| {
                let a = i as f32 / sides as f32 * std::f32::consts::TAU;
                Vec2::new(base.x + radius * a.cos(), base.z + radius * a.sin())
            })
            .collect();
        self.prism(&poly, base.y, base.y + height, surf, seed, true);
    }

    /// Thin triangular beam from a to b (lattice members, cables). No end
    /// caps: they are sub-pixel at skyline distances.
    pub fn beam(&mut self, a: Vec3, b: Vec3, thick: f32, surf: Surf) {
        let d = (b - a).normalize_or_zero();
        if d == Vec3::ZERO {
            return;
        }
        let helper = if d.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let u = d.cross(helper).normalize();
        let v = d.cross(u);
        let corner = |k: usize| {
            let ang = k as f32 / 3.0 * std::f32::consts::TAU;
            (u * ang.cos() + v * ang.sin()) * thick
        };
        let mid = (a + b) * 0.5;
        for k in 0..3 {
            let (c0, c1) = (corner(k), corner((k + 1) % 3));
            self.quad([a + c0, b + c0, b + c1, a + c1], mid, surf, 0.5);
        }
    }

    /// Convex solid: the hull of 'pts' (4..~14 points), flat faces. Brute
    /// force over point triples is fine at armour-plate sizes.
    pub fn convex(&mut self, pts: &[Vec3], surf: Surf, seed: f32) {
        let n = pts.len();
        let eps = 1e-4;
        let mut seen: Vec<Vec<usize>> = Vec::new();
        for i in 0..n {
            for j in i + 1..n {
                for k in j + 1..n {
                    let mut nrm = (pts[j] - pts[i]).cross(pts[k] - pts[i]);
                    if nrm.length_squared() < 1e-10 {
                        continue;
                    }
                    nrm = nrm.normalize();
                    let d = nrm.dot(pts[i]);
                    let (mut above, mut below) = (false, false);
                    for p in pts {
                        let s = nrm.dot(*p) - d;
                        above |= s > eps;
                        below |= s < -eps;
                    }
                    if above && below {
                        continue;
                    }
                    if above {
                        nrm = -nrm; // all points on the +side: outward is -n
                    }
                    let d = nrm.dot(pts[i]);
                    let mut face: Vec<usize> = (0..n).filter(|&q| (nrm.dot(pts[q]) - d).abs() <= eps).collect();
                    face.sort_unstable();
                    if seen.contains(&face) {
                        continue;
                    }
                    seen.push(face.clone());
                    let c = face.iter().map(|&q| pts[q]).sum::<Vec3>() / face.len() as f32;
                    let u = (pts[face[0]] - c).normalize_or_zero();
                    let v = nrm.cross(u);
                    face.sort_by(|&a, &b| {
                        let ang = |q: usize| (pts[q] - c).dot(v).atan2((pts[q] - c).dot(u));
                        ang(a).partial_cmp(&ang(b)).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    let base = self.verts.len() as u32;
                    for &q in &face {
                        self.verts.push(Vert { pos: pts[q], normal: nrm, surf, seed });
                    }
                    for t in 1..face.len() as u32 - 1 {
                        self.indices.extend_from_slice(&[base, base + t, base + t + 1]);
                    }
                }
            }
        }
    }

    /// Box centred on 'c' with half extents 'h'.
    pub fn block(&mut self, c: Vec3, h: Vec3, surf: Surf, seed: f32) {
        self.cuboid(c - h, c + h, surf, seed);
    }

    /// Tapered rectangular limb from a to b; 'wa'/'wb' are half extents
    /// (side, depth) of the end sections.
    pub fn limb(&mut self, a: Vec3, b: Vec3, wa: Vec2, wb: Vec2, surf: Surf, seed: f32) {
        let axis = (b - a).normalize_or_zero();
        if axis == Vec3::ZERO {
            return;
        }
        let side = (Vec3::X - axis * axis.dot(Vec3::X)).try_normalize().unwrap_or(Vec3::Z);
        let depth = axis.cross(side);
        let mut pts = Vec::with_capacity(8);
        for (p, w) in [(a, wa), (b, wb)] {
            for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                pts.push(p + side * (sx * w.x) + depth * (sz * w.y));
            }
        }
        self.convex(&pts, surf, seed);
    }

    /// Pyramid: quad base around 'base' (half extents hu/hv along u/v) and a tip.
    pub fn spike(&mut self, base: Vec3, tip: Vec3, hu: Vec3, hv: Vec3, surf: Surf, seed: f32) {
        self.convex(&[base + hu + hv, base + hu - hv, base - hu - hv, base - hu + hv, tip], surf, seed);
    }

    /// Smooth UV sphere (cores, joints).
    pub fn sphere(&mut self, c: Vec3, r: f32, rings: usize, sectors: usize, surf: Surf, seed: f32) {
        let base = self.verts.len() as u32;
        for i in 0..=rings {
            let phi = i as f32 / rings as f32 * std::f32::consts::PI;
            for j in 0..sectors {
                let th = j as f32 / sectors as f32 * std::f32::consts::TAU;
                let n = Vec3::new(phi.sin() * th.cos(), phi.cos(), phi.sin() * th.sin());
                self.verts.push(Vert { pos: c + n * r, normal: n, surf, seed });
            }
        }
        let s = sectors as u32;
        for i in 0..rings as u32 {
            for j in 0..s {
                let (a, b) = (base + i * s + j, base + i * s + (j + 1) % s);
                let (c2, d) = (base + (i + 1) * s + j, base + (i + 1) * s + (j + 1) % s);
                self.indices.extend_from_slice(&[a, b, c2, b, d, c2]);
            }
        }
    }

    /// Per-axis stretch about the origin; normals follow the inverse scale.
    pub fn stretch(&mut self, s: Vec3) {
        for v in &mut self.verts {
            v.pos *= s;
            v.normal = (v.normal / s).normalize_or_zero();
        }
    }

    /// Round tapered tube from a to b (cone frustum with end caps).
    pub fn tube(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, sides: usize, surf: Surf, seed: f32) {
        let axis = (b - a).normalize_or_zero();
        if axis == Vec3::ZERO {
            return;
        }
        let helper = if axis.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let u = axis.cross(helper).normalize();
        let w = axis.cross(u);
        let base = self.verts.len() as u32;
        let slope = (ra - rb) / (b - a).length();
        for (end, (p, r)) in [(a, ra), (b, rb)].into_iter().enumerate() {
            let _ = end;
            for k in 0..sides {
                let th = k as f32 / sides as f32 * std::f32::consts::TAU;
                let radial = u * th.cos() + w * th.sin();
                self.verts.push(Vert { pos: p + radial * r, normal: (radial + axis * slope).normalize(), surf, seed });
            }
        }
        let s = sides as u32;
        for k in 0..s {
            let (a0, a1) = (base + k, base + (k + 1) % s);
            let (b0, b1) = (base + s + k, base + s + (k + 1) % s);
            self.indices.extend_from_slice(&[a0, b0, a1, a1, b0, b1]);
        }
        for (p, r, n) in [(a, ra, -axis), (b, rb, axis)] {
            let c = self.verts.len() as u32;
            self.verts.push(Vert { pos: p, normal: n, surf, seed });
            for k in 0..sides {
                let th = k as f32 / sides as f32 * std::f32::consts::TAU;
                self.verts.push(Vert { pos: p + (u * th.cos() + w * th.sin()) * r, normal: n, surf, seed });
            }
            for k in 0..s {
                let (i0, i1) = (c + 1 + k, c + 1 + (k + 1) % s);
                if n == axis { self.indices.extend_from_slice(&[c, i0, i1]); } else { self.indices.extend_from_slice(&[c, i1, i0]); }
            }
        }
    }

    /// Connect a sequence of closed cross-section rings (same vertex count >= 3)
    /// into a sculpted 3D loft with guaranteed outward winding.
    pub fn loft(&mut self, rings: &[Vec<Vec3>], cap_start: bool, cap_end: bool, surf: Surf, seed: f32) {
        if rings.len() < 2 {
            return;
        }
        let k = rings[0].len();
        if k < 3 || rings.iter().any(|r| r.len() != k) {
            return;
        }
        let centroids: Vec<Vec3> = rings
            .iter()
            .map(|r| r.iter().copied().sum::<Vec3>() / k as f32)
            .collect();
        for w in 0..rings.len() - 1 {
            let r0 = &rings[w];
            let r1 = &rings[w + 1];
            let inside = (centroids[w] + centroids[w + 1]) * 0.5;
            for i in 0..k {
                let j = (i + 1) % k;
                self.quad([r0[i], r0[j], r1[j], r1[i]], inside, surf, seed);
            }
        }
        if cap_start {
            let r = &rings[0];
            let c = centroids[0];
            let inside = centroids[1];
            for i in 0..k {
                let j = (i + 1) % k;
                if (r[i] - c).cross(r[j] - c).length_squared() > 1e-10 {
                    self.tri([c, r[i], r[j]], inside, surf, seed);
                }
            }
        }
        if cap_end {
            let n = rings.len() - 1;
            let r = &rings[n];
            let c = centroids[n];
            let inside = centroids[n - 1];
            for i in 0..k {
                let j = (i + 1) % k;
                if (r[i] - c).cross(r[j] - c).length_squared() > 1e-10 {
                    self.tri([c, r[i], r[j]], inside, surf, seed);
                }
            }
        }
    }

    /// Curved tapered tube along a 3D polyline of (point, radius) using
    /// parallel-transport frames so there is no twist pinch.
    pub fn tube_curve(
        &mut self,
        pts: &[(Vec3, f32)],
        sides: usize,
        cap_start: bool,
        cap_end: bool,
        surf: Surf,
        seed: f32,
    ) {
        if pts.len() < 2 || sides < 3 {
            return;
        }
        let n = pts.len();
        let mut tangents = Vec::with_capacity(n);
        for i in 0..n {
            let d = if i == 0 {
                pts[1].0 - pts[0].0
            } else if i == n - 1 {
                pts[n - 1].0 - pts[n - 2].0
            } else {
                pts[i + 1].0 - pts[i - 1].0
            };
            tangents.push(d.normalize_or_zero());
        }
        let mut t0 = tangents[0];
        if t0.length_squared() < 1e-6 {
            t0 = Vec3::Y;
        }
        let helper = if t0.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
        let mut u = t0.cross(helper).normalize();
        let mut v = t0.cross(u).normalize();
        let mut rings = Vec::with_capacity(n);
        for i in 0..n {
            let t = if tangents[i].length_squared() > 1e-6 { tangents[i] } else { t0 };
            if i > 0 {
                let rot = glam::Quat::from_rotation_arc(t0, t);
                u = (rot * u).normalize();
                v = t.cross(u).normalize();
            }
            t0 = t;
            let (center, r) = pts[i];
            let mut ring = Vec::with_capacity(sides);
            for s in 0..sides {
                let a = std::f32::consts::TAU * s as f32 / sides as f32;
                ring.push(center + (u * a.cos() + v * a.sin()) * r);
            }
            rings.push(ring);
        }
        self.loft(&rings, cap_start, cap_end, surf, seed);
    }

    /// Uniform scale about the origin (normals are unchanged).
    pub fn scale(&mut self, k: f32) {
        for v in &mut self.verts {
            v.pos *= k;
        }
    }

    /// Mirror about the plane y = c (hanging copies of upright models).
    pub fn mirror_y(&mut self, c: f32) {
        for v in &mut self.verts {
            v.pos.y = 2.0 * c - v.pos.y;
            v.normal.y = -v.normal.y;
        }
        for t in self.indices.chunks_exact_mut(3) {
            t.swap(1, 2);
        }
    }

    /// Turn inside out (a cavern wall seen from within).
    pub fn invert(&mut self) {
        for v in &mut self.verts {
            v.normal = -v.normal;
        }
        for t in self.indices.chunks_exact_mut(3) {
            t.swap(1, 2);
        }
    }

    /// Move every vertex (part-local re-centring).
    pub fn translate(&mut self, by: Vec3) {
        for v in &mut self.verts {
            v.pos += by;
        }
    }

    /// Welded, smoothed copy for the inverted-hull ink pass. Faces of a box
    /// push apart when extruded along their own normals and leave open
    /// corners; averaging by position keeps the shell closed.
    pub fn to_hull(&self) -> Mesh {
        self.to_hull_surf(Surf::Plain)
    }

    pub fn to_hull_surf(&self, surf: Surf) -> Mesh {
        let key = |p: Vec3| ((p.x * 500.0).round() as i32, (p.y * 500.0).round() as i32, (p.z * 500.0).round() as i32);
        let mut acc: HashMap<(i32, i32, i32), Vec3> = HashMap::new();
        for v in &self.verts {
            *acc.entry(key(v.pos)).or_insert(Vec3::ZERO) += v.normal;
        }
        let verts = self
            .verts
            .iter()
            .map(|v| Vert {
                normal: acc[&key(v.pos)].normalize_or_zero(),
                surf,
                ..*v
            })
            .collect();
        Mesh { verts, indices: self.indices.clone(), hull: true }
    }
}
