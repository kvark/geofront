//! Procedural 3D units (Evas and Angels), shared by every view.
//!
//! Each unit is a small hierarchy of rigid parts (pelvis -> torso -> head /
//! arms / legs for humanoids; segmented spine -> winged head -> whips and
//! ventral fins for Splinter). Parts are authored from sculpted lofts, curved
//! tubes, ellipsoids and bevelled plates with per-unit Evangelion palettes,
//! procedural surface-grain seeds (for raster.wgsl) and baked ink hulls.

use std::f32::consts::{PI, TAU};

use glam::{Quat, Vec3};

use super::skyline::MatSpec;
use super::{Mesh, Surf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnitKind {
    Coil,
    Bastion,
    Mass,
    Splinter,
}

pub const KINDS: [UnitKind; 4] = [UnitKind::Coil, UnitKind::Bastion, UnitKind::Mass, UnitKind::Splinter];

impl UnitKind {
    pub fn name(self) -> &'static str {
        match self {
            UnitKind::Coil => "coil",
            UnitKind::Bastion => "bastion",
            UnitKind::Mass => "mass",
            UnitKind::Splinter => "splinter",
        }
    }

    pub fn is_angel(self) -> bool {
        matches!(self, UnitKind::Mass | UnitKind::Splinter)
    }
}

/// Material layer within a unit part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UL {
    /// Primary painted armour (Evas) or shoulder/dorsal carapace (Angels).
    Plate,
    /// Secondary trim armour, chest/collar/pylon caps, or dark hollows.
    Plate2,
    /// High-contrast unit accent stripes (lime on Coil, orange on Bastion, magenta on Splinter).
    Accent,
    /// Ribbed dark under-suit, inner joints, spine & neck rings.
    Dark,
    /// Organic Angel hide / glossy chitin.
    Hide,
    /// Angel ivory bone (Sachiel bird-skull mask, ribs, claws; Shamshel spine & eye rings).
    Bone,
    /// Emissive armour slits / entry-plug indicators.
    Glow,
    /// Glowing optics / eyes.
    Eye,
    /// Angel S2 core sphere.
    Core,
    /// Soft core corona.
    Corona,
    /// Specular hot glint on cores & whip filaments.
    CoreHot,
    /// Ribbed Evangelion umbilical power cable.
    Cable,
    /// Shamshel luminous plasma energy whips.
    Whip,
    /// Baked inverted-hull cel ink outline.
    Ink,
}

const ALL_UL: [UL; 14] = [
    UL::Plate, UL::Plate2, UL::Accent, UL::Dark, UL::Hide, UL::Bone,
    UL::Glow, UL::Eye, UL::Core, UL::Corona, UL::CoreHot, UL::Cable, UL::Whip, UL::Ink,
];

impl UL {
    fn idx(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            UL::Plate => "plate",
            UL::Plate2 => "plate2",
            UL::Accent => "accent",
            UL::Dark => "dark",
            UL::Hide => "hide",
            UL::Bone => "bone",
            UL::Glow => "glow",
            UL::Eye => "eye",
            UL::Core => "core",
            UL::Corona => "corona",
            UL::CoreHot => "core-hot",
            UL::Cable => "cable",
            UL::Whip => "whip",
            UL::Ink => "ink",
        }
    }

    /// Procedural surface-grain class encoded into Vert.seed for raster.wgsl:
    /// 0.1 = Eva armor plate, 0.3 = ribbed under-suit/cable, 0.5 = organic hide,
    /// 0.7 = ivory bone, 0.9 = pure emissive (un-patterned).
    fn grain_seed(self, kind: UnitKind) -> f32 {
        match self {
            UL::Plate | UL::Plate2 | UL::Accent => {
                if kind.is_angel() { 0.5 } else { 0.1 }
            }
            UL::Dark | UL::Cable => 0.3,
            UL::Hide => 0.5,
            UL::Bone => 0.7,
            UL::Glow | UL::Eye | UL::Core | UL::Corona | UL::CoreHot | UL::Whip | UL::Ink => 0.9,
        }
    }

    pub fn spec(self, kind: UnitKind) -> MatSpec {
        let m = |color: [f32; 3], metalness: f32, roughness: f32, emissive: [f32; 3]| MatSpec {
            color: [color[0], color[1], color[2], 1.0],
            metalness,
            roughness,
            emissive,
        };
        match (self, kind) {
            // --- Coil (Eva Unit-01: violet-purple, obsidian trim, electric lime, gold eyes)
            (UL::Plate, UnitKind::Coil) => m([0.40, 0.21, 0.62], 0.26, 0.36, [0.0; 3]),
            (UL::Plate2, UnitKind::Coil) => m([0.19, 0.12, 0.30], 0.30, 0.42, [0.0; 3]),
            (UL::Accent, UnitKind::Coil) => m([0.48, 0.94, 0.28], 0.12, 0.34, [0.08, 0.18, 0.04]),
            (UL::Glow, UnitKind::Coil) => m([0.58, 1.0, 0.36], 0.0, 0.4, [0.75, 1.65, 0.42]),
            (UL::Eye, UnitKind::Coil) => m([1.0, 0.96, 0.48], 0.0, 0.3, [1.85, 1.65, 0.55]),
            (UL::Cable, UnitKind::Coil) => m([0.96, 0.58, 0.14], 0.12, 0.52, [0.06, 0.03, 0.0]),

            // --- Bastion (Eva Unit-00: NERV ceramic white, cobalt blue, safety orange, amber optics)
            (UL::Plate, UnitKind::Bastion) => m([0.86, 0.89, 0.94], 0.22, 0.34, [0.0; 3]),
            (UL::Plate2, UnitKind::Bastion) => m([0.19, 0.38, 0.80], 0.28, 0.38, [0.0; 3]),
            (UL::Accent, UnitKind::Bastion) => m([0.98, 0.54, 0.14], 0.14, 0.36, [0.14, 0.06, 0.01]),
            (UL::Glow, UnitKind::Bastion) => m([0.36, 0.86, 1.0], 0.0, 0.35, [0.45, 1.25, 1.65]),
            (UL::Eye, UnitKind::Bastion) => m([1.0, 0.60, 0.18], 0.0, 0.3, [2.0, 1.0, 0.28]),
            (UL::Cable, UnitKind::Bastion) => m([0.94, 0.72, 0.16], 0.12, 0.52, [0.05, 0.03, 0.0]),

            // --- Mass (Sachiel: charcoal-slate sinew, plum-slate humps, warm ivory bone, ruby core)
            (UL::Hide, UnitKind::Mass) => m([0.24, 0.25, 0.31], 0.05, 0.64, [0.0; 3]),
            (UL::Plate, UnitKind::Mass) => m([0.33, 0.30, 0.40], 0.08, 0.54, [0.0; 3]),
            (UL::Plate2, UnitKind::Mass) => m([0.07, 0.05, 0.08], 0.04, 0.78, [0.0; 3]),
            (UL::Accent, UnitKind::Mass) => m([0.62, 0.16, 0.20], 0.05, 0.55, [0.12, 0.02, 0.03]),
            (UL::Bone, UnitKind::Mass) => m([0.95, 0.91, 0.81], 0.04, 0.50, [0.0; 3]),
            (UL::Eye, UnitKind::Mass) => m([1.0, 0.36, 0.18], 0.0, 0.3, [1.5, 0.35, 0.15]),

            // --- Splinter (Shamshel: glossy burgundy chitin, wine underside, cream bone ribs, pink plasma whips)
            (UL::Hide, UnitKind::Splinter) => m([0.56, 0.09, 0.26], 0.14, 0.36, [0.0; 3]),
            (UL::Plate, UnitKind::Splinter) => m([0.44, 0.07, 0.22], 0.16, 0.38, [0.0; 3]),
            (UL::Plate2, UnitKind::Splinter) => m([0.24, 0.04, 0.14], 0.10, 0.46, [0.0; 3]),
            (UL::Accent, UnitKind::Splinter) => m([0.92, 0.24, 0.56], 0.06, 0.36, [0.42, 0.08, 0.24]),
            (UL::Bone, UnitKind::Splinter) => m([0.96, 0.90, 0.79], 0.05, 0.46, [0.0; 3]),
            (UL::Eye, UnitKind::Splinter) => m([1.0, 0.46, 0.88], 0.0, 0.3, [1.6, 0.45, 1.25]),

            // --- Shared defaults
            (UL::Dark, _) => m([0.11, 0.12, 0.17], 0.18, 0.62, [0.0; 3]),
            (UL::Hide, _) => m([0.28, 0.28, 0.34], 0.06, 0.60, [0.0; 3]),
            (UL::Bone, _) => m([0.94, 0.90, 0.80], 0.04, 0.50, [0.0; 3]),
            (UL::Glow, _) => m([0.5, 0.95, 1.0], 0.0, 0.4, [0.5, 1.1, 1.4]),
            (UL::Cable, _) => m([0.92, 0.58, 0.14], 0.12, 0.52, [0.0; 3]),
            // Flat self-lit draws (see is_flat_emissive_draw in raster.wgsl).
            (UL::Core, _) => m([0.98, 0.08, 0.12], 0.0, 0.15, [1.85, 0.12, 0.14]),
            (UL::Corona, _) => m([0.96, 0.18, 0.24], 0.0, 0.4, [1.1, 0.14, 0.18]),
            (UL::CoreHot, _) => m([1.0, 0.94, 0.92], 0.0, 0.1, [2.2, 1.85, 1.85]),
            (UL::Whip, _) => m([1.0, 0.56, 0.96], 0.0, 0.2, [1.85, 0.72, 1.75]),
            (UL::Ink, _) => m([0.04, 0.03, 0.06], 0.0, 1.0, [0.0; 3]),
        }
    }

    fn inked(self) -> bool {
        !matches!(self, UL::Glow | UL::Eye | UL::Corona | UL::CoreHot | UL::Whip | UL::Ink)
    }
}

/// Geometry of one rigid part split by material layer.
#[derive(Clone, Debug)]
pub struct UnitSet {
    kind: UnitKind,
    meshes: [Mesh; 14],
}

impl UnitSet {
    pub fn new(kind: UnitKind) -> Self {
        let mut meshes = std::array::from_fn(|_| Mesh::default());
        meshes[UL::Ink.idx()].hull = true;
        Self { kind, meshes }
    }

    pub fn get(&self, l: UL) -> &Mesh {
        &self.meshes[l.idx()]
    }

    pub fn layers(&self) -> impl Iterator<Item = (UL, &Mesh)> {
        ALL_UL.into_iter().filter_map(|l| {
            let m = &self.meshes[l.idx()];
            (!m.is_empty()).then_some((l, m))
        })
    }

    pub fn triangle_count(&self) -> usize {
        self.meshes.iter().map(Mesh::triangle_count).sum()
    }

    fn translate(&mut self, by: Vec3) {
        for m in &mut self.meshes {
            m.translate(by);
        }
    }

    fn scale(&mut self, k: f32) {
        for m in &mut self.meshes {
            m.scale(k);
        }
    }

    /// Populate UL::Ink from the inked layers' welded, smoothed normals.
    fn bake_hull(&mut self) {
        let mut all = Mesh::default();
        for l in ALL_UL {
            if l.inked() {
                all.append(&self.meshes[l.idx()]);
            }
        }
        if !all.is_empty() {
            self.meshes[UL::Ink.idx()] = all.to_hull_surf(Surf::Unit);
        }
    }

    /// Average vertex normals by position on an organic/sculpted layer so
    /// cel bands wrap cleanly across lofts and curved tubes.
    fn smooth(&mut self, l: UL) {
        let m = &mut self.meshes[l.idx()];
        if m.verts.is_empty() {
            return;
        }
        let h = m.to_hull_surf(Surf::Unit);
        for (v, hv) in m.verts.iter_mut().zip(h.verts) {
            if hv.normal.length_squared() > 1e-6 {
                v.normal = hv.normal;
            }
        }
    }

    fn seed(&self, l: UL) -> f32 {
        l.grain_seed(self.kind)
    }

    fn block(&mut self, l: UL, c: Vec3, half: Vec3) {
        let seed = self.seed(l);
        self.meshes[l.idx()].block(c, half, Surf::Unit, seed);
    }

    fn convex(&mut self, l: UL, pts: &[Vec3]) {
        let seed = self.seed(l);
        self.meshes[l.idx()].convex(pts, Surf::Unit, seed);
    }

    fn loft(&mut self, l: UL, rings: &[Vec<Vec3>], cap_start: bool, cap_end: bool) {
        let seed = self.seed(l);
        self.meshes[l.idx()].loft(rings, cap_start, cap_end, Surf::Unit, seed);
    }

    fn tube_curve(&mut self, l: UL, pts: &[(Vec3, f32)], sides: usize, cap_start: bool, cap_end: bool) {
        let seed = self.seed(l);
        self.meshes[l.idx()].tube_curve(pts, sides, cap_start, cap_end, Surf::Unit, seed);
    }

    /// Four-sided blade / horn / claw tapering to a sharp point.
    fn spike(&mut self, l: UL, base: Vec3, tip: Vec3, u: Vec3, v_ax: Vec3) {
        self.convex(l, &[base + u, base - u, base + v_ax, base - v_ax, tip]);
    }

    fn ball(&mut self, l: UL, c: Vec3, r: f32) {
        let seed = self.seed(l);
        self.meshes[l.idx()].sphere(c, r, 7, 10, Surf::Unit, seed);
    }

    fn ellipsoid(&mut self, l: UL, c: Vec3, radii: Vec3) {
        let seed = self.seed(l);
        let mut m = Mesh::default();
        m.sphere(Vec3::ZERO, 1.0, 7, 12, Surf::Unit, seed);
        m.stretch(radii);
        m.translate(c);
        self.meshes[l.idx()].append(&m);
    }

    fn tube(&mut self, l: UL, a: Vec3, b: Vec3, ra: f32, rb: f32) {
        let seed = self.seed(l);
        self.meshes[l.idx()].tube(a, b, ra, rb, 8, Surf::Unit, seed);
    }

    /// Glowing crimson S2 core sphere with specular hot glint.
    fn core_clean(&mut self, c: Vec3, r: f32) {
        self.ball(UL::Core, c, r);
        self.ball(UL::CoreHot, c + v(-0.36, 0.44, 0.82).normalize() * r * 0.94, r * 0.19);
    }
}

/// Build an elliptical ring in the XZ plane at height y, centered at (cx, y, cz).
fn xz_ring(cx: f32, y: f32, cz: f32, rx: f32, rz: f32, n: usize) -> Vec<Vec3> {
    (0..n)
        .map(|i| {
            let a = TAU * i as f32 / n as f32;
            v(cx + a.cos() * rx, y, cz + a.sin() * rz)
        })
        .collect()
}

/// Build an elliptical ring in the XY plane at depth z, centered at (cx, cy, z).
fn xy_ring(cx: f32, cy: f32, z: f32, rx: f32, ry: f32, n: usize) -> Vec<Vec3> {
    (0..n)
        .map(|i| {
            let a = TAU * i as f32 / n as f32;
            v(cx + a.cos() * rx, cy + a.sin() * ry, z)
        })
        .collect()
}

/// One rigid part: its own model, pivot offset from the parent and rest turn.
#[derive(Clone, Debug)]
pub struct PartDef {
    pub name: &'static str,
    pub parent: Option<usize>,
    /// Pivot position in the parent's frame (unit space for root parts).
    pub offset: Vec3,
    pub rest: Quat,
    pub set: UnitSet,
}

#[derive(Clone, Debug)]
pub struct Rig {
    pub parts: Vec<PartDef>,
}

impl Rig {
    fn scaled(mut self, k: f32) -> Self {
        for p in &mut self.parts {
            p.offset *= k;
            p.set.scale(k);
        }
        self
    }

    pub fn triangle_count(&self) -> usize {
        self.parts.iter().map(|p| p.set.triangle_count()).sum()
    }
}

struct B {
    kind: UnitKind,
    parts: Vec<PartDef>,
    pivots: Vec<Vec3>,
}

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}
fn rx(a: f32) -> Quat {
    Quat::from_rotation_x(a)
}
fn ry(a: f32) -> Quat {
    Quat::from_rotation_y(a)
}
fn rz(a: f32) -> Quat {
    Quat::from_rotation_z(a)
}

impl B {
    fn new(kind: UnitKind) -> Self {
        Self { kind, parts: Vec::new(), pivots: Vec::new() }
    }

    /// Author in unit space; the part is re-centred on 'pivot'.
    fn abs(&mut self, name: &'static str, parent: Option<usize>, pivot: Vec3, rest: Quat, f: impl FnOnce(&mut UnitSet)) -> usize {
        let mut s = UnitSet::new(self.kind);
        f(&mut s);
        s.translate(-pivot);
        s.bake_hull();
        let pp = parent.map(|p| self.pivots[p]).unwrap_or(Vec3::ZERO);
        self.parts.push(PartDef { name, parent, offset: pivot - pp, rest, set: s });
        self.pivots.push(pivot);
        self.parts.len() - 1
    }

    /// Author in the part's own frame at an explicit parent offset.
    fn local(&mut self, name: &'static str, parent: Option<usize>, offset: Vec3, rest: Quat, f: impl FnOnce(&mut UnitSet)) -> usize {
        let mut s = UnitSet::new(self.kind);
        f(&mut s);
        s.bake_hull();
        self.parts.push(PartDef { name, parent, offset, rest, set: s });
        self.pivots.push(Vec3::ZERO);
        self.parts.len() - 1
    }
}

// Part indices shared by the two humanoid rigs.
pub const H_PELVIS: usize = 0;
pub const H_TORSO: usize = 1;
pub const H_HEAD: usize = 2;
pub const H_ARM_L: usize = 3; // upper; lower is +1
pub const H_ARM_R: usize = 5;
pub const H_LEG_L: usize = 7;
pub const H_LEG_R: usize = 9;

// ---------------------------------------------------------------- Eva (Coil & Bastion)

fn eva(kind: UnitKind) -> Rig {
    let bastion = kind == UnitKind::Bastion;
    let mut b = B::new(kind);

    // 0: Pelvis — narrow Evangelion hip girdle with bevelled skirt plates & hip ball joints.
    let pel = b.abs("pelvis", None, v(0.0, 1.72, 0.0), Quat::IDENTITY, |s| {
        s.loft(UL::Plate2, &[
            xz_ring(0.0, 1.54, 0.0, 0.14, 0.11, 8),
            xz_ring(0.0, 1.70, 0.0, 0.21, 0.15, 8),
            xz_ring(0.0, 1.84, 0.0, 0.17, 0.13, 8),
        ], true, true);
        // Front codpiece & rear sacral plate.
        s.convex(UL::Plate, &[
            v(-0.10, 1.82, 0.13), v(0.10, 1.82, 0.13),
            v(-0.07, 1.50, 0.16), v(0.07, 1.50, 0.16),
            v(0.0, 1.74, 0.22), v(0.0, 1.56, 0.19),
        ]);
        s.block(UL::Accent, v(0.0, 1.74, 0.19), v(0.055, 0.032, 0.025));
        for sx in [-1.0f32, 1.0] {
            s.ball(UL::Dark, v(sx * 0.16, 1.62, 0.0), 0.105);
            // Swept hip armour skirt plates.
            s.convex(UL::Plate, &[
                v(sx * 0.17, 1.84, -0.15), v(sx * 0.17, 1.84, 0.15),
                v(sx * 0.30, 1.68, -0.14), v(sx * 0.30, 1.68, 0.14),
                v(sx * 0.24, 1.46, -0.10), v(sx * 0.24, 1.46, 0.10),
            ]);
            s.block(UL::Accent, v(sx * 0.285, 1.68, 0.0), v(0.014, 0.06, 0.11));
        }
        s.smooth(UL::Plate2);
    });

    // 1: Torso — wasp waist with 4 segmented ab bands, hunched ribcage, twin shoulder pylons,
    // articulated dorsal spine, umbilical-cable socket & curved ribbed power cable.
    let torso = b.abs("torso", Some(pel), v(0.0, 1.94, 0.0), rx(0.32), |s| {
        // Inner ribbed dark core of the waist & chest.
        s.loft(UL::Dark, &[
            xz_ring(0.0, 1.82, 0.0, 0.125, 0.10, 8),
            xz_ring(0.0, 2.08, 0.0, 0.12, 0.10, 8),
            xz_ring(0.0, 2.34, 0.01, 0.17, 0.13, 8),
            xz_ring(0.0, 2.74, -0.02, 0.22, 0.15, 8),
        ], true, true);

        // 4 overlapping Evangelion abdominal armor bands.
        for i in 0..4 {
            let y0 = 1.86 + i as f32 * 0.115;
            let t = i as f32 / 3.0;
            let rx_w = 0.14 + t * 0.045;
            let rz_w = 0.115 + t * 0.03;
            let layer = if i % 2 == 0 { UL::Plate } else { UL::Plate2 };
            s.loft(layer, &[
                xz_ring(0.0, y0, 0.01, rx_w * 0.96, rz_w * 0.96, 8),
                xz_ring(0.0, y0 + 0.085, 0.015, rx_w, rz_w, 8),
            ], true, true);
            if i == 1 || i == 3 {
                s.block(UL::Accent, v(0.0, y0 + 0.04, rz_w + 0.012), v(0.075, 0.018, 0.014));
            }
        }

        // Broad, deep sculpted ribcage & hunched upper chest carapace.
        s.loft(UL::Plate, &[
            xz_ring(0.0, 2.28, 0.01, 0.23, 0.18, 10),
            xz_ring(0.0, 2.52, 0.03, 0.33, 0.25, 10),
            xz_ring(0.0, 2.78, 0.00, 0.39, 0.27, 10),
            xz_ring(0.0, 2.96, -0.04, 0.30, 0.22, 10),
        ], true, true);

        // Deep layered V-shaped pectoral armour plates (front chest).
        for sx in [-1.0f32, 1.0] {
            s.convex(UL::Plate2, &[
                v(sx * 0.04, 2.34, 0.18), v(sx * 0.28, 2.42, 0.17),
                v(sx * 0.05, 2.88, 0.26), v(sx * 0.37, 2.84, 0.23),
                v(sx * 0.04, 2.38, 0.27), v(sx * 0.26, 2.48, 0.26),
                v(sx * 0.05, 2.84, 0.34), v(sx * 0.34, 2.80, 0.30),
            ]);
            // Iconic diagonal chest accent stripe.
            s.convex(UL::Accent, &[
                v(sx * 0.07, 2.56, 0.300), v(sx * 0.31, 2.74, 0.292),
                v(sx * 0.07, 2.64, 0.316), v(sx * 0.31, 2.82, 0.304),
                v(sx * 0.07, 2.56, 0.26), v(sx * 0.31, 2.74, 0.25),
            ]);
            // Broad clavicle collar guards rising beside the neck.
            s.convex(UL::Plate, &[
                v(sx * 0.11, 2.88, -0.14), v(sx * 0.11, 2.88, 0.22),
                v(sx * 0.28, 2.98, -0.16), v(sx * 0.28, 2.98, 0.18),
                v(sx * 0.17, 3.16, -0.08), v(sx * 0.17, 3.12, 0.15),
            ]);
        }
        // Central glowing sternum indicator.
        s.block(UL::Glow, v(0.0, 2.64, 0.325), v(0.028, 0.17, 0.016));

        // Hunched dorsal spine — 6 overlapping vertebral armor plates & entry-plug hatch.
        for i in 0..6 {
            let t = i as f32 / 5.0;
            let y = 2.02 + t * 0.94;
            let z = -0.15 - (t * PI).sin() * 0.15 - t * 0.08;
            let w = 0.075 + (t * PI).sin() * 0.045;
            s.convex(UL::Plate2, &[
                v(-w, y - 0.05, z + 0.04), v(w, y - 0.05, z + 0.04),
                v(-w * 0.85, y + 0.07, z + 0.03), v(w * 0.85, y + 0.07, z + 0.03),
                v(0.0, y + 0.03, z - 0.09), v(0.0, y - 0.06, z - 0.06),
            ]);
        }
        // Upper-back entry-plug housing.
        s.convex(UL::Plate, &[
            v(-0.14, 2.74, -0.22), v(0.14, 2.74, -0.22),
            v(-0.11, 3.10, -0.34), v(0.11, 3.10, -0.34),
            v(-0.17, 2.94, -0.16), v(0.17, 2.94, -0.16),
            v(-0.09, 3.12, -0.22), v(0.09, 3.12, -0.22),
        ]);
        s.block(UL::Accent, v(0.0, 2.94, -0.305), v(0.05, 0.12, 0.015));

        // Umbilical-cable socket on the mid-back + locking collar + curved ribbed power cable.
        s.tube(UL::Dark, v(0.0, 2.48, -0.20), v(0.0, 2.46, -0.37), 0.105, 0.088);
        s.tube(UL::Plate2, v(0.0, 2.48, -0.24), v(0.0, 2.47, -0.33), 0.125, 0.115);
        s.block(UL::Glow, v(0.0, 2.47, -0.365), v(0.045, 0.045, 0.012));
        s.tube_curve(
            UL::Cable,
            &[
                (v(0.0, 2.46, -0.35), 0.058),
                (v(0.0, 2.42, -0.50), 0.052),
                (v(-0.03, 2.26, -0.62), 0.048),
                (v(-0.07, 1.98, -0.68), 0.046),
                (v(-0.10, 1.62, -0.71), 0.044),
                (v(-0.11, 1.24, -0.72), 0.042),
            ],
            8,
            true,
            true,
        );

        // Long segmented Evangelion neck.
        for i in 0..4 {
            let y = 2.94 + i as f32 * 0.068;
            s.tube(UL::Dark, v(0.0, y, -0.02 + i as f32 * 0.012), v(0.0, y + 0.055, -0.01 + i as f32 * 0.012), 0.082, 0.076);
        }

        // BOTH iconic tall Evangelion shoulder pylons + broad sculpted shoulder pauldrons.
        for sx in [-1.0f32, 1.0] {
            s.ball(UL::Dark, v(sx * 0.40, 2.78, 0.0), 0.165);
            // Broad, muscular rounded shoulder pauldron & outer armor lip.
            s.ellipsoid(UL::Plate, v(sx * 0.44, 2.82, 0.0), v(0.18, 0.20, 0.23));
            s.convex(UL::Plate2, &[
                v(sx * 0.42, 2.94, -0.21), v(sx * 0.42, 2.94, 0.21),
                v(sx * 0.62, 2.78, -0.19), v(sx * 0.62, 2.78, 0.19),
                v(sx * 0.56, 2.60, -0.15), v(sx * 0.56, 2.60, 0.15),
            ]);
            s.block(UL::Accent, v(sx * 0.605, 2.79, 0.0), v(0.018, 0.062, 0.165));

            if !bastion {
                // Coil (Unit-01): tall, broad, swept-back twin pylons with lime stripes & glow slit.
                let r0 = vec![
                    v(sx * 0.36, 2.86, -0.23), v(sx * 0.60, 2.86, -0.23),
                    v(sx * 0.62, 2.86, 0.21), v(sx * 0.36, 2.86, 0.21),
                ];
                let r1 = vec![
                    v(sx * 0.39, 3.42, -0.29), v(sx * 0.61, 3.42, -0.29),
                    v(sx * 0.63, 3.38, 0.14), v(sx * 0.39, 3.38, 0.14),
                ];
                let r2 = vec![
                    v(sx * 0.42, 3.92, -0.35), v(sx * 0.58, 3.92, -0.35),
                    v(sx * 0.59, 3.78, -0.04), v(sx * 0.42, 3.78, -0.04),
                ];
                s.loft(UL::Plate, &[r0, r1, r2], true, true);
                // Recessed inner obsidian face & lime-green Unit-01 caution stripes.
                s.block(UL::Plate2, v(sx * 0.50, 3.38, 0.135), v(0.080, 0.30, 0.028));
                s.block(UL::Accent, v(sx * 0.625, 3.22, -0.07), v(0.014, 0.062, 0.190));
                s.block(UL::Accent, v(sx * 0.615, 3.48, -0.11), v(0.014, 0.052, 0.172));
                s.block(UL::Glow, v(sx * 0.622, 3.35, -0.09), v(0.012, 0.024, 0.145));
            } else {
                // Bastion (Unit-00): broad, commanding white pylons with cobalt top caps & orange bands.
                let r0 = vec![
                    v(sx * 0.37, 2.86, -0.25), v(sx * 0.63, 2.86, -0.25),
                    v(sx * 0.64, 2.86, 0.23), v(sx * 0.37, 2.86, 0.23),
                ];
                let r1 = vec![
                    v(sx * 0.40, 3.42, -0.27), v(sx * 0.62, 3.42, -0.27),
                    v(sx * 0.63, 3.38, 0.18), v(sx * 0.40, 3.38, 0.18),
                ];
                let r2 = vec![
                    v(sx * 0.43, 3.76, -0.29), v(sx * 0.59, 3.76, -0.29),
                    v(sx * 0.60, 3.68, 0.05), v(sx * 0.43, 3.68, 0.05),
                ];
                s.loft(UL::Plate, &[r0, r1], true, true);
                // Cobalt-blue top cap on each pylon.
                let r1b = vec![
                    v(sx * 0.40, 3.40, -0.27), v(sx * 0.62, 3.40, -0.27),
                    v(sx * 0.63, 3.36, 0.18), v(sx * 0.40, 3.36, 0.18),
                ];
                s.loft(UL::Plate2, &[r1b, r2], true, true);
                s.block(UL::Accent, v(sx * 0.635, 3.16, -0.02), v(0.014, 0.072, 0.205));
                s.block(UL::Glow, v(sx * 0.51, 3.50, 0.165), v(0.075, 0.036, 0.018));
            }
        }
        s.smooth(UL::Plate);
        s.smooth(UL::Dark);
        s.smooth(UL::Cable);
    });

    // 2: Head — distinct Evangelion helmets (Coil: horned Unit-01, Bastion: cyclops visor Unit-00).
    let _head = b.abs("head", Some(torso), v(0.0, 3.18, 0.05), rx(-0.28), |s| {
        if !bastion {
            // Coil (Unit-01): narrow angular helmet, cheek guards, long tapered chin, swept ear fins & tall central horn!
            s.loft(UL::Plate, &[
                xz_ring(0.0, 3.12, 0.10, 0.075, 0.11, 8), // chin
                xz_ring(0.0, 3.24, 0.09, 0.115, 0.15, 8), // jaw
                xz_ring(0.0, 3.38, 0.06, 0.135, 0.19, 8), // brow
                xz_ring(0.0, 3.52, 0.02, 0.115, 0.18, 8), // crown
                xz_ring(0.0, 3.58, -0.02, 0.065, 0.11, 8),
            ], true, true);
            // Recessed dark visor & fierce glowing pale-gold slanted Unit-01 eyes.
            s.block(UL::Dark, v(0.0, 3.34, 0.198), v(0.105, 0.036, 0.028));
            for sx in [-1.0f32, 1.0] {
                s.convex(UL::Eye, &[
                    v(sx * 0.022, 3.328, 0.228), v(sx * 0.096, 3.358, 0.218),
                    v(sx * 0.096, 3.332, 0.218), v(sx * 0.022, 3.310, 0.228),
                    v(sx * 0.058, 3.335, 0.252),
                ]);
                // Lime-green jaw seams & swept-back ear fins.
                s.block(UL::Accent, v(sx * 0.095, 3.21, 0.18), v(0.015, 0.065, 0.025));
                s.convex(UL::Plate, &[
                    v(sx * 0.12, 3.34, 0.02), v(sx * 0.12, 3.48, -0.04),
                    v(sx * 0.21, 3.56, -0.22), v(sx * 0.17, 3.36, -0.18),
                    v(sx * 0.15, 3.44, 0.02),
                ]);
            }
            // Iconic Unit-01 tall central forehead horn!
            s.spike(UL::Plate, v(0.0, 3.48, 0.14), v(0.0, 4.02, 0.26), v(0.028, 0.0, 0.0), v(0.0, 0.0, 0.065));
            s.block(UL::Accent, v(0.0, 3.49, 0.175), v(0.028, 0.032, 0.032));
            // Brow crest ridge.
            s.convex(UL::Plate2, &[
                v(-0.04, 3.50, 0.16), v(0.04, 3.50, 0.16),
                v(-0.03, 3.60, -0.14), v(0.03, 3.60, -0.14),
                v(0.0, 3.56, 0.02),
            ]);
        } else {
            // Bastion (Unit-00): sleek rounded white helmet, cobalt crest, amber cyclops visor & twin rear fins.
            s.loft(UL::Plate, &[
                xz_ring(0.0, 3.14, 0.09, 0.085, 0.12, 8),
                xz_ring(0.0, 3.26, 0.08, 0.125, 0.16, 8),
                xz_ring(0.0, 3.40, 0.05, 0.145, 0.19, 8),
                xz_ring(0.0, 3.53, 0.02, 0.12, 0.17, 8),
                xz_ring(0.0, 3.59, 0.00, 0.06, 0.10, 8),
            ], true, true);
            // Cobalt forehead crest & recessed dark visor band.
            s.convex(UL::Plate2, &[
                v(-0.06, 3.46, 0.18), v(0.06, 3.46, 0.18),
                v(-0.05, 3.62, -0.10), v(0.05, 3.62, -0.10),
                v(0.0, 3.64, 0.06),
            ]);
            s.block(UL::Dark, v(0.0, 3.35, 0.198), v(0.11, 0.046, 0.032));
            // Glowing amber central cyclops optic + twin cyan side lenses.
            s.ball(UL::Eye, v(0.0, 3.355, 0.236), 0.038);
            for sx in [-1.0f32, 1.0] {
                s.block(UL::Glow, v(sx * 0.076, 3.355, 0.232), v(0.024, 0.016, 0.014));
                s.block(UL::Accent, v(sx * 0.11, 3.22, 0.15), v(0.016, 0.048, 0.04));
                // Swept rear comms antennae.
                s.spike(UL::Plate2, v(sx * 0.11, 3.46, -0.02), v(sx * 0.17, 3.82, -0.24), v(0.022, 0.0, 0.0), v(0.0, 0.0, 0.035));
            }
        }
        s.smooth(UL::Plate);
    });

    // 3..6: Long, athletic sculpted Evangelion arms (bicep cuff, elbow guard, forearm bracer, 4-fingered hand).
    for sx in [-1.0f32, 1.0] {
        let sh = v(sx * 0.48, 2.74, 0.0);
        let el = v(sx * 0.52, 1.98, -0.02);
        let wr = v(sx * 0.52, 1.24, 0.09);
        let upper = b.abs("arm-u", Some(torso), sh, rx(-0.14) * rz(sx * 0.05), |s| {
            // Athletic upper arm under-suit.
            s.tube_curve(UL::Dark, &[
                (sh, 0.108),
                (sh.lerp(el, 0.45), 0.096),
                (el, 0.080),
            ], 8, true, true);
            // Substantial armored bicep sleeve & accent band.
            s.tube_curve(UL::Plate, &[
                (sh.lerp(el, 0.10), 0.130),
                (sh.lerp(el, 0.46), 0.120),
                (sh.lerp(el, 0.80), 0.098),
            ], 8, true, true);
            s.tube(UL::Accent, sh.lerp(el, 0.50), sh.lerp(el, 0.62), 0.124, 0.114);
            s.ball(UL::Dark, el, 0.090);
            s.smooth(UL::Plate);
        });
        b.abs("arm-l", Some(upper), el, rx(-0.34), |s| {
            // Sculpted forearm bracer (muscular near elbow, tapering to wrist).
            s.tube_curve(UL::Plate, &[
                (el, 0.094),
                (el.lerp(wr, 0.28), 0.112),
                (el.lerp(wr, 0.75), 0.086),
                (wr, 0.072),
            ], 8, true, true);
            // Dorsal forearm fin & accent wrist cuff.
            s.convex(UL::Plate2, &[
                el + v(sx * 0.05, -0.04, -0.07), el + v(sx * 0.09, -0.04, -0.02),
                wr + v(sx * 0.04, 0.08, -0.06), wr + v(sx * 0.07, 0.08, -0.01),
                el.lerp(wr, 0.4) + v(sx * 0.11, 0.0, -0.09),
            ]);
            s.tube(UL::Accent, el.lerp(wr, 0.80), el.lerp(wr, 0.92), 0.078, 0.072);
            // Armored palm + 4 tapered fingers.
            let palm = wr + v(0.0, -0.09, 0.02);
            s.block(UL::Plate2, palm, v(0.048, 0.075, 0.036));
            for f in 0..4 {
                let oz = -0.028 + f as f32 * 0.020;
                let fx = sx * (-0.012);
                s.tube(UL::Dark, palm + v(fx, -0.065, oz), palm + v(fx * 1.4, -0.19, oz + 0.015), 0.014, 0.008);
            }
            // Thumb.
            s.tube(UL::Dark, palm + v(-sx * 0.035, -0.03, 0.03), palm + v(-sx * 0.055, -0.12, 0.06), 0.015, 0.009);
            s.smooth(UL::Plate);
        });
    }

    // 7..10: Long sculpted Evangelion legs (contoured thigh, knee guard, gastrocnemius calf, split-toe foot).
    for sx in [-1.0f32, 1.0] {
        let hip = v(sx * 0.19, 1.62, 0.0);
        let knee = v(sx * 0.21, 0.86, 0.06);
        let ankle = v(sx * 0.20, 0.16, -0.02);
        let upper = b.abs("leg-u", Some(pel), hip, rx(-0.08), |s| {
            // Contoured athletic thigh.
            s.tube_curve(UL::Plate, &[
                (hip, 0.130),
                (hip.lerp(knee, 0.32), 0.144),
                (hip.lerp(knee, 0.72), 0.112),
                (knee, 0.090),
            ], 8, true, true);
            // Outer thigh armour strip & accent band.
            s.block(UL::Plate2, hip.lerp(knee, 0.42) + v(sx * 0.10, 0.0, 0.0), v(0.028, 0.22, 0.075));
            s.block(UL::Accent, hip.lerp(knee, 0.65) + v(0.0, 0.0, 0.095), v(0.055, 0.026, 0.022));
            s.ball(UL::Dark, knee, 0.086);
            s.smooth(UL::Plate);
        });
        b.abs("leg-l", Some(upper), knee, rx(0.10), |s| {
            // Prominent sculpted Evangelion knee-cap guard.
            s.convex(UL::Plate2, &[
                knee + v(-0.065, 0.09, 0.06), knee + v(0.065, 0.09, 0.06),
                knee + v(-0.055, -0.10, 0.07), knee + v(0.055, -0.10, 0.07),
                knee + v(0.0, 0.03, 0.165), knee + v(0.0, -0.05, 0.145),
            ]);
            s.block(UL::Accent, knee + v(0.0, 0.02, 0.145), v(0.036, 0.036, 0.015));
            // Anatomical calf (swells at upper calf, tapers sharply to ankle).
            s.tube_curve(UL::Plate, &[
                (knee, 0.086),
                (knee.lerp(ankle, 0.28) + v(0.0, 0.0, -0.035), 0.112),
                (knee.lerp(ankle, 0.65) + v(0.0, 0.0, -0.015), 0.082),
                (ankle, 0.064),
            ], 8, true, true);
            // Front shin greave plate.
            s.convex(UL::Plate2, &[
                knee + v(-0.055, -0.12, 0.06), knee + v(0.055, -0.12, 0.06),
                ankle + v(-0.045, 0.08, 0.055), ankle + v(0.045, 0.08, 0.055),
                knee.lerp(ankle, 0.45) + v(0.0, 0.0, 0.125),
            ]);
            // Ankle cuff & sculpted Evangelion armored foot.
            s.tube(UL::Dark, ankle + v(0.0, 0.04, 0.0), ankle + v(0.0, -0.06, 0.01), 0.068, 0.062);
            s.convex(UL::Plate, &[
                ankle + v(-0.075, -0.15, -0.11), ankle + v(0.075, -0.15, -0.11),
                ankle + v(-0.085, -0.15, 0.24), ankle + v(0.085, -0.15, 0.24),
                ankle + v(-0.058, -0.03, -0.08), ankle + v(0.058, -0.03, -0.08),
                ankle + v(-0.055, -0.06, 0.16), ankle + v(0.055, -0.06, 0.16),
            ]);
            s.block(UL::Dark, ankle + v(0.0, -0.145, 0.06), v(0.082, 0.022, 0.17));
            s.smooth(UL::Plate);
        });
    }

    Rig { parts: b.parts }
}

// ---------------------------------------------------------------- Mass (Sachiel)

fn sachiel() -> Rig {
    let mut b = B::new(UnitKind::Mass);

    // 0: Gaunt organic pelvis.
    let pel = b.abs("pelvis", None, v(0.0, 1.88, 0.0), Quat::IDENTITY, |s| {
        s.loft(UL::Hide, &[
            xz_ring(0.0, 1.66, 0.0, 0.19, 0.15, 8),
            xz_ring(0.0, 1.88, 0.0, 0.27, 0.20, 8),
            xz_ring(0.0, 2.08, 0.0, 0.21, 0.16, 8),
        ], true, true);
        // Ventral bone pelvic crest.
        s.convex(UL::Bone, &[
            v(-0.11, 1.98, 0.16), v(0.11, 1.98, 0.16),
            v(0.0, 1.66, 0.20), v(0.0, 1.88, 0.24),
        ]);
        s.smooth(UL::Hide);
    });

    // 1: Towering hunched organic torso, rounded shoulder humps with bone-rimmed
    // gill vents, 6 pairs of curved ivory ribs cradling the glowing crimson core.
    let torso = b.abs("torso", Some(pel), v(0.0, 2.12, 0.0), rx(0.24), |s| {
        // Gaunt waist swelling into a massive hunched organic chest & dorsal hump.
        s.loft(UL::Hide, &[
            xz_ring(0.0, 1.94, 0.0, 0.21, 0.17, 10),
            xz_ring(0.0, 2.40, 0.02, 0.26, 0.22, 10),
            xz_ring(0.0, 2.86, 0.03, 0.44, 0.34, 10),
            xz_ring(0.0, 3.24, -0.04, 0.50, 0.36, 10),
            xz_ring(0.0, 3.52, -0.10, 0.34, 0.26, 10),
        ], true, true);
        // Hunched upper-back organic carapace ridge.
        s.ellipsoid(UL::Plate, v(0.0, 3.38, -0.22), v(0.42, 0.36, 0.28));

        // Prominent glowing ruby-crimson S2 Core nestled in the chest cavity.
        let core_c = v(0.0, 2.84, 0.34);
        s.core_clean(core_c, 0.28);

        // 6 pairs of curved ivory bone ribs wrapping around the torso and grasping the core!
        for i in 0..6 {
            let t = i as f32 / 5.0;
            let y = 2.38 + t * 0.84;
            let span = 0.28 + (t * PI).sin() * 0.18;
            let z_front = 0.26 + (t * PI).sin() * 0.15;
            for sx in [-1.0f32, 1.0] {
                s.tube_curve(UL::Bone, &[
                    (v(sx * 0.10, y - 0.04, -0.22), 0.036),
                    (v(sx * span, y + 0.02, 0.04), 0.042),
                    (v(sx * (span * 0.72), y + 0.03, z_front), 0.034),
                    (v(sx * 0.18, y + (0.5 - t) * 0.12, z_front + 0.08), 0.020),
                ], 6, true, true);
            }
        }

        // Massive organic shoulder humps with bone-rimmed oval gill/vent plates (Asari design).
        for sx in [-1.0f32, 1.0] {
            s.ellipsoid(UL::Hide, v(sx * 0.54, 3.24, -0.02), v(0.28, 0.30, 0.26));
            s.ellipsoid(UL::Plate, v(sx * 0.62, 3.44, -0.06), v(0.24, 0.26, 0.22));
            // Bone-rimmed cracked shoulder plate facing forward/outward.
            let pc = v(sx * 0.66, 3.48, 0.10);
            s.ellipsoid(UL::Bone, pc, v(0.18, 0.22, 0.09));
            // Dark hollow oval gill socket inside the bone shoulder plate.
            s.ellipsoid(UL::Plate2, pc + v(sx * 0.03, 0.0, 0.065), v(0.10, 0.13, 0.045));
            // Swept dorsal shoulder bone crest.
            s.spike(UL::Bone, v(sx * 0.58, 3.58, -0.10), v(sx * 0.86, 3.92, -0.32), v(0.055, 0.0, 0.0), v(0.0, 0.0, 0.07));
        }

        s.smooth(UL::Hide);
        s.smooth(UL::Plate);
        s.smooth(UL::Bone);
    });

    // 2: Head — iconic Sachiel ivory bird-skull mask with downward beak, dark eye sockets & inner mask.
    let _head = b.abs("head", Some(torso), v(0.0, 3.36, 0.26), rx(-0.18), |s| {
        // Dark muscular neck stalk connecting forward from the hunched shoulders.
        s.tube(UL::Hide, v(0.0, 3.32, 0.06), v(0.0, 3.42, 0.26), 0.14, 0.12);
        // Sculpted ivory bird-skull cranium & downward-curving beak ridge.
        s.loft(UL::Bone, &[
            xy_ring(0.0, 3.54, 0.14, 0.16, 0.18, 10),
            xy_ring(0.0, 3.52, 0.30, 0.24, 0.26, 10), // flared cheek/brow mask
            xy_ring(0.0, 3.46, 0.46, 0.19, 0.21, 10), // upper beak
            xy_ring(0.0, 3.34, 0.62, 0.11, 0.13, 10), // mid beak
            xy_ring(0.0, 3.16, 0.72, 0.035, 0.055, 10), // sharp curved beak tip
        ], true, true);
        // Lower ivory jaw / secondary mask plate underneath.
        s.convex(UL::Bone, &[
            v(-0.13, 3.30, 0.26), v(0.13, 3.30, 0.26),
            v(-0.08, 3.18, 0.48), v(0.08, 3.18, 0.48),
            v(0.0, 3.10, 0.56), v(0.0, 3.26, 0.34),
        ]);
        // Two deep black recessed eye sockets + eerie glowing pinpoint pupils.
        for sx in [-1.0f32, 1.0] {
            s.ellipsoid(UL::Plate2, v(sx * 0.128, 3.52, 0.455), v(0.072, 0.088, 0.056));
            s.ball(UL::Eye, v(sx * 0.128, 3.52, 0.506), 0.022);
            // Lateral skull cheek flares.
            s.spike(UL::Bone, v(sx * 0.20, 3.50, 0.28), v(sx * 0.35, 3.56, 0.16), v(0.0, 0.06, 0.0), v(0.0, 0.0, 0.04));
        }
        // Central brow ridge seam.
        s.block(UL::Plate2, v(0.0, 3.60, 0.42), v(0.014, 0.12, 0.05));
        s.smooth(UL::Bone);
    });

    // 3..6: Long gaunt muscular arms with dorsal ivory elbow lance-spikes & 4-clawed bone hands.
    for sx in [-1.0f32, 1.0] {
        let sh = v(sx * 0.62, 3.16, 0.0);
        let el = v(sx * 0.72, 2.08, -0.06);
        let wr = v(sx * 0.70, 1.02, 0.12);
        let upper = b.abs("arm-u", Some(torso), sh, rx(-0.12) * rz(sx * 0.06), |s| {
            s.tube_curve(UL::Hide, &[
                (sh, 0.135),
                (sh.lerp(el, 0.35), 0.112),
                (sh.lerp(el, 0.75), 0.092),
                (el, 0.096),
            ], 8, true, true);
            // Ivory bone humerus ridge.
            s.tube(UL::Bone, sh.lerp(el, 0.22) + v(sx * 0.07, 0.0, 0.0), sh.lerp(el, 0.76) + v(sx * 0.06, 0.0, -0.02), 0.036, 0.028);
            s.smooth(UL::Hide);
        });
        b.abs("arm-l", Some(upper), el, rx(-0.26), |s| {
            // Swept-back Sachiel dorsal elbow lance-spike!
            s.spike(UL::Bone, el + v(sx * 0.02, 0.04, -0.05), el + v(sx * 0.12, 0.34, -0.44), v(0.048, 0.0, 0.0), v(0.0, 0.06, 0.0));
            s.tube_curve(UL::Hide, &[
                (el, 0.102),
                (el.lerp(wr, 0.30), 0.115),
                (el.lerp(wr, 0.75), 0.088),
                (wr, 0.076),
            ], 8, true, true);
            // Forearm dorsal bone blade.
            s.convex(UL::Bone, &[
                el + v(sx * 0.04, -0.08, -0.08), el + v(sx * 0.08, -0.08, -0.02),
                wr + v(sx * 0.04, 0.08, -0.06), wr + v(sx * 0.07, 0.08, 0.0),
                el.lerp(wr, 0.45) + v(sx * 0.11, 0.0, -0.10),
            ]);
            // Dark palm + 4 long curved ivory claws!
            let palm = wr + v(0.0, -0.11, 0.02);
            s.ellipsoid(UL::Hide, palm, v(0.065, 0.11, 0.055));
            for f in 0..4 {
                let oz = -0.045 + f as f32 * 0.032;
                let base = palm + v(0.0, -0.09, oz);
                let mid = base + v(-sx * 0.02, -0.16, 0.04);
                let tip = mid + v(-sx * 0.05, -0.17, 0.06);
                s.tube_curve(UL::Bone, &[(base, 0.020), (mid, 0.015), (tip, 0.004)], 5, true, true);
            }
            s.smooth(UL::Hide);
            s.smooth(UL::Bone);
        });
    }

    // 7..10: Muscular gaunt organic legs with ivory bone knee shields & split feet.
    for sx in [-1.0f32, 1.0] {
        let hip = v(sx * 0.25, 1.84, 0.0);
        let knee = v(sx * 0.28, 0.96, 0.06);
        let ankle = v(sx * 0.27, 0.16, -0.02);
        let upper = b.abs("leg-u", Some(pel), hip, rx(-0.08), |s| {
            s.tube_curve(UL::Hide, &[
                (hip, 0.145),
                (hip.lerp(knee, 0.35), 0.155),
                (hip.lerp(knee, 0.78), 0.118),
                (knee, 0.105),
            ], 8, true, true);
            s.smooth(UL::Hide);
        });
        b.abs("leg-l", Some(upper), knee, rx(0.10), |s| {
            // Sculpted ivory bone knee shield + lateral spur.
            s.ellipsoid(UL::Bone, knee + v(0.0, 0.02, 0.10), v(0.095, 0.14, 0.075));
            s.spike(UL::Bone, knee + v(sx * 0.08, 0.02, 0.02), knee + v(sx * 0.24, 0.10, -0.12), v(0.0, 0.045, 0.0), v(0.0, 0.0, 0.045));
            s.tube_curve(UL::Hide, &[
                (knee, 0.110),
                (knee.lerp(ankle, 0.32) + v(0.0, 0.0, -0.04), 0.132),
                (knee.lerp(ankle, 0.74), 0.092),
                (ankle, 0.078),
            ], 8, true, true);
            // Dark organic foot with bone toe claws.
            s.convex(UL::Hide, &[
                ankle + v(-0.09, -0.16, -0.14), ankle + v(0.09, -0.16, -0.14),
                ankle + v(-0.10, -0.16, 0.26), ankle + v(0.10, -0.16, 0.26),
                ankle + v(-0.07, -0.03, -0.08), ankle + v(0.07, -0.03, -0.08),
                ankle + v(-0.06, -0.06, 0.16), ankle + v(0.06, -0.06, 0.16),
            ]);
            for tx in [-0.055f32, 0.055] {
                s.spike(UL::Bone, ankle + v(tx, -0.12, 0.24), ankle + v(tx * 1.15, -0.15, 0.36), v(0.025, 0.0, 0.0), v(0.0, 0.025, 0.0));
            }
            s.smooth(UL::Hide);
            s.smooth(UL::Bone);
        });
    }

    Rig { parts: b.parts }
}

// ---------------------------------------------------------------- Splinter (Shamshel)

const SEGMENTS: usize = 8;
pub const S_HEAD: usize = SEGMENTS;
pub const S_WHIP_L: usize = SEGMENTS + 1; // 3 parts
pub const S_WHIP_R: usize = SEGMENTS + 4; // 3 parts
pub const S_LEG: usize = SEGMENTS + 7; // 6 ventral stabilizer fins: (segment pair, side)
pub const S_PARTS: usize = S_LEG + 6;
/// Overall size of the Splinter relative to its authored dimensions.
pub const SPLINTER_SCALE: f32 = 1.15;
const LEG_SEGS: [usize; 3] = [1, 3, 5];
const SEG_L: f32 = 0.48;
/// Graceful tapered Shamshel body profile (tail at i=0 -> broad thorax at i=7).
const SEG_R: [f32; SEGMENTS + 1] = [0.09, 0.18, 0.26, 0.34, 0.41, 0.47, 0.50, 0.52, 0.48];
const SEG_REST: [f32; SEGMENTS] = [0.05, 0.04, 0.03, 0.01, -0.01, -0.03, -0.04, -0.03];

/// Shamshel-style Angel (consistent with src/hud/art.rs and Rebuild 5th Angel):
/// a sleek burgundy-magenta winged-carapace head with cream-ringed eye spots,
/// a glowing crimson chest core, an exposed cream-white segmented ribcage/spine
/// beneath glossy dorsal shell plates, delicate ventral gliding fins, and two
/// luminous pink-violet plasma whips.
fn shamshel() -> Rig {
    let mut b = B::new(UnitKind::Splinter);
    let mut parent: Option<usize> = None;

    for i in 0..SEGMENTS {
        let (r0, r1) = (SEG_R[i], SEG_R[i + 1]);
        let offset = if i == 0 { v(0.0, 1.05, -2.15) } else { v(0.0, 0.0, SEG_L) };
        let idx = b.local("segment", parent, offset, rx(SEG_REST[i]), |s| {
            // Glossy burgundy dorsal carapace arch (sculpted loft).
            let dorsal_ring = |z: f32, r: f32| -> Vec<Vec3> {
                vec![
                    v(-r * 1.32, -r * 0.12, z),
                    v(-r * 1.15, r * 0.42, z),
                    v(-r * 0.55, r * 0.72, z),
                    v(0.0, r * 0.80, z),
                    v(r * 0.55, r * 0.72, z),
                    v(r * 1.15, r * 0.42, z),
                    v(r * 1.32, -r * 0.12, z),
                    v(r * 0.80, -r * 0.34, z),
                    v(0.0, -r * 0.42, z),
                    v(-r * 0.80, -r * 0.34, z),
                ]
            };
            let shell_layer = if i == 0 { UL::Accent } else { UL::Hide };
            s.loft(shell_layer, &[
                dorsal_ring(0.0, r0),
                dorsal_ring(SEG_L * 0.5, (r0 + r1) * 0.52),
                dorsal_ring(SEG_L, r1),
            ], true, true);

            // Dark wine-maroon overlapping carapace trim lip at the joint.
            s.loft(UL::Plate2, &[
                dorsal_ring(-0.02, r0 * 1.05),
                dorsal_ring(0.11, r0 * 1.03),
            ], false, false);

            // Exposed cream-white curved bone ribs & ventral spine (Rebuild 5th Angel signature!).
            if i >= 1 {
                let rm = (r0 + r1) * 0.5;
                // Ventral bone spine vertebra.
                s.tube(UL::Bone, v(0.0, -rm * 0.46, 0.04), v(0.0, -rm * 0.46, SEG_L - 0.04), rm * 0.22, rm * 0.20);
                // Paired curved bone ribs wrapping around the flanks.
                for sx in [-1.0f32, 1.0] {
                    s.tube_curve(UL::Bone, &[
                        (v(0.0, -rm * 0.44, SEG_L * 0.48), 0.036),
                        (v(sx * rm * 0.88, -rm * 0.34, SEG_L * 0.44), 0.038),
                        (v(sx * rm * 1.38, rm * 0.02, SEG_L * 0.38), 0.032),
                        (v(sx * rm * 1.24, rm * 0.36, SEG_L * 0.30), 0.022),
                    ], 6, true, true);
                }
            }
            // Glowing rose-magenta dorsal accent keel on the tail & mid-body.
            if i <= 2 {
                s.spike(UL::Accent, v(0.0, r1 * 0.65, SEG_L * 0.4), v(0.0, r1 * 0.95 + 0.16, -0.15), v(0.04, 0.0, 0.0), v(0.0, 0.0, 0.08));
            }
            s.smooth(UL::Hide);
            s.smooth(UL::Bone);
        });
        parent = Some(idx);
    }

    // S_HEAD: Swept boomerang/manta winged head carapace (matching art.rs & Rebuild 5th Angel),
    // cream-ringed eye spots, ventral bone jaw crest & prominent glowing crimson S2 core!
    let head = b.local("head", parent, v(0.0, 0.04, SEG_L), rx(0.06), |s| {
        // Central sleek sculpted burgundy head dome.
        s.loft(UL::Hide, &[
            xy_ring(0.0, 0.04, -0.06, 0.56, 0.34, 10),
            xy_ring(0.0, 0.08, 0.28, 0.62, 0.36, 10),
            xy_ring(0.0, 0.06, 0.66, 0.46, 0.26, 10),
            xy_ring(0.0, 0.00, 0.96, 0.18, 0.11, 10),
        ], true, true);

        // Swept-back manta / boomerang airfoil wings on both sides!
        for sx in [-1.0f32, 1.0] {
            let wing_sec = |x: f32, y: f32, z_lead: f32, z_trail: f32, thick: f32| -> Vec<Vec3> {
                let zm = (z_lead + z_trail) * 0.5;
                vec![
                    v(x, y, z_lead),
                    v(x, y + thick, zm + (z_lead - zm) * 0.35),
                    v(x, y + thick * 0.55, zm - (zm - z_trail) * 0.35),
                    v(x, y, z_trail),
                    v(x, y - thick * 0.45, zm - (zm - z_trail) * 0.35),
                    v(x, y - thick * 0.65, zm + (z_lead - zm) * 0.35),
                ]
            };
            s.loft(UL::Hide, &[
                wing_sec(sx * 0.38, 0.08, 0.68, -0.10, 0.24),
                wing_sec(sx * 0.96, 0.16, 0.52, -0.34, 0.18),
                wing_sec(sx * 1.56, 0.28, 0.14, -0.68, 0.12),
                wing_sec(sx * 2.02, 0.42, -0.36, -0.96, 0.055),
            ], true, true);

            // Dark wine-maroon underside wing trim.
            s.convex(UL::Plate2, &[
                v(sx * 0.46, -0.08, 0.50), v(sx * 0.46, -0.08, -0.02),
                v(sx * 1.45, 0.14, 0.06), v(sx * 1.45, 0.14, -0.54),
                v(sx * 0.96, 0.02, 0.20),
            ]);

            // Iconic cream-white ringed eye spot on each swept wing!
            let ec = v(sx * 0.92, 0.29, 0.18);
            s.ellipsoid(UL::Bone, ec, v(0.24, 0.075, 0.16));
            s.ellipsoid(UL::Plate2, ec + v(0.0, 0.045, 0.01), v(0.16, 0.045, 0.105));
            s.ellipsoid(UL::Accent, ec + v(0.0, 0.072, 0.02), v(0.095, 0.032, 0.065));

            // Whip emitter socket tucked beneath each wing root.
            s.ellipsoid(UL::Plate2, v(sx * 0.58, -0.14, 0.34), v(0.13, 0.11, 0.13));
            s.ball(UL::Eye, v(sx * 0.62, -0.14, 0.42), 0.055);
        }

        // Cream-white dorsal forehead markings & ventral bone mandible crest.
        s.ellipsoid(UL::Bone, v(0.0, 0.36, 0.36), v(0.18, 0.065, 0.26));
        s.ellipsoid(UL::Plate2, v(0.0, 0.40, 0.38), v(0.10, 0.04, 0.16));
        for k in -2..=2 {
            let x = k as f32 * 0.12;
            s.spike(UL::Bone, v(x, -0.16, 0.62), v(x * 0.85, -0.44, 0.78), v(0.032, 0.0, 0.0), v(0.0, 0.0, 0.038));
        }

        // Glowing crimson S2 Core nestled under the front thorax/jaw!
        s.core_clean(v(0.0, -0.06, 0.88), 0.27);
        s.smooth(UL::Hide);
        s.smooth(UL::Bone);
    });

    // S_WHIP_L & S_WHIP_R: 3 articulated segments of luminous pink-violet plasma whips
    // with a white-hot inner filament.
    for sx in [-1.0f32, 1.0] {
        let mut wp = head;
        for j in 0..3 {
            let off = if j == 0 { v(sx * 0.62, -0.14, 0.38) } else { v(0.0, 0.0, 0.96) };
            let rest = if j == 0 { ry(sx * 0.42) * rx(0.12) } else { ry(-sx * 0.14) };
            let r0 = 0.055 - j as f32 * 0.013;
            let r1 = (r0 - 0.013).max(0.012);
            wp = b.local("whip", Some(wp), off, rest, |s| {
                // Outer luminous pink-violet plasma blade.
                s.tube_curve(UL::Whip, &[
                    (v(0.0, 0.0, 0.0), r0),
                    (v(sx * 0.06, 0.03, 0.48), (r0 + r1) * 0.52),
                    (v(0.0, 0.0, 0.98), r1),
                ], 6, true, true);
                // White-hot inner energy filament.
                s.tube_curve(UL::CoreHot, &[
                    (v(0.0, 0.0, 0.02), r0 * 0.42),
                    (v(sx * 0.06, 0.03, 0.48), (r0 + r1) * 0.22),
                    (v(0.0, 0.0, 0.95), r1 * 0.42),
                ], 5, true, true);
                s.smooth(UL::Whip);
            });
        }
    }

    // S_LEG..S_LEG+6: Sleek curved ventral stabilizer fins/tendrils (dark wine + ivory bone tips)
    // tucked beneath the body so Splinter glides menacingly just over the street.
    for &seg in &LEG_SEGS {
        let r = SEG_R[seg];
        for sx in [-1.0f32, 1.0] {
            b.local("leg", Some(seg), v(sx * r * 1.10, -r * 0.18, SEG_L * 0.45), Quat::IDENTITY, |s| {
                let p0 = v(0.0, 0.0, 0.0);
                let p1 = v(sx * 0.42, -0.34, 0.06);
                let p2 = v(sx * 0.54, -0.68, -0.08);
                s.tube_curve(UL::Plate2, &[(p0, 0.055), (p1, 0.044), (p2, 0.018)], 6, true, true);
                // Curved bone fin ridge & tip.
                s.spike(UL::Bone, p1, p2 + v(sx * 0.05, -0.10, -0.04), v(0.0, 0.0, 0.032), v(0.026, 0.0, 0.0));
                s.smooth(UL::Plate2);
            });
        }
    }

    Rig { parts: b.parts }.scaled(SPLINTER_SCALE)
}

pub fn build(kind: UnitKind) -> Rig {
    match kind {
        UnitKind::Coil | UnitKind::Bastion => eva(kind),
        UnitKind::Mass => sachiel(),
        UnitKind::Splinter => shamshel(),
    }
}

/// Same rig, uniformly scaled. Used for the underground launch Eva, which
/// otherwise reads too small inside the distant shaft.
pub fn build_scaled(kind: UnitKind, k: f32) -> Rig {
    build(kind).scaled(k)
}

// ---------------------------------------------------------------- Smooth Motion & Posing

/// Inputs to pose(), driven every frame by render/mod.rs.
#[derive(Clone, Copy, Debug)]
pub struct Anim {
    pub t: f32,
    pub walk: f32,
    pub moving: f32,
    pub lean: f32,
    pub wind: f32,
    pub strike: f32,
    pub hit: f32,
    pub dead: f32,
}

impl Default for Anim {
    fn default() -> Self {
        Self { t: 0.0, walk: 0.0, moving: 0.0, lean: 0.0, wind: 0.0, strike: -1.0, hit: 0.0, dead: 0.0 }
    }
}

#[derive(Clone, Debug)]
pub struct Pose {
    pub dy: f32,
    pub pitch: f32,
    pub rots: Vec<Quat>,
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn bump(x: f32) -> f32 {
    if !(0.0..=1.0).contains(&x) {
        return 0.0;
    }
    let up = ease((x / 0.34).min(1.0));
    let dn = 1.0 - ease(((x - 0.34) / 0.66).max(0.0));
    up.min(dn)
}

fn humanoid(a: &Anim, mass: bool) -> Pose {
    let mut rots = vec![Quat::IDENTITY; 11];
    let d = ease(a.dead);
    let alive = 1.0 - d;
    let m = ease(a.moving) * alive;
    let w = ease(a.wind) * alive;
    let k = bump(a.strike) * alive;

    // Idle breathing & subtle predatory sway (heavier, slower heave on Sachiel).
    let br_freq = if mass { 1.45 } else { 1.85 };
    let breath = (a.t * br_freq).sin() * alive;
    let sway = (a.t * 0.95).sin() * alive;

    // Walk cycle: smooth stride with knee lift, hip roll and torso counter-twist.
    let s = a.walk.sin();
    let c = a.walk.cos();
    let stride = if mass { 0.44 } else { 0.56 } * m;
    let arm_swing = if mass { 0.36 } else { 0.48 } * m;

    // Pelvis: slight hip sway during walk + drop on attack windup crouch / death.
    rots[H_PELVIS] = ry(-0.08 * s * m - 0.24 * w + 0.30 * k) * rz(0.045 * s * m + 0.02 * sway);

    // Torso: breathing pitch, walk counter-twist, coiled attack windup -> explosive lunge twist!
    let torso_pitch = 0.045 * breath + 0.08 * m + 0.14 * w + 0.32 * k - 0.28 * a.hit + 0.85 * d;
    let torso_yaw = 0.14 * s * m - 0.42 * w + 0.58 * k;
    let torso_roll = -0.04 * s * m + 0.025 * sway;
    rots[H_TORSO] = ry(torso_yaw) * rx(torso_pitch) * rz(torso_roll);

    // Head: counter-stabilizes breathing & torso twist so the gaze stays locked on target!
    let head_pitch = -0.05 * breath - 0.12 * w - 0.18 * k + 0.22 * a.hit + 0.35 * d;
    let head_yaw = -0.10 * s * m + 0.28 * w - 0.36 * k + 0.06 * (a.t * 0.72).sin() * alive;
    rots[H_HEAD] = ry(head_yaw) * rx(head_pitch);

    // Left arm (guard arm on Evas; sweeping pile-driver partner on Sachiel).
    let la_idle = if mass { 0.09 * breath } else { -0.12 + 0.05 * breath };
    let la_wind = if mass { -0.85 * w } else { -0.45 * w };
    let la_strike = if mass { 1.05 * k } else { 0.35 * k };
    rots[H_ARM_L] = rx(la_idle + arm_swing * s + la_wind + la_strike - 0.25 * a.hit)
        * rz((-0.06 - 0.28 * w - 0.15 * d) * (if mass { 1.2 } else { 1.0 }));
    rots[H_ARM_L + 1] = rx(-0.18 * alive - 0.32 * (s.max(0.0) * m) - 0.42 * w + 0.25 * k + 0.3 * d);

    // Right arm (primary striking arm: coils far back on windup, snaps forward on strike).
    let ra_idle = if mass { -0.09 * breath } else { -0.10 - 0.05 * breath };
    let ra_wind = if mass { -1.05 * w } else { -1.15 * w };
    let ra_strike = if mass { 1.35 * k } else { 1.55 * k };
    rots[H_ARM_R] = rx(ra_idle - arm_swing * s + ra_wind + ra_strike - 0.25 * a.hit)
        * rz((0.06 + 0.32 * w + 0.15 * d) * (if mass { 1.2 } else { 1.0 }));
    rots[H_ARM_R + 1] = rx(-0.16 * alive - 0.32 * ((-s).max(0.0) * m) - 0.72 * w + 0.65 * k + 0.3 * d);

    // Legs: smooth knee bend on swing phase, subtle crouch on windup, collapse on death.
    let ll_swing = -stride * s;
    let rl_swing = stride * s;
    let ll_knee = 0.62 * (c.max(0.0)) * m + 0.22 * w + 0.12 * k + 0.55 * d;
    let rl_knee = 0.62 * ((-c).max(0.0)) * m + 0.22 * w + 0.12 * k + 0.55 * d;
    rots[H_LEG_L] = rx(ll_swing - 0.14 * w - 0.18 * k - 0.30 * d);
    rots[H_LEG_L + 1] = rx(ll_knee);
    rots[H_LEG_R] = rx(rl_swing - 0.14 * w + 0.16 * k - 0.30 * d);
    rots[H_LEG_R + 1] = rx(rl_knee);

    let step_bob = 0.075 * s.abs() * m;
    let crouch = 0.12 * w + 0.06 * k;
    let idle_bob = 0.025 * breath;
    let drop = if mass { 1.25 } else { 1.15 };
    Pose {
        dy: idle_bob - step_bob - crouch - drop * d,
        pitch: (0.05 * m + 0.07 * a.lean + 0.08 * k) * alive,
        rots,
    }
}

fn arthropod(a: &Anim, n: usize) -> Pose {
    let mut rots = vec![Quat::IDENTITY; n];
    let d = ease(a.dead);
    let alive = 1.0 - d;
    let m = ease(a.moving) * alive;
    let w = ease(a.wind) * alive;
    let k = a.strike;

    for i in 0..SEGMENTS {
        let f = i as f32;
        // Hypnotic sinusoidal Shamshel glide, rearing up on windup, diving forward on lash.
        let sway = 0.095 * (a.t * 1.25 - f * 0.52).sin() * alive
            + 0.085 * (a.walk * 0.65 - f * 0.65).sin() * m;
        let lunge = 0.14 * bump(k - f * 0.025) * alive;
        let rear = -0.11 * w * (f / SEGMENTS as f32);
        let rec = -0.12 * a.hit;
        let roll = 0.035 * (a.t * 0.9 + f * 0.6).sin() * alive;
        rots[i] = ry(sway) * rx(lunge + rear + rec + 0.035 * d) * rz(roll);
    }

    // Winged head pitches subtly with glide, rears back on windup, snaps forward on whip-lash.
    rots[S_HEAD] = rx(0.06 * (a.t * 1.65).sin() * alive + 0.34 * bump(k) * alive - 0.22 * w - 0.22 * a.hit + 0.18 * d);

    // Plasma whips: figure-8 idle drift, wide coiled windup, sequential snapping wave on strike!
    for (side, base) in [(-1.0f32, S_WHIP_L), (1.0, S_WHIP_R)] {
        for j in 0..3 {
            let jf = j as f32;
            let idle_x = 0.28 * (a.t * 2.1 - jf * 0.85 + side * 0.5).sin() * alive;
            let idle_z = 0.22 * (a.t * 1.45 - jf * 0.75 + side).cos() * alive;
            let wave_k = bump(k - jf * 0.09) * alive;
            let lash = (1.15 - jf * 0.22) * wave_k;
            let cock = (0.85 - jf * 0.20) * w;
            rots[base + j] = rx(idle_x - lash + cock) * rz((idle_z + 0.35 * w - 0.25 * wave_k) * side);
        }
    }

    // Ventral gliding fins sweep gently while cruising, splay on death.
    for (li, leg) in (S_LEG..S_LEG + 6).enumerate() {
        let side = if li % 2 == 0 { -1.0f32 } else { 1.0 };
        let phase = a.walk + if (li / 2 + li % 2) % 2 == 0 { 0.0 } else { PI };
        let swing = 0.34 * phase.sin() * m + 0.08 * (a.t * 1.6 + li as f32).sin() * alive;
        let lift = 0.18 * phase.cos().max(0.0) * m;
        rots[leg] = rx(swing + 0.10 * w - 0.12 * bump(k) * alive) * rz(side * (lift + 0.75 * d));
    }

    let hover = 0.055 * (a.t * 1.5).sin() * alive;
    let step = 0.04 * a.walk.sin().abs() * m;
    Pose {
        dy: hover - 0.32 * d - step - 0.06 * bump(k) * alive,
        pitch: (0.04 * a.lean - 0.05 * w) * alive,
        rots,
    }
}

pub fn pose(kind: UnitKind, a: &Anim) -> Pose {
    match kind {
        UnitKind::Coil | UnitKind::Bastion => humanoid(a, false),
        UnitKind::Mass => humanoid(a, true),
        UnitKind::Splinter => arthropod(a, S_PARTS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rigs_are_sane() {
        for kind in KINDS {
            let rig = build(kind);
            assert!(
                rig.triangle_count() > 500 && rig.triangle_count() < 16000,
                "{kind:?}: {}",
                rig.triangle_count()
            );
            for (i, p) in rig.parts.iter().enumerate() {
                assert!(p.parent.map_or(true, |q| q < i), "{kind:?} part {i} parent order");
                assert!(
                    p.set.get(UL::Ink).hull && (p.name == "whip" || !p.set.get(UL::Ink).is_empty()),
                    "{kind:?} {} has ink",
                    p.name
                );
                for (_, m) in p.set.layers() {
                    assert!(m.indices.iter().all(|&i| (i as usize) < m.verts.len()));
                    assert!(m.verts.iter().all(|v| v.normal.is_finite() && (v.normal.length() - 1.0).abs() < 1e-3));
                }
            }
            let pose = pose(kind, &Anim::default());
            assert_eq!(pose.rots.len(), rig.parts.len(), "{kind:?} pose size");
        }
    }

    #[test]
    fn angels_have_a_core_and_mechs_do_not() {
        for kind in KINDS {
            let rig = build(kind);
            let core = rig.parts.iter().any(|p| !p.set.get(UL::Core).is_empty());
            assert_eq!(core, kind.is_angel(), "{kind:?}");
        }
    }

    #[test]
    fn evas_have_distinct_unit_palettes() {
        let coil_plate = UL::Plate.spec(UnitKind::Coil).color;
        let bastion_plate = UL::Plate.spec(UnitKind::Bastion).color;
        let coil_accent = UL::Accent.spec(UnitKind::Coil).color;
        let bastion_accent = UL::Accent.spec(UnitKind::Bastion).color;
        let plate_diff = (0..3).map(|i| (coil_plate[i] - bastion_plate[i]).abs()).sum::<f32>();
        let accent_diff = (0..3).map(|i| (coil_accent[i] - bastion_accent[i]).abs()).sum::<f32>();
        assert!(plate_diff > 0.6, "Coil and Bastion primary plates should differ: {plate_diff}");
        assert!(accent_diff > 0.6, "Coil and Bastion accents should differ: {accent_diff}");
    }

    #[test]
    fn convex_box_is_closed_and_outward() {
        let mut m = Mesh::default();
        m.block(Vec3::ZERO, Vec3::splat(1.0), Surf::Unit, 0.0);
        assert_eq!(m.triangle_count(), 12);
        for t in m.indices.chunks(3) {
            let (a, b, c) = (m.verts[t[0] as usize].pos, m.verts[t[1] as usize].pos, m.verts[t[2] as usize].pos);
            let n = (b - a).cross(c - a).normalize();
            assert!(n.dot(a) > 0.9, "face points outward");
            assert!(n.dot(m.verts[t[0] as usize].normal) > 0.99, "winding matches normal");
        }
    }

    #[test]
    fn sphere_faces_outward() {
        let mut m = Mesh::default();
        m.sphere(Vec3::new(1.0, 2.0, 3.0), 0.5, 6, 8, Surf::Unit, 0.0);
        let mut checked = 0;
        for t in m.indices.chunks(3) {
            let (a, b, c) = (m.verts[t[0] as usize].pos, m.verts[t[1] as usize].pos, m.verts[t[2] as usize].pos);
            let n = (b - a).cross(c - a);
            if n.length_squared() < 1e-9 {
                continue;
            }
            assert!(n.normalize().dot((a + b + c) / 3.0 - Vec3::new(1.0, 2.0, 3.0)) > 0.0, "sphere winding is outward");
            checked += 1;
        }
        assert!(checked > 20);
    }

    #[test]
    fn poses_move_but_stay_finite() {
        for kind in KINDS {
            let n = build(kind).parts.len();
            let rest = pose(kind, &Anim::default());
            let busy = pose(kind, &Anim { t: 1.3, walk: 1.0, moving: 1.0, lean: 0.5, wind: 0.5, strike: 0.3, hit: 0.5, dead: 0.5 });
            assert_eq!(busy.rots.len(), n);
            assert!(busy.rots.iter().all(|q| q.is_finite()));
            assert!(busy.rots.iter().zip(&rest.rots).any(|(a, b)| a.dot(*b) < 0.999), "{kind:?} animates");
            assert!(busy.dy.is_finite());
        }
    }

    /// Rest-pose bounding box of a rig in unit space (whips excluded).
    fn rest_bounds(kind: UnitKind) -> (Vec3, Vec3) {
        let rig = build(kind);
        let mut world: Vec<glam::Mat4> = Vec::new();
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in &rig.parts {
            let local = glam::Mat4::from_translation(p.offset) * glam::Mat4::from_quat(p.rest);
            let m = match p.parent {
                Some(q) => world[q] * local,
                None => local,
            };
            world.push(m);
            for (l, mesh) in p.set.layers() {
                if matches!(l, UL::Ink) || p.name == "whip" {
                    continue;
                }
                for vtx in &mesh.verts {
                    let w = m.transform_point3(vtx.pos);
                    lo = lo.min(w);
                    hi = hi.max(w);
                }
            }
        }
        (lo, hi)
    }

    #[test]
    fn evas_are_tall_and_narrow_and_the_splinter_is_low_and_long() {
        for kind in [UnitKind::Coil, UnitKind::Bastion] {
            let (lo, hi) = rest_bounds(kind);
            let width = hi.x - lo.x;
            assert!(hi.y > 3.6, "{kind:?} too short: {}", hi.y);
            assert!(width < 1.4, "{kind:?} too wide: {width}");
            assert!(hi.y / width > 2.6, "{kind:?} not lanky: {}", hi.y / width);
        }
        let (lo, hi) = rest_bounds(UnitKind::Splinter);
        assert!(hi.y < 3.4, "Splinter is a tall totem: {}", hi.y);
        assert!(hi.z - lo.z > 4.5, "Splinter is not long: {}", hi.z - lo.z);
        assert!(lo.y > -0.3 && lo.y < 0.4, "legs should stand on the street: {}", lo.y);
    }
}
