//! Procedural units: Eva-style player mechs (Coil, Bastion) and the two
//! Angels (Sachiel-like Mass, Shamshel-like Splinter).
//!
//! Every unit is a small rigid rig: a list of parts, each part its own
//! Blade model with a pivot, a parent and a rest rotation. The renderer
//! moves the parts every frame from [pose], so there are no skinned rigs:
//! idle sway, walk cycle, strike, recoil and collapse are all computed here.
//! Part meshes are authored in unit space (feet on y = 0, facing +Z) and
//! re-centred on their pivot afterwards. Ink hulls are baked per part.
//!
//! References: NGE Unit-01 (horned head, shoulder pylon, narrow waist, long
//! limbs), the Asari Sachiel design sheet (bone mask, shoulder hooks, red
//! core), the Shamshel frames (wing head, rib teeth, glowing whips).

use std::f32::consts::PI;

use glam::{Quat, Vec2, Vec3};

use super::skyline::MatSpec;
use super::{Mesh, Surf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnitKind {
    /// Eva-style mech, Unit-01 flavour: single horn, tall left pylon.
    Coil,
    /// Eva-style mech, Unit-02 flavour: V crest, four eyes, heavy pads.
    Bastion,
    /// Sachiel-like hulking Angel.
    Mass,
    /// Shamshel-like arthropod Angel.
    Splinter,
}

#[cfg(test)]
pub const KINDS: [UnitKind; 4] = [UnitKind::Coil, UnitKind::Bastion, UnitKind::Mass, UnitKind::Splinter];

impl UnitKind {
    pub fn is_angel(self) -> bool {
        matches!(self, UnitKind::Mass | UnitKind::Splinter)
    }
    pub fn name(self) -> &'static str {
        match self {
            UnitKind::Coil => "coil",
            UnitKind::Bastion => "bastion",
            UnitKind::Mass => "mass",
            UnitKind::Splinter => "splinter",
        }
    }
}

/// One draw layer = one Blade geometry = one flat material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UL {
    /// Light armour (takes the team tint).
    Plate,
    /// Mid-tone armour.
    Plate2,
    /// Undersuit, joints, sockets.
    Dark,
    /// Angel flesh.
    Hide,
    /// Angel bone / mask.
    Bone,
    /// Self-lit accent stripes (Eva).
    Glow,
    /// Self-lit eyes.
    Eye,
    /// The hot red-orange core.
    Core,
    /// Deep red halo behind the core.
    Corona,
    /// Yellow-white hot spot in the middle of the core.
    CoreHot,
    /// Umbilical cable.
    Cable,
    /// Light whips.
    Whip,
    /// Baked inverted-hull ink.
    Ink,
}

pub const ULAYERS: [UL; 13] = [
    UL::Plate,
    UL::Plate2,
    UL::Dark,
    UL::Hide,
    UL::Bone,
    UL::Glow,
    UL::Eye,
    UL::Core,
    UL::Corona,
    UL::CoreHot,
    UL::Cable,
    UL::Whip,
    UL::Ink,
];

impl UL {
    pub fn name(self) -> &'static str {
        match self {
            UL::Plate => "plate",
            UL::Plate2 => "plate2",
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

    fn idx(self) -> usize {
        ULAYERS.iter().position(|&l| l == self).unwrap_or(0)
    }

    pub fn spec(self, kind: UnitKind) -> MatSpec {
        let m = |c: [f32; 3], metalness: f32, roughness: f32, emissive: [f32; 3]| MatSpec {
            color: [c[0], c[1], c[2], 1.0],
            metalness,
            roughness,
            emissive,
        };
        let mass = kind == UnitKind::Mass;
        match self {
            UL::Plate => m([0.62, 0.78, 1.0], 0.1, 0.55, [0.0; 3]),
            UL::Plate2 => m([0.30, 0.38, 0.58], 0.1, 0.6, [0.0; 3]),
            UL::Dark => m([0.08, 0.08, 0.11], 0.0, 0.8, [0.0; 3]),
            UL::Hide => {
                if mass {
                    m([0.44, 0.06, 0.08], 0.0, 0.85, [0.0; 3])
                } else {
                    m([0.34, 0.14, 0.64], 0.0, 0.85, [0.0; 3])
                }
            }
            UL::Bone => {
                if mass {
                    m([0.93, 0.87, 0.76], 0.0, 0.8, [0.0; 3])
                } else {
                    m([0.84, 0.78, 0.97], 0.0, 0.8, [0.0; 3])
                }
            }
            // Flat self-lit draws (see is_flat_emissive_draw in raster.wgsl).
            UL::Glow => m([1.0; 3], 0.0, 1.0, [0.9, 2.6, 0.7]),
            UL::Eye => {
                if kind.is_angel() {
                    m([1.0; 3], 0.0, 1.0, [4.6, 2.0, 0.3])
                } else {
                    m([1.0; 3], 0.0, 1.0, [4.0, 3.4, 0.7])
                }
            }
            // The core is a lit, glossy red sphere (not a flat disc): shaded by
            // the toon ramp but with an emissive floor so it glows. The sum of
            // its emissive stays under the flat-emissive threshold on purpose.
            UL::Core => m([0.9, 0.035, 0.03], 0.0, 0.45, [1.9, 0.05, 0.03]),
            UL::Corona => m([1.0; 3], 0.0, 1.0, [2.7, 0.08, 0.04]),
            UL::CoreHot => m([1.0; 3], 0.0, 1.0, [6.0, 3.6, 3.2]),
            // One Eva-ref orange for the whole umbilical.
            UL::Cable => m([1.0; 3], 0.0, 1.0, [2.6, 0.85, 0.16]),
            UL::Whip => m([1.0; 3], 0.0, 1.0, [2.8, 1.8, 3.8]),
            UL::Ink => m([0.0; 3], 0.0, 1.0, [0.0; 3]),
        }
    }
}

/// Meshes of one part, one per [UL] layer.
#[derive(Clone, Debug)]
pub struct UnitSet {
    meshes: Vec<Mesh>,
}

impl UnitSet {
    pub fn new() -> Self {
        let mut meshes = vec![Mesh::default(); ULAYERS.len()];
        meshes[UL::Ink.idx()].hull = true;
        Self { meshes }
    }
    pub fn get(&self, l: UL) -> &Mesh {
        &self.meshes[l.idx()]
    }
    /// Non-empty layers in draw order.
    pub fn layers(&self) -> impl Iterator<Item = (UL, &Mesh)> {
        ULAYERS.iter().map(|&l| (l, self.get(l))).filter(|(_, m)| !m.is_empty())
    }
    pub fn triangle_count(&self) -> usize {
        self.meshes.iter().map(Mesh::triangle_count).sum()
    }

    fn scale(&mut self, k: f32) {
        for m in &mut self.meshes {
            m.scale(k);
        }
    }

    /// Position-averaged normals on the given layers (smooth shading).
    fn smooth(&mut self, layers: &[UL]) {
        for &l in layers {
            let m = &mut self.meshes[l.idx()];
            let surf = m.verts.first().map(|v| v.surf).unwrap_or(Surf::Unit);
            let mut sm = m.to_hull_surf(surf);
            sm.hull = false;
            *m = sm;
        }
    }

    fn translate(&mut self, by: Vec3) {
        for m in &mut self.meshes {
            m.translate(by);
        }
    }

    /// Ink hull = welded copy of every solid layer except the whips.
    fn bake_hull(&mut self) {
        let mut all = Mesh::default();
        for l in ULAYERS {
            if matches!(l, UL::Whip | UL::Ink | UL::Eye | UL::Corona | UL::CoreHot) {
                continue;
            }
            all.append(self.get(l));
        }
        self.meshes[UL::Ink.idx()] = all.to_hull_surf(Surf::Unit);
    }

    fn block(&mut self, l: UL, c: Vec3, h: Vec3) {
        self.meshes[l.idx()].block(c, h, Surf::Unit, 0.5);
    }
    fn convex(&mut self, l: UL, pts: &[Vec3]) {
        self.meshes[l.idx()].convex(pts, Surf::Unit, 0.5);
    }
    fn limb(&mut self, l: UL, a: Vec3, b: Vec3, wa: f32, wb: f32) {
        self.meshes[l.idx()].limb(a, b, Vec2::splat(wa), Vec2::splat(wb), Surf::Unit, 0.5);
    }
    fn limb2(&mut self, l: UL, a: Vec3, b: Vec3, wa: Vec2, wb: Vec2) {
        self.meshes[l.idx()].limb(a, b, wa, wb, Surf::Unit, 0.5);
    }
    fn spike(&mut self, l: UL, base: Vec3, tip: Vec3, hu: Vec3, hv: Vec3) {
        self.meshes[l.idx()].spike(base, tip, hu, hv, Surf::Unit, 0.5);
    }
    /// A core: a shaded red sphere with a deep red halo behind it and a
    /// small pale glint toward the upper left of the lens.
    fn core(&mut self, c: Vec3, r: f32) {
        self.ball(UL::Corona, c - Vec3::Z * r * 0.45, r * 1.18);
        self.ball(UL::Core, c, r);
        self.ball(UL::CoreHot, c + v(-0.4, 0.45, 0.78).normalize() * r * 0.96, r * 0.17);
    }
    fn ball(&mut self, l: UL, c: Vec3, r: f32) {
        self.meshes[l.idx()].sphere(c, r, 8, 12, Surf::Unit, 0.5);
    }
    /// Smooth ellipsoid with the given radii.
    fn ellipsoid(&mut self, l: UL, c: Vec3, radii: Vec3) {
        let mut m = Mesh::default();
        m.sphere(Vec3::ZERO, 1.0, 8, 14, Surf::Unit, 0.5);
        m.stretch(radii);
        m.translate(c);
        self.meshes[l.idx()].append(&m);
    }
    /// Round tapered limb.
    fn tube(&mut self, l: UL, a: Vec3, b: Vec3, ra: f32, rb: f32) {
        self.meshes[l.idx()].tube(a, b, ra, rb, 10, Surf::Unit, 0.5);
    }
    /// A clean red sphere (no halo behind it) with the pale glint.
    fn core_clean(&mut self, c: Vec3, r: f32) {
        self.ball(UL::Core, c, r);
        self.ball(UL::CoreHot, c + v(-0.4, 0.45, 0.78).normalize() * r * 0.96, r * 0.17);
    }
    fn beam(&mut self, l: UL, a: Vec3, b: Vec3, thick: f32) {
        self.meshes[l.idx()].beam(a, b, thick, Surf::Unit);
    }
}

impl Default for UnitSet {
    fn default() -> Self {
        Self::new()
    }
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
    /// Uniformly rescale every part and pivot.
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
    fn new() -> Self {
        Self { parts: Vec::new(), pivots: Vec::new() }
    }

    /// Author in unit space; the part is re-centred on 'pivot'.
    fn abs(&mut self, name: &'static str, parent: Option<usize>, pivot: Vec3, rest: Quat, f: impl FnOnce(&mut UnitSet)) -> usize {
        let mut s = UnitSet::new();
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
        let mut s = UnitSet::new();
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

// ---------------------------------------------------------------- Eva

fn eva(kind: UnitKind) -> Rig {
    let bastion = kind == UnitKind::Bastion;
    let mut b = B::new();
    // Lanky Unit-01 proportions: narrow hips and waist, a hunched chest,
    // small head, long slim limbs with round joints.
    let pel = b.abs("pelvis", None, v(0.0, 1.62, 0.0), Quat::IDENTITY, |s| {
        s.block(UL::Plate2, v(0.0, 1.70, 0.0), v(0.19, 0.08, 0.13));
        s.block(UL::Dark, v(0.0, 1.55, 0.0), v(0.14, 0.1, 0.1));
        for sx in [-1.0, 1.0] {
            s.convex(UL::Plate, &[
                v(sx * 0.17, 1.78, -0.15), v(sx * 0.17, 1.78, 0.15), v(sx * 0.29, 1.62, -0.14), v(sx * 0.29, 1.62, 0.14),
                v(sx * 0.22, 1.4, -0.1), v(sx * 0.22, 1.4, 0.1),
            ]);
        }
        s.convex(UL::Plate2, &[v(-0.09, 1.76, 0.13), v(0.09, 1.76, 0.13), v(-0.07, 1.48, 0.15), v(0.07, 1.48, 0.15), v(0.0, 1.76, 0.2)]);
    });
    let torso = b.abs("torso", Some(pel), v(0.0, 1.92, 0.0), rx(0.40), |s| {
        // Wasp waist, then the ribcage swells into narrow, rounded shoulders.
        s.limb(UL::Dark, v(0.0, 1.8, 0.0), v(0.0, 2.2, 0.0), 0.1, 0.12);
        // Rounded ribcage and a broader upper chest instead of a faceted slab.
        s.ellipsoid(UL::Plate, v(0.0, 2.42, 0.0), v(0.24, 0.34, 0.18));
        s.ellipsoid(UL::Plate, v(0.0, 2.74, 0.0), v(0.29, 0.2, 0.19));
        s.tube(UL::Plate, v(0.0, 2.14, 0.0), v(0.0, 2.4, 0.0), 0.12, 0.2);
        // Hunched upper back.
        s.convex(UL::Plate2, &[
            v(-0.2, 2.46, -0.16), v(0.2, 2.46, -0.16), v(-0.15, 3.0, -0.3), v(0.15, 3.0, -0.3),
            v(-0.24, 2.8, -0.12), v(0.24, 2.8, -0.12), v(-0.12, 3.02, -0.18), v(0.12, 3.02, -0.18),
        ]);
        s.convex(UL::Plate2, &[
            v(-0.2, 2.3, 0.15), v(0.2, 2.3, 0.15), v(-0.3, 2.8, 0.22), v(0.3, 2.8, 0.22),
            v(-0.2, 2.3, 0.1), v(0.2, 2.3, 0.1), v(-0.3, 2.8, 0.16), v(0.3, 2.8, 0.16),
        ]);
        s.block(UL::Glow, v(0.0, 2.55, 0.215), v(0.016, 0.2, 0.01));
        s.block(UL::Dark, v(0.0, 2.95, 0.0), v(0.06, 0.1, 0.06));
        for sx in [-1.0f32, 1.0] {
            // Round shoulder joint with a slim armour cap.
            s.ball(UL::Plate, v(sx * 0.33, 2.78, 0.0), 0.15);
            s.convex(UL::Plate, &[
                v(sx * 0.25, 2.95, -0.16), v(sx * 0.25, 2.95, 0.17), v(sx * 0.47, 2.86, -0.12), v(sx * 0.47, 2.86, 0.14),
                v(sx * 0.25, 2.72, -0.14), v(sx * 0.25, 2.72, 0.15), v(sx * 0.44, 2.66, -0.1), v(sx * 0.44, 2.66, 0.12),
            ]);
            if bastion {
                s.spike(UL::Plate2, v(sx * 0.43, 2.88, 0.12), v(sx * 0.54, 3.0, 0.52), v(0.05, 0.0, 0.0), v(0.0, 0.045, 0.0));
                s.block(UL::Glow, v(sx * 0.37, 2.95, 0.0), v(0.09, 0.01, 0.14));
            }
        }
        if !bastion {
            // The tall folded shoulder pylon of Unit-01.
            s.convex(UL::Plate, &[
            v(0.3, 2.92, -0.2), v(0.5, 2.92, -0.2), v(0.5, 2.92, 0.14), v(0.3, 2.92, 0.14),
                v(0.37, 3.72, -0.3), v(0.5, 3.72, -0.3), v(0.5, 3.55, -0.1), v(0.37, 3.55, -0.1),
            ]);
            s.block(UL::Glow, v(0.505, 3.25, -0.16), v(0.01, 0.28, 0.028));
        }
        // Back plate, umbilical socket and the cable stub.
        s.block(UL::Plate2, v(0.0, 2.52, -0.25), v(0.2, 0.3, 0.06));
        s.block(UL::Dark, v(0.0, 2.55, -0.33), v(0.08, 0.08, 0.045));
        let cable = [v(0.0, 2.55, -0.4), v(0.0, 2.85, -0.7), v(0.0, 2.75, -1.05), v(0.0, 2.3, -1.25), v(0.0, 1.7, -1.25)];
        for w in cable.windows(2) {
            s.beam(UL::Cable, w[0], w[1], 0.04);
        }
    });
    b.abs("head", Some(torso), v(0.0, 2.95, 0.02), rx(-0.16), |s| {
        // A small, tapered head: chin forward, narrow crown.
        s.convex(UL::Plate, &[
            v(-0.1, 3.0, -0.14), v(0.1, 3.0, -0.14), v(-0.085, 3.4, -0.12), v(0.085, 3.4, -0.12),
            v(-0.11, 3.0, 0.13), v(0.11, 3.0, 0.13), v(-0.09, 3.38, 0.17), v(0.09, 3.38, 0.17),
        ]);
        s.convex(UL::Plate2, &[
            v(-0.07, 3.03, 0.12), v(0.07, 3.03, 0.12), v(-0.08, 3.28, 0.16), v(0.08, 3.28, 0.16),
            v(-0.05, 2.99, 0.3), v(0.05, 2.99, 0.3), v(-0.04, 3.08, 0.3), v(0.04, 3.08, 0.3),
        ]);
        s.block(UL::Dark, v(0.0, 3.24, 0.178), v(0.1, 0.035, 0.008));
        s.block(UL::Dark, v(0.0, 3.07, 0.3), v(0.035, 0.005, 0.005));
        for sx in [-1.0f32, 1.0] {
            s.block(UL::Eye, v(sx * 0.06, 3.245, 0.185), v(0.035, 0.01, 0.008));
            if bastion {
                s.block(UL::Eye, v(sx * 0.05, 3.18, 0.182), v(0.03, 0.008, 0.008));
                s.spike(UL::Plate2, v(sx * 0.07, 3.4, 0.03), v(sx * 0.3, 3.78, 0.16), v(0.0, 0.0, 0.05), v(0.04, 0.0, 0.0));
            }
            s.block(UL::Plate2, v(sx * 0.12, 3.18, 0.0), v(0.018, 0.1, 0.1));
        }
        if !bastion {
            s.spike(UL::Plate, v(0.0, 3.4, 0.08), v(0.0, 3.92, 0.34), v(0.04, 0.0, 0.0), v(0.0, 0.0, 0.055));
        } else {
            s.block(UL::Glow, v(0.0, 3.42, 0.0), v(0.012, 0.016, 0.12));
        }
    });
    for (si, sx) in [(0usize, -1.0f32), (1, 1.0)] {
        let s0 = v(sx * 0.38, 2.78, 0.0);
        let e0 = v(sx * 0.42, 1.8, 0.04);
        let w0 = v(sx * 0.42, 0.84, 0.2);
        let up = b.abs(if si == 0 { "arm-l-up" } else { "arm-r-up" }, Some(torso), s0, rx(-0.34), |s| {
            s.ball(UL::Dark, s0, 0.075);
            s.tube(UL::Plate, s0, e0, 0.072, 0.05);
            s.block(UL::Plate2, (s0 + e0) * 0.5 + v(sx * 0.05, 0.12, 0.0), v(0.02, 0.2, 0.06));
        });
        b.abs(if si == 0 { "arm-l-lo" } else { "arm-r-lo" }, Some(up), e0, rx(0.0), |s| {
            s.ball(UL::Plate, e0, 0.075);
            s.tube(UL::Plate, e0, w0, 0.056, 0.038);
            s.limb(UL::Plate2, e0 + v(sx * 0.05, -0.05, 0.0), w0 + v(sx * 0.04, 0.12, 0.0), 0.022, 0.02);
            s.block(UL::Dark, w0 + v(0.0, -0.08, 0.02), v(0.04, 0.08, 0.035));
            for k in [-1.0f32, 0.0, 1.0] {
                s.limb(UL::Dark, w0 + v(k * 0.03, -0.14, 0.03), w0 + v(k * 0.04, -0.4, 0.1), 0.012, 0.007);
            }
        });
    }
    for (si, sx) in [(0usize, -1.0f32), (1, 1.0)] {
        let h0 = v(sx * 0.15, 1.62, 0.0);
        let k0 = v(sx * 0.17, 0.88, 0.1);
        let a0 = v(sx * 0.17, 0.22, -0.04);
        let up = b.abs(if si == 0 { "leg-l-up" } else { "leg-r-up" }, Some(pel), h0, Quat::IDENTITY, |s| {
            s.ball(UL::Dark, h0, 0.085);
            s.tube(UL::Plate, h0, k0, 0.1, 0.066);
            s.limb2(UL::Plate2, h0 + v(0.0, -0.12, 0.08), k0 + v(0.0, 0.1, 0.07), Vec2::new(0.05, 0.02), Vec2::new(0.045, 0.02));
        });
        b.abs(if si == 0 { "leg-l-lo" } else { "leg-r-lo" }, Some(up), k0, Quat::IDENTITY, |s| {
            s.ball(UL::Plate, k0, 0.075);
            s.tube(UL::Plate, k0, a0, 0.074, 0.048);
            s.block(UL::Plate2, (k0 + a0) * 0.5 + v(0.0, 0.05, -0.07), v(0.045, 0.2, 0.03));
            s.spike(UL::Plate2, k0 + v(0.0, 0.0, 0.08), k0 + v(0.0, 0.07, 0.26), v(0.04, 0.0, 0.0), v(0.0, 0.04, 0.0));
            // Foot: heel block + tapered toe.
            s.convex(UL::Plate2, &[
                v(sx * 0.17 - 0.07, 0.0, -0.1), v(sx * 0.17 + 0.07, 0.0, -0.1), v(sx * 0.17 - 0.06, 0.13, -0.07), v(sx * 0.17 + 0.06, 0.13, -0.07),
                v(sx * 0.17 - 0.055, 0.0, 0.36), v(sx * 0.17 + 0.055, 0.0, 0.36), v(sx * 0.17 - 0.05, 0.06, 0.33), v(sx * 0.17 + 0.05, 0.06, 0.33),
            ]);
        });
    }
    // Smooth shading on the armour so the Eva reads organic, not faceted.
    for p in &mut b.parts {
        p.set.smooth(&[UL::Plate, UL::Plate2]);
    }
    Rig { parts: b.parts }
}

// ------------------------------------------------------------- Sachiel

fn sachiel() -> Rig {
    let mut b = B::new();
    let pel = b.abs("pelvis", None, v(0.0, 2.05, 0.0), Quat::IDENTITY, |s| {
        s.block(UL::Hide, v(0.0, 2.1, 0.0), v(0.34, 0.14, 0.2));
        s.block(UL::Dark, v(0.0, 1.95, 0.0), v(0.22, 0.12, 0.14));
    });
    let torso = b.abs("torso", Some(pel), v(0.0, 2.3, 0.0), rx(0.52), |s| {
        s.limb(UL::Dark, v(0.0, 2.2, 0.0), v(0.0, 2.75, 0.0), 0.2, 0.28);
        s.convex(UL::Hide, &[
            v(-0.3, 2.6, -0.2), v(0.3, 2.6, -0.2), v(0.3, 2.6, 0.2), v(-0.3, 2.6, 0.2),
            v(-0.66, 3.4, -0.4), v(0.66, 3.4, -0.4), v(0.66, 3.4, 0.4), v(-0.66, 3.4, 0.4),
        ]);
        // Rib bars and the claw socket around the core.
        for k in 0..4 {
            let y = 2.72 + 0.14 * k as f32;
            let w = 0.28 + 0.07 * k as f32;
            s.block(UL::Bone, v(0.0, y, 0.2 + (y - 2.6) * 0.24), v(w, 0.022, 0.05));
        }
        let cc = v(0.0, 3.0, 0.5);
        s.core(cc, 0.31);
        for k in 0..7 {
            let a = k as f32 / 7.0 * std::f32::consts::TAU + 0.2;
            let (ca, sa) = (a.cos(), a.sin());
            s.spike(UL::Bone, cc + v(ca * 0.3, sa * 0.3, -0.02), cc + v(ca * 0.58, sa * 0.58, 0.1), v(0.0, 0.0, 0.05), v(-sa * 0.05, ca * 0.05, 0.0));
        }
        for sx in [-1.0f32, 1.0] {
            // The huge bone shoulder masses sweeping up and back.
            s.convex(UL::Bone, &[
                v(sx * 0.4, 3.0, 0.25), v(sx * 0.4, 3.0, -0.2), v(sx * 0.55, 3.45, 0.25), v(sx * 0.55, 3.45, -0.2),
                v(sx * 1.45, 4.05, 0.1), v(sx * 1.52, 4.18, -0.5), v(sx * 1.2, 3.55, 0.05), v(sx * 1.25, 3.5, -0.42),
            ]);
            s.block(UL::Dark, v(sx * 0.98, 3.62, 0.1), v(0.07, 0.07, 0.05));
            s.block(UL::Dark, v(sx * 1.2, 3.85, 0.06), v(0.05, 0.05, 0.04));
            s.spike(UL::Bone, v(sx * 0.3, 3.3, -0.3), v(sx * 0.4, 3.9, -0.8), v(0.06, 0.0, 0.0), v(0.0, 0.0, 0.06));
        }
        for k in 0..3 {
            let y = 3.0 + 0.16 * k as f32;
            s.spike(UL::Bone, v(0.0, y, -0.4), v(0.0, y + 0.3, -0.85), v(0.07, 0.0, 0.0), v(0.0, 0.0, 0.06));
        }
    });
    b.abs("head", Some(torso), v(0.0, 3.35, 0.2), rx(-0.25), |s| {
        s.limb(UL::Hide, v(0.0, 3.3, 0.1), v(0.0, 3.7, 0.2), 0.16, 0.22);
        // Bird skull: a domed cranium, a long hooked beak, deep hollow sockets.
        s.convex(UL::Bone, &[
            v(-0.28, 3.6, -0.06), v(0.28, 3.6, -0.06), v(-0.34, 4.0, -0.02), v(0.34, 4.0, -0.02),
            v(-0.25, 3.56, 0.4), v(0.25, 3.56, 0.4), v(-0.29, 4.04, 0.36), v(0.29, 4.04, 0.36),
            v(0.0, 4.14, 0.1),
        ]);
        // Upper beak, curving down to a point, and a shorter lower mandible.
        s.convex(UL::Bone, &[
            v(-0.2, 3.98, 0.36), v(0.2, 3.98, 0.36), v(-0.19, 3.62, 0.38), v(0.19, 3.62, 0.38),
            v(-0.05, 3.9, 1.0), v(0.05, 3.9, 1.0), v(0.0, 3.52, 1.18),
        ]);
        s.convex(UL::Bone, &[
            v(-0.14, 3.6, 0.36), v(0.14, 3.6, 0.36), v(-0.12, 3.5, 0.38), v(0.12, 3.5, 0.38),
            v(-0.03, 3.5, 0.86), v(0.03, 3.5, 0.86), v(0.0, 3.42, 0.84),
        ]);
        for sx in [-1.0f32, 1.0] {
            // Hollow sockets with a brow ridge and a faint red eye deep inside.
            s.block(UL::Dark, v(sx * 0.17, 3.84, 0.42), v(0.085, 0.11, 0.05));
            s.block(UL::Bone, v(sx * 0.17, 3.98, 0.43), v(0.11, 0.03, 0.05));
            s.block(UL::Eye, v(sx * 0.17, 3.82, 0.46), v(0.02, 0.02, 0.01));
            s.spike(UL::Bone, v(sx * 0.3, 3.78, 0.0), v(sx * 0.6, 3.7, -0.36), v(0.0, 0.05, 0.0), v(0.0, 0.0, 0.05));
        }
        for k in [-1.0f32, 0.0, 1.0] {
            s.spike(UL::Bone, v(k * 0.06, 3.5, 0.5), v(k * 0.07, 3.26, 0.58), v(0.025, 0.0, 0.0), v(0.0, 0.0, 0.025));
        }
    });
    for (si, sx) in [(0usize, -1.0f32), (1, 1.0)] {
        let s0 = v(sx * 0.72, 3.1, 0.0);
        let e0 = v(sx * 0.92, 1.95, 0.0);
        let w0 = v(sx * 0.92, 0.75, 0.3);
        let up = b.abs(if si == 0 { "arm-l-up" } else { "arm-r-up" }, Some(torso), s0, rx(-0.58), |s| {
            s.ball(UL::Dark, s0, 0.15);
            s.limb(UL::Hide, s0, e0, 0.14, 0.1);
        });
        b.abs(if si == 0 { "arm-l-lo" } else { "arm-r-lo" }, Some(up), e0, Quat::IDENTITY, |s| {
            s.ball(UL::Dark, e0, 0.1);
            s.limb(UL::Hide, e0, w0, 0.1, 0.065);
            s.spike(UL::Bone, e0 + v(0.0, -0.12, -0.08), e0 + v(0.0, 0.1, -0.5), v(0.05, 0.0, 0.0), v(0.0, 0.0, 0.04));
            for k in [-1.0f32, 0.0, 1.0] {
                s.spike(UL::Bone, w0 + v(k * 0.05, 0.0, 0.0), w0 + v(k * 0.09, -0.5, 0.28), v(0.025, 0.0, 0.0), v(0.0, 0.0, 0.03));
            }
        });
    }
    for (si, sx) in [(0usize, -1.0f32), (1, 1.0)] {
        let h0 = v(sx * 0.3, 2.05, 0.0);
        let k0 = v(sx * 0.34, 1.12, 0.22);
        let a0 = v(sx * 0.36, 0.2, -0.05);
        let up = b.abs(if si == 0 { "leg-l-up" } else { "leg-r-up" }, Some(pel), h0, Quat::IDENTITY, |s| {
            s.ball(UL::Dark, h0, 0.15);
            s.limb(UL::Hide, h0, k0, 0.17, 0.12);
        });
        b.abs(if si == 0 { "leg-l-lo" } else { "leg-r-lo" }, Some(up), k0, Quat::IDENTITY, |s| {
            s.ball(UL::Dark, k0, 0.11);
            s.limb(UL::Hide, k0, a0, 0.12, 0.08);
            s.spike(UL::Bone, k0 + v(0.0, 0.0, 0.1), k0 + v(0.0, 0.18, 0.48), v(0.06, 0.0, 0.0), v(0.0, 0.05, 0.0));
            s.convex(UL::Dark, &[
                v(sx * 0.36 - 0.1, 0.0, -0.18), v(sx * 0.36 + 0.1, 0.0, -0.18), v(sx * 0.36 - 0.08, 0.2, -0.1), v(sx * 0.36 + 0.08, 0.2, -0.1),
                v(sx * 0.36 - 0.08, 0.0, 0.5), v(sx * 0.36 + 0.08, 0.0, 0.5), v(sx * 0.36 - 0.05, 0.08, 0.42), v(sx * 0.36 + 0.05, 0.08, 0.42),
            ]);
            for k in [-1.0f32, 0.0, 1.0] {
                s.spike(UL::Bone, v(sx * 0.36 + k * 0.06, 0.05, 0.48), v(sx * 0.36 + k * 0.08, 0.02, 0.8), v(0.02, 0.0, 0.0), v(0.0, 0.03, 0.0));
            }
        });
    }
    Rig { parts: b.parts }
}

// ------------------------------------------------------------ Shamshel

pub const SEGMENTS: usize = 8;
pub const S_HEAD: usize = SEGMENTS;
pub const S_WHIP_L: usize = SEGMENTS + 1; // 3 parts
pub const S_WHIP_R: usize = SEGMENTS + 4; // 3 parts
pub const S_LEG: usize = SEGMENTS + 7; // 6 legs: (segment pair, side) in order
pub const S_PARTS: usize = S_LEG + 6;
/// Overall size of the Splinter relative to its authored dimensions.
pub const SPLINTER_SCALE: f32 = 1.2;
/// Segments that carry a leg pair.
const LEG_SEGS: [usize; 3] = [1, 3, 5];
const SEG_L: f32 = 0.46;
/// Body radius at the start of each segment (and the end of the last).
const SEG_R: [f32; SEGMENTS + 1] = [0.24, 0.3, 0.38, 0.46, 0.52, 0.56, 0.56, 0.54, 0.48];
const SEG_REST: [f32; SEGMENTS] = [0.04, 0.03, 0.02, 0.0, -0.02, -0.03, -0.03, -0.02];

/// A low, wide, many-legged Angel: flat segmented body held a metre off the
/// street on six legs, a fan-winged head with a core in its mouth, two whips.
fn shamshel() -> Rig {
    let mut b = B::new();
    let mut parent: Option<usize> = None;
    for i in 0..SEGMENTS {
        let (r0, r1) = (SEG_R[i], SEG_R[i + 1]);
        let offset = if i == 0 { v(0.0, 1.26, -2.1) } else { v(0.0, 0.0, SEG_L) };
        let idx = b.local("segment", parent, offset, rx(SEG_REST[i]), |s| {
            // Flat, wide cross-section (x 1.4 r, y 0.75 r).
            let ring = |z: f32, r: f32| -> Vec<Vec3> {
                (0..8).map(|k| {
                    let a = k as f32 / 8.0 * std::f32::consts::TAU + 0.39;
                    v(a.cos() * r * 1.4, a.sin() * r * 0.75, z)
                }).collect()
            };
            let mut pts = ring(0.0, r0);
            pts.extend(ring(SEG_L, r1));
            s.convex(UL::Hide, &pts);
            // Chitin band at the joint, a hooked dorsal spine and flank plates.
            let mut band = ring(0.0, r0 + 0.05);
            band.extend(ring(0.1, r0 + 0.04));
            s.convex(UL::Bone, &band);
            if i % 2 == 1 {
                s.spike(UL::Bone, v(0.0, r0 * 0.7, 0.22), v(0.0, r0 * 0.7 + 0.38, -0.12), v(0.07, 0.0, 0.0), v(0.0, 0.0, 0.1));
            }
            for sx in [-1.0f32, 1.0] {
                s.spike(UL::Bone, v(sx * r0 * 1.3, 0.05, 0.2), v(sx * (r0 * 1.3 + 0.3), 0.12, 0.08), v(0.0, 0.0, 0.07), v(0.0, 0.07, 0.0));
            }
        });
        parent = Some(idx);
    }
    let head = b.local("head", parent, v(0.0, 0.0, SEG_L), rx(0.08), |s| {
        s.convex(UL::Hide, &[
            v(-0.5, -0.24, 0.0), v(0.5, -0.24, 0.0), v(-0.5, 0.3, 0.0), v(0.5, 0.3, 0.0),
            v(-0.36, -0.2, 0.74), v(0.36, -0.2, 0.74), v(-0.34, 0.26, 0.7), v(0.34, 0.26, 0.7),
        ]);
        for sx in [-1.0f32, 1.0] {
            // Broad swept wing-fan, flat and low.
            s.convex(UL::Hide, &[
                v(sx * 0.4, 0.0, 0.05), v(sx * 0.4, 0.3, 0.1), v(sx * 0.4, 0.0, 0.5),
                v(sx * 1.7, 0.1, -0.5), v(sx * 1.9, 0.34, -0.7), v(sx * 1.3, 0.05, 0.28), v(sx * 1.6, 0.0, -0.1),
            ]);
            s.spike(UL::Bone, v(sx * 1.0, 0.18, -0.2), v(sx * 1.5, 0.5, -0.95), v(0.0, 0.05, 0.0), v(0.0, 0.0, 0.07));
            s.ball(UL::Bone, v(sx * 0.62, 0.12, 0.2), 0.1);
        }
        // Rib teeth along the jaw, a visor slit and a crest spike.
        for k in -3..=3 {
            let x = k as f32 * 0.1;
            s.spike(UL::Bone, v(x, -0.18, 0.7), v(x, -0.5, 0.82), v(0.032, 0.0, 0.0), v(0.0, 0.0, 0.04));
        }
        s.block(UL::Dark, v(0.0, 0.16, 0.72), v(0.3, 0.025, 0.02));
        s.block(UL::Eye, v(0.0, 0.16, 0.74), v(0.14, 0.01, 0.01));
        s.spike(UL::Bone, v(0.0, 0.3, 0.1), v(0.0, 0.72, -0.35), v(0.07, 0.0, 0.0), v(0.0, 0.0, 0.08));
        s.core_clean(v(0.0, 0.02, 0.8), 0.27);
    });
    for sx in [-1.0f32, 1.0] {
        let mut wp = head;
        for j in 0..3 {
            let off = if j == 0 { v(sx * 0.7, 0.05, 0.3) } else { v(0.0, -0.95, 0.0) };
            let rest = if j == 0 { rx(-1.35) * rz(sx * 0.35) } else { rx(0.15) };
            wp = b.local("whip", Some(wp), off, rest, |s| {
                let w0 = 0.05 - 0.012 * j as f32;
                s.limb(UL::Whip, v(0.0, 0.0, 0.0), v(0.0, -0.95, 0.0), w0, w0 - 0.012);
                if j == 0 {
                    s.ball(UL::Bone, Vec3::ZERO, 0.1);
                }
                if j == 2 {
                    s.spike(UL::Whip, v(0.0, -0.95, 0.0), v(0.0, -1.3, 0.0), v(0.035, 0.0, 0.0), v(0.0, 0.0, 0.035));
                }
            });
        }
    }
    // Six splayed insect legs: thigh up and out, shin down to the street.
    // The body pivot sits 1 m above the ground, so the claw tip is at -1.
    for &seg in &LEG_SEGS {
        let r = SEG_R[seg];
        for sx in [-1.0f32, 1.0] {
            let reach = 0.18 * seg as f32;
            b.local("leg", Some(seg), v(sx * r * 1.25, -0.05, 0.22), Quat::IDENTITY, |s| {
                let knee = v(sx * 0.75, 0.42 + reach * 0.0, 0.08);
                let foot = v(sx * (1.35 + reach * 0.15), -0.96, 0.28);
                s.ball(UL::Bone, Vec3::ZERO, 0.11);
                s.limb(UL::Hide, Vec3::ZERO, knee, 0.1, 0.075);
                s.ball(UL::Bone, knee, 0.095);
                s.limb(UL::Hide, knee, foot, 0.07, 0.035);
                s.spike(UL::Bone, knee + v(0.0, 0.05, 0.0), knee + v(sx * 0.05, 0.3, -0.12), v(0.0, 0.0, 0.05), v(0.05, 0.0, 0.0));
                s.spike(UL::Bone, foot + v(0.0, 0.04, 0.0), foot + v(sx * 0.1, -0.06, 0.2), v(0.025, 0.0, 0.0), v(0.0, 0.02, 0.0));
            });
        }
    }
    Rig { parts: b.parts }
}

pub fn build(kind: UnitKind) -> Rig {
    match kind {
        UnitKind::Coil | UnitKind::Bastion => eva(kind),
        UnitKind::Mass => sachiel(),
        UnitKind::Splinter => shamshel().scaled(SPLINTER_SCALE),
    }
}

// ------------------------------------------------------------ Animation

/// Everything the pose needs, all from the existing visual state.
#[derive(Clone, Copy, Debug, Default)]
pub struct Anim {
    /// Seconds (idle sway).
    pub t: f32,
    /// Walk phase in radians.
    pub walk: f32,
    /// 0 standing .. 1 walking.
    pub moving: f32,
    /// Forward lean from acceleration: + speeding up, - braking.
    pub lean: f32,
    /// Wind-up progress 0..1 (0 when not winding up).
    pub wind: f32,
    /// Strike progress 0..1, negative when not striking.
    pub strike: f32,
    /// Hit recoil envelope 0..1.
    pub hit: f32,
    /// Collapse progress 0..1.
    pub dead: f32,
}

#[derive(Clone, Debug)]
pub struct Pose {
    /// Whole-unit vertical drop (slump).
    pub dy: f32,
    /// Whole-unit pitch about the root pivot.
    pub pitch: f32,
    /// One local turn per part, applied after the rest rotation.
    pub rots: Vec<Quat>,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// 0 -> 1 -> 0 over k in 0..1; 0 outside.
fn bump(k: f32) -> f32 {
    if !(0.0..=1.0).contains(&k) { 0.0 } else { (k * PI).sin() }
}

/// -1 wound back .. +1 fully extended.
fn punch_curve(wind: f32, k: f32) -> f32 {
    if k >= 0.0 {
        if k < 0.4 {
            lerp(-1.0, 1.0, ease(k / 0.4))
        } else if k < 0.65 {
            1.0
        } else {
            lerp(1.0, 0.0, ease((k - 0.65) / 0.35))
        }
    } else {
        -wind
    }
}

fn humanoid(a: &Anim, big: bool) -> Pose {
    let n = 11;
    let mut rots = vec![Quat::IDENTITY; n];
    let idle = (a.t * 1.3).sin();
    let s = a.walk.sin() * a.moving;
    let c = a.walk.cos() * a.moving;
    let k = a.strike;
    let p = punch_curve(a.wind, k);
    let d = ease(a.dead);
    let swing = if big { 1.15 } else { 1.0 };

    rots[H_PELVIS] = ry(0.10 * s) * rz(0.04 * c) * rx(-0.05 * a.hit);
    let lean = 0.025 * idle - 0.22 * a.wind + 0.32 * bump(k) - 0.3 * a.hit + 0.85 * d;
    rots[H_TORSO] = rx(lean) * ry(-0.18 * p - 0.08 * s);
    rots[H_HEAD] = rx(0.03 * (a.t * 0.9).sin() - 0.32 * a.hit + 0.45 * d) * ry(0.1 * (a.t * 0.45).sin());

    // Right arm throws the punch; the left guards (Angels use both).
    let arm_r = if p < 0.0 { -p * 0.95 } else { -p * 1.55 * swing };
    let elbow_r = if p < 0.0 { -(0.25 + 0.85 * -p) } else { -(0.3 * (1.0 - p) + 0.06) };
    let p_l = if big { punch_curve(a.wind, if k >= 0.0 { (k - 0.06).max(0.0) } else { k }) } else { 0.0 };
    let guard = if big { if p_l < 0.0 { -p_l * 0.95 } else { -p_l * 1.45 } } else { -0.45 * a.wind.max(bump(k) * 0.5) };
    let elbow_l = if big { if p_l < 0.0 { -(0.25 + 0.85 * -p_l) } else { -(0.3 * (1.0 - p_l) + 0.06) } } else { -0.55 * a.wind.max(0.3 * bump(k)) - 0.2 };
    let hang = 0.04 * idle + 0.45 * a.hit - 0.2 * d;
    rots[H_ARM_R] = rx(arm_r - 0.4 * s + hang);
    rots[H_ARM_R + 1] = rx(elbow_r - 0.15 * a.hit);
    rots[H_ARM_L] = rx(guard + 0.4 * s + hang);
    rots[H_ARM_L + 1] = rx(elbow_l - 0.15 * a.hit);

    let brace = 0.18 * bump(k);
    let (thl, thr) = (0.5 * s * swing + brace, -0.5 * s * swing - brace * 0.5);
    let (kl, kr) = (0.8 * (-c).max(0.0) + 0.12 * a.wind, 0.8 * c.max(0.0));
    rots[H_LEG_L] = rx(lerp(thl, -1.3, d));
    rots[H_LEG_L + 1] = rx(lerp(kl, 2.0, d));
    rots[H_LEG_R] = rx(lerp(thr, -1.3, d));
    rots[H_LEG_R + 1] = rx(lerp(kr, 2.0, d));

    let drop = if big { 1.0 } else { 0.85 };
    // Gait: each footfall dips the pelvis, and the whole body leans into
    // the walk (more when speeding up, less when braking).
    let stride = if big { 0.12 } else { 0.10 };
    Pose {
        dy: -stride * s.abs() - drop * d,
        pitch: (0.05 * a.moving + 0.07 * a.lean) * (1.0 - d),
        rots,
    }
}

fn arthropod(a: &Anim, n: usize) -> Pose {
    let mut rots = vec![Quat::IDENTITY; n];
    let d = ease(a.dead);
    let k = a.strike;
    for i in 0..SEGMENTS {
        let f = i as f32;
        // Slither sideways, rear the front up on the wind-up, dive on the strike.
        let sway = 0.1 * (a.t * 1.1 - f * 0.55).sin() + 0.08 * (a.walk * 0.5 - f * 0.7).sin() * a.moving;
        let lunge = 0.13 * bump(k - f * 0.03);
        let rear = -0.1 * a.wind;
        let rec = -0.12 * a.hit;
        rots[i] = ry(sway) * rx(lunge + rear + rec + 0.03 * d) * rz(0.03 * (a.t * 0.8 + f * 0.7).sin());
    }
    rots[S_HEAD] = rx(0.05 * (a.t * 1.7).sin() + 0.3 * bump(k) - 0.15 * a.wind - 0.2 * a.hit + 0.15 * d);
    for (side, base) in [(-1.0f32, S_WHIP_L), (1.0, S_WHIP_R)] {
        for j in 0..3 {
            let jf = j as f32;
            let idle = 0.3 * (a.t * 1.9 + jf * 0.9 + side * 0.6).sin();
            let lash = 1.0 * bump(k) * (1.0 - jf * 0.25);
            let cock = 0.7 * a.wind;
            let side_sw = 0.2 * (a.t * 1.3 + side + jf).sin();
            rots[base + j] = rx(idle * (1.0 - 0.7 * d) - lash + cock * if j == 0 { 1.0 } else { 0.4 }) * rz(side_sw * side);
        }
    }
    // Legs step in alternating tripods while moving, splay out on death.
    for (li, leg) in (S_LEG..S_LEG + 6).enumerate() {
        let side = if li % 2 == 0 { -1.0f32 } else { 1.0 };
        let phase = a.walk + if (li / 2 + li % 2) % 2 == 0 { 0.0 } else { PI };
        let swing = 0.38 * phase.sin() * a.moving;
        let lift = 0.22 * phase.cos().max(0.0) * a.moving;
        rots[leg] = rx(swing + 0.08 * a.wind - 0.1 * bump(k)) * rz(side * (lift + 0.8 * d));
    }
    let step = 0.04 * (a.walk).sin().abs() * a.moving;
    Pose { dy: -0.3 * d - step - 0.06 * bump(k), pitch: 0.04 * a.lean * (1.0 - d), rots }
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
            assert!(rig.triangle_count() > 300 && rig.triangle_count() < 12000, "{kind:?}: {}", rig.triangle_count());
            for (i, p) in rig.parts.iter().enumerate() {
                assert!(p.parent.map_or(true, |q| q < i), "{kind:?} part {i} parent order");
                assert!(p.set.get(UL::Ink).hull && (p.name == "whip" || !p.set.get(UL::Ink).is_empty()), "{kind:?} {} has ink", p.name);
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
                continue; // pole sliver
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
