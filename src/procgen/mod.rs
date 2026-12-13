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
}

impl Surf {
    pub fn uv_tag(self) -> f32 {
        50.0 + match self {
            Surf::Concrete => 1.0,
            Surf::Glass => 2.0,
            Surf::Plain => 3.0,
            Surf::Lamp => 4.0,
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
    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next_u32() as usize) % items.len()]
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

    /// Welded, smoothed copy for the inverted-hull ink pass. Faces of a box
    /// push apart when extruded along their own normals and leave open
    /// corners; averaging by position keeps the shell closed.
    pub fn to_hull(&self) -> Mesh {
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
                surf: Surf::Plain,
                ..*v
            })
            .collect();
        Mesh { verts, indices: self.indices.clone(), hull: true }
    }
}
