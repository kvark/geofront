//! Tokyo-3 skyline generator: armoured towers with ribbon windows and
//! curtain glass, hydraulic pop-up towers in their sleeves, lattice power
//! pylons with catenary cables, a far business district, a city-light plain
//! and ridge silhouettes ringing the basin. Reference: the NGE Tokyo-3 dusk
//! establishing shot and the Rebuild tower/wire frames (docs/DESIGN.md).
//!
//! Everything is deterministic: the same seed yields the same city.

use glam::{Vec2, Vec3};

use super::{Mesh, Rng, Surf};

/// World units per tactical grid cell (render::CELL; a test pins them equal).
pub const CELL: f32 = 2.0;
const GRID: i32 = 8;
/// Street-canyon rings around the 8x8 fight grid that get hero towers.
const MARGIN: i32 = 4;

/// One draw layer = one Blade geometry = one flat material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    ConcreteWarm,
    ConcreteCool,
    ConcreteDark,
    Glass,
    Steel,
    Beacon,
    Amber,
    Ink,
    FarTower,
    LightsWarm,
    LightsCyan,
    LightsRed,
    Ground,
    RidgeNear,
    RidgeFar,
    Water,
    Forest,
    Pyramid,
    ShaftGlow,
    Soot,
    SootMid,
    Sheet,
    Pipe,
    Ember,
    Smoke,
}

pub const LAYERS: [Layer; 25] = [
    Layer::ConcreteWarm,
    Layer::ConcreteCool,
    Layer::ConcreteDark,
    Layer::Glass,
    Layer::Steel,
    Layer::Beacon,
    Layer::Amber,
    Layer::Ink,
    Layer::FarTower,
    Layer::LightsWarm,
    Layer::LightsCyan,
    Layer::LightsRed,
    Layer::Ground,
    Layer::RidgeNear,
    Layer::RidgeFar,
    Layer::Water,
    Layer::Forest,
    Layer::Pyramid,
    Layer::ShaftGlow,
    Layer::Soot,
    Layer::SootMid,
    Layer::Sheet,
    Layer::Pipe,
    Layer::Ember,
    Layer::Smoke,
];

pub struct MatSpec {
    pub color: [f32; 4],
    pub metalness: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
}

impl Layer {
    pub fn name(self) -> &'static str {
        match self {
            Layer::ConcreteWarm => "concrete-warm",
            Layer::ConcreteCool => "concrete-cool",
            Layer::ConcreteDark => "concrete-dark",
            Layer::Glass => "glass",
            Layer::Steel => "steel",
            Layer::Beacon => "beacon",
            Layer::Amber => "amber",
            Layer::Ink => "ink",
            Layer::FarTower => "far-tower",
            Layer::LightsWarm => "lights-warm",
            Layer::LightsCyan => "lights-cyan",
            Layer::LightsRed => "lights-red",
            Layer::Ground => "ground",
            Layer::RidgeNear => "ridge-near",
            Layer::RidgeFar => "ridge-far",
            Layer::Water => "water",
            Layer::Forest => "forest",
            Layer::Pyramid => "pyramid",
            Layer::ShaftGlow => "shaft-glow",
            Layer::Soot => "soot",
            Layer::SootMid => "soot-mid",
            Layer::Sheet => "sheet",
            Layer::Pipe => "pipe",
            Layer::Ember => "ember",
            Layer::Smoke => "smoke",
        }
    }

    pub fn spec(self) -> MatSpec {
        let m = |c: [f32; 3], metalness: f32, roughness: f32, emissive: [f32; 3]| MatSpec {
            color: [c[0], c[1], c[2], 1.0],
            metalness,
            roughness,
            emissive,
        };
        match self {
            // Pale armoured concrete, three dusk-lit tones.
            Layer::ConcreteWarm => m([0.86, 0.78, 0.70], 0.0, 0.9, [0.0; 3]),
            Layer::ConcreteCool => m([0.78, 0.80, 0.86], 0.0, 0.9, [0.0; 3]),
            Layer::ConcreteDark => m([0.34, 0.33, 0.38], 0.0, 0.9, [0.0; 3]),
            Layer::Glass => m([0.10, 0.66, 0.82], 0.3, 0.3, [0.0; 3]),
            Layer::Steel => m([0.17, 0.18, 0.22], 0.2, 0.7, [0.0; 3]),
            Layer::Beacon => m([1.0, 1.0, 1.0], 0.0, 1.0, [9.0, 0.25, 0.15]),
            Layer::Amber => m([1.0, 1.0, 1.0], 0.0, 1.0, [4.5, 1.6, 0.18]),
            Layer::Ink => m([0.0, 0.0, 0.0], 0.0, 1.0, [0.0; 3]),
            // Far silhouettes: dark violet body lifted by a flat haze glow.
            Layer::FarTower => m([0.22, 0.15, 0.17], 0.0, 1.0, [0.62, 0.24, 0.2]),
            Layer::LightsWarm => m([1.0, 1.0, 1.0], 0.0, 1.0, [3.4, 1.7, 0.45]),
            Layer::LightsCyan => m([1.0, 1.0, 1.0], 0.0, 1.0, [0.5, 2.4, 3.0]),
            Layer::LightsRed => m([1.0, 1.0, 1.0], 0.0, 1.0, [3.8, 0.35, 0.3]),
            Layer::Ground => m([0.05, 0.04, 0.07], 0.0, 1.0, [0.05, 0.02, 0.06]),
            Layer::RidgeNear => m([0.20, 0.08, 0.10], 0.0, 1.0, [1.0, 0.30, 0.2]),
            Layer::RidgeFar => m([0.30, 0.12, 0.14], 0.0, 1.0, [2.1, 0.66, 0.42]),
            // Geofront underground materials (empty in battle/surface views).
            Layer::Water => m([0.04, 0.32, 0.62], 0.12, 0.05, [0.10, 0.55, 0.85]),
            Layer::Forest => m([0.32, 0.62, 0.12], 0.0, 0.92, [0.30, 1.35, 0.12]),
            Layer::Pyramid => m([0.22, 0.25, 0.31], 0.22, 0.56, [0.02, 0.02, 0.03]),
            Layer::ShaftGlow => m([1.0, 0.94, 0.78], 0.0, 1.0, [2.8, 2.35, 1.55]),
            // Mission scars: soot decals and repair sheeting.
            Layer::Soot => m([0.018, 0.017, 0.018], 0.0, 1.0, [0.0; 3]),
            Layer::SootMid => m([0.055, 0.052, 0.052], 0.0, 1.0, [0.0; 3]),
            // Safety-orange repair sheeting, matte.
            Layer::Sheet => m([0.96, 0.38, 0.05], 0.0, 0.92, [0.04, 0.01, 0.0]),
            Layer::Pipe => m([0.10, 0.10, 0.11], 0.25, 0.6, [0.0; 3]),
            Layer::Ember => m([1.0, 0.48, 0.10], 0.0, 0.5, [5.5, 1.6, 0.18]),
            // Thin smoke plume above scorched and collapsed blocks.
            Layer::Smoke => m([0.55, 0.53, 0.54], 0.0, 1.0, [0.12, 0.11, 0.12]),
        }
    }

    fn index(self) -> usize {
        LAYERS.iter().position(|&l| l == self).unwrap_or(0)
    }
}

/// A set of meshes, one per [Layer].
#[derive(Clone, Debug)]
pub struct LayerSet {
    meshes: Vec<Mesh>,
}

impl LayerSet {
    pub fn new() -> Self {
        Self { meshes: { let mut v = vec![Mesh::default(); LAYERS.len()]; v[Layer::Ink.index()].hull = true; v } }
    }
    pub fn m(&mut self, l: Layer) -> &mut Mesh {
        &mut self.meshes[l.index()]
    }
    pub fn get(&self, l: Layer) -> &Mesh {
        &self.meshes[l.index()]
    }
    /// Non-empty layers, in draw order.
    pub fn layers(&self) -> impl Iterator<Item = (Layer, &Mesh)> {
        LAYERS.iter().map(|&l| (l, self.get(l))).filter(|(_, m)| !m.is_empty())
    }
    pub fn triangle_count(&self) -> usize {
        self.meshes.iter().map(Mesh::triangle_count).sum()
    }
}

impl Default for LayerSet {
    fn default() -> Self {
        Self::new()
    }
}

/// A pop-up tower instance: the body model slides in and out of its sleeve.
#[derive(Clone, Copy, Debug)]
pub struct PopupSpec {
    pub variant: usize,
    /// Footprint centre at street level.
    pub pos: Vec3,
    pub height: f32,
    /// Lowest raised fraction of the cycle (0 = fully retracted).
    pub lo: f32,
    pub phase: f32,
    pub period: f32,
}

impl PopupSpec {
    /// Raised fraction at time t seconds: smooth ease between lo and 1 with
    /// a dwell at both ends (smoothstep of a triangle wave).
    pub fn extension(&self, t: f32) -> f32 {
        let x = (t / self.period + self.phase).rem_euclid(1.0);
        let tri = 1.0 - (2.0 * x - 1.0).abs();
        let s = (tri * 1.6 - 0.3).clamp(0.0, 1.0);
        let eased = s * s * (3.0 - 2.0 * s);
        self.lo + (1.0 - self.lo) * eased
    }

    /// World Y of the body's base when raised by 'e'.
    pub fn base_y(&self, e: f32) -> f32 {
        -self.height * (1.0 - e)
    }
}

/// One hero-ring tower footprint, used to place last-mission scars.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub x0: f32,
    pub z0: f32,
    pub x1: f32,
    pub z1: f32,
    pub height: f32,
    /// Distance in cells from the fight grid. 1 is the nearest ring.
    pub ring: i32,
}

impl Block {
    pub fn cx(self) -> f32 {
        (self.x0 + self.x1) * 0.5
    }
    pub fn cz(self) -> f32 {
        (self.z0 + self.z1) * 0.5
    }
    pub fn w(self) -> f32 {
        self.x1 - self.x0
    }
    pub fn d(self) -> f32 {
        self.z1 - self.z0
    }
}

pub struct Skyline {
    pub city: LayerSet,
    pub popup_models: Vec<LayerSet>,
    pub popups: Vec<PopupSpec>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Style {
    Slab,
    Stepped,
    Twin,
    Braced,
    Notch,
    Block,
}

fn pick_palette(rng: &mut Rng) -> Layer {
    let r = rng.f();
    if r < 0.45 {
        Layer::ConcreteWarm
    } else if r < 0.88 {
        Layer::ConcreteCool
    } else {
        Layer::ConcreteDark
    }
}

fn pick_style(rng: &mut Rng, h: f32) -> Style {
    if h < 7.5 {
        return Style::Block;
    }
    let r = rng.f();
    if h > 26.0 {
        if r < 0.3 { Style::Twin } else if r < 0.6 { Style::Notch } else if r < 0.8 { Style::Braced } else { Style::Slab }
    } else if r < 0.28 {
        Style::Slab
    } else if r < 0.5 {
        Style::Stepped
    } else if r < 0.72 {
        Style::Braced
    } else {
        Style::Notch
    }
}

/// Footprint rectangle (min xz, max xz) on the ground.
#[derive(Clone, Copy, Debug)]
struct Lot {
    x0: f32,
    z0: f32,
    x1: f32,
    z1: f32,
}

impl Lot {
    fn cx(&self) -> f32 {
        (self.x0 + self.x1) * 0.5
    }
    fn cz(&self) -> f32 {
        (self.z0 + self.z1) * 0.5
    }
    fn w(&self) -> f32 {
        self.x1 - self.x0
    }
    fn d(&self) -> f32 {
        self.z1 - self.z0
    }
}

/// Roof clutter: mechanical penthouse, water tank, antenna with a red
/// aircraft beacon. Gives each skyline silhouette its small-scale rhythm.
fn crown(set: &mut LayerSet, rng: &mut Rng, lot: Lot, y: f32, beacon_chance: f32) {
    let (cx, cz) = (lot.cx(), lot.cz());
    let (w, d) = (lot.w(), lot.d());
    // Perimeter parapet cornice so rooftops read crisply in the overview.
    let pt = 0.08;
    let ph = 0.26;
    if w > 0.6 && d > 0.6 {
        let m = set.m(Layer::ConcreteDark);
        m.cuboid_faces(Vec3::new(lot.x0, y, lot.z0), Vec3::new(lot.x1, y + ph, lot.z0 + pt), Surf::Plain, 0.5, true, false);
        m.cuboid_faces(Vec3::new(lot.x0, y, lot.z1 - pt), Vec3::new(lot.x1, y + ph, lot.z1), Surf::Plain, 0.5, true, false);
        m.cuboid_faces(Vec3::new(lot.x0, y, lot.z0 + pt), Vec3::new(lot.x0 + pt, y + ph, lot.z1 - pt), Surf::Plain, 0.5, true, false);
        m.cuboid_faces(Vec3::new(lot.x1 - pt, y, lot.z0 + pt), Vec3::new(lot.x1, y + ph, lot.z1 - pt), Surf::Plain, 0.5, true, false);
    }
    // Mechanical penthouse & upper service cap.
    let box_w = w * rng.range(0.24, 0.42);
    let box_d = d * rng.range(0.24, 0.42);
    let ox = rng.range(-0.22, 0.22) * w;
    let oz = rng.range(-0.22, 0.22) * d;
    let bh = rng.range(0.6, 1.5);
    let min = Vec3::new(cx + ox - box_w * 0.5, y, cz + oz - box_d * 0.5);
    set.m(Layer::ConcreteDark).cuboid(min, min + Vec3::new(box_w, bh, box_d), Surf::Plain, 0.5);
    set.m(Layer::Steel).cuboid(
        min + Vec3::new(0.04, bh, 0.04),
        min + Vec3::new(box_w - 0.04, bh + 0.14, box_d - 0.04),
        Surf::Plain,
        0.5,
    );
    // HVAC chiller pair or water tank on the opposite side of the roof.
    if rng.chance(0.55) {
        let p = Vec3::new(cx - ox * 1.15, y, cz - oz * 1.15);
        set.m(Layer::Steel).cylinder(p, w.min(d) * 0.11, rng.range(0.55, 0.95), 8, Surf::Plain, 0.5);
    } else if w > 1.0 && d > 1.0 {
        let hx = cx - ox * 0.9;
        let hz = cz - oz * 0.9;
        for dx in [-0.14f32, 0.14] {
            set.m(Layer::Steel).cuboid(
                Vec3::new(hx + dx - 0.10, y, hz - 0.18),
                Vec3::new(hx + dx + 0.10, y + 0.42, hz + 0.18),
                Surf::Plain,
                0.5,
            );
        }
    }
    // Wide flat roofs get a fortified NERV helipad / rooftop hatch frame.
    if w >= 1.55 && d >= 1.55 && rng.chance(0.45) {
        let pad = w.min(d) * 0.28;
        let pcx = cx - ox * 0.35;
        let pcz = cz - oz * 0.35;
        set.m(Layer::Steel).cuboid_faces(
            Vec3::new(pcx - pad, y, pcz - pad),
            Vec3::new(pcx + pad, y + 0.10, pcz + pad),
            Surf::Plain,
            0.5,
            true,
            false,
        );
        for &(sx, sz) in &[(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let corner = Vec3::new(pcx + sx * (pad - 0.06), y + 0.10, pcz + sz * (pad - 0.06));
            set.m(Layer::Amber).cuboid(corner - Vec3::splat(0.05), corner + Vec3::splat(0.05), Surf::Lamp, 0.5);
        }
    }
    if rng.chance(0.75) {
        let base = Vec3::new(cx + ox * 0.5, y + bh + 0.14, cz + oz * 0.5);
        let mast = rng.range(1.8, 5.2);
        set.m(Layer::Steel).beam(base, base + Vec3::Y * mast, 0.036, Surf::Plain);
        if rng.chance(beacon_chance) {
            let tip = base + Vec3::Y * mast;
            set.m(Layer::Beacon).cuboid(tip - Vec3::splat(0.075), tip + Vec3::splat(0.075), Surf::Lamp, 0.5);
        }
    }
}

/// Vertical glass curtain on one face of a shaft: Tokyo-3's cyan monolith
/// panels, inset from the edges so the concrete frames them.
fn glass_face(set: &mut LayerSet, min: Vec3, max: Vec3, face: u8, inset: f32, seed: f32) {
    let t = 0.05;
    let (y0, y1) = (min.y + 0.5, max.y - 0.3);
    if y1 <= y0 + 0.5 {
        return;
    }
    let g = set.m(Layer::Glass);
    match face {
        0 => g.cuboid_faces(Vec3::new(max.x, y0, min.z + inset), Vec3::new(max.x + t, y1, max.z - inset), Surf::Glass, seed, false, false),
        1 => g.cuboid_faces(Vec3::new(min.x - t, y0, min.z + inset), Vec3::new(min.x, y1, max.z - inset), Surf::Glass, seed, false, false),
        2 => g.cuboid_faces(Vec3::new(min.x + inset, y0, max.z), Vec3::new(max.x - inset, y1, max.z + t), Surf::Glass, seed, false, false),
        _ => g.cuboid_faces(Vec3::new(min.x + inset, y0, min.z - t), Vec3::new(max.x - inset, y1, min.z), Surf::Glass, seed, false, false),
    }
}

/// Add one concrete shaft (with ink hull) to the set. Returns nothing; the
/// shaft sits on 'y0' and tops out at 'y1'.
fn shaft(set: &mut LayerSet, pal: Layer, lot: Lot, y0: f32, y1: f32, cut: f32, seed: f32) {
    let mut mass = Mesh::default();
    mass.chamfered(Vec3::new(lot.x0, y0, lot.z0), Vec3::new(lot.x1, y1, lot.z1), cut, Surf::Concrete, seed);
    let hull = mass.to_hull();
    set.m(pal).append(&mass);
    set.m(Layer::Ink).append(&hull);
}

/// Pilasters: thin full-height piers proud of a face, marking floor modules.
fn fins(set: &mut LayerSet, rng: &mut Rng, lot: Lot, y0: f32, y1: f32, pal: Layer) {
    let n = 3 + (rng.next_u32() % 3) as i32;
    let on_x = rng.chance(0.5);
    for i in 0..n {
        let f = (i as f32 + 0.5) / n as f32;
        if on_x {
            let x = lot.x0 + lot.w() * (0.15 + 0.7 * f);
            set.m(pal).cuboid_faces(Vec3::new(x - 0.04, y0, lot.z1), Vec3::new(x + 0.04, y1, lot.z1 + 0.09), Surf::Plain, 0.5, true, false);
        } else {
            let z = lot.z0 + lot.d() * (0.15 + 0.7 * f);
            set.m(pal).cuboid_faces(Vec3::new(lot.x1, y0, z - 0.04), Vec3::new(lot.x1 + 0.09, y1, z + 0.04), Surf::Plain, 0.5, true, false);
        }
    }
}

/// One hero tower. 'h' is the roof height above street level.
fn tower(set: &mut LayerSet, rng: &mut Rng, lot: Lot, h: f32, style: Style) {
    let pal = pick_palette(rng);
    let seed = rng.f();
    let plinth = (h * 0.12).clamp(0.9, 2.2);
    // Armoured plinth: dark, slightly wider than the shaft, with steel corner buttresses.
    let pl = Lot { x0: lot.x0 - 0.04, z0: lot.z0 - 0.04, x1: lot.x1 + 0.04, z1: lot.z1 + 0.04 };
    shaft(set, Layer::ConcreteDark, pl, 0.0, plinth, 0.08, seed);
    set.m(Layer::Steel).cuboid_faces(
        Vec3::new(pl.x0 - 0.02, plinth - 0.14, pl.z0 - 0.02),
        Vec3::new(pl.x1 + 0.02, plinth + 0.04, pl.z1 + 0.02),
        Surf::Plain,
        0.5,
        true,
        false,
    );
    let body = Lot { x0: lot.x0 + 0.02, z0: lot.z0 + 0.02, x1: lot.x1 - 0.02, z1: lot.z1 - 0.02 };
    // Mid-tower armoured mechanical setback collar on tall Tokyo-3 skyscrapers.
    if h > 13.5 && !matches!(style, Style::Twin) {
        let my = plinth + (h - plinth) * 0.56;
        set.m(Layer::Steel).cuboid(
            Vec3::new(body.x0 - 0.04, my, body.z0 - 0.04),
            Vec3::new(body.x1 + 0.04, my + 0.55, body.z1 + 0.04),
            Surf::Plain,
            0.5,
        );
        if rng.chance(0.55) {
            let lamp = if rng.chance(0.6) { Layer::Amber } else { Layer::Beacon };
            set.m(lamp).cuboid(
                Vec3::new(body.x0 - 0.05, my + 0.22, body.z0 - 0.05),
                Vec3::new(body.x1 + 0.05, my + 0.30, body.z1 + 0.05),
                Surf::Lamp,
                0.5,
            );
        }
    }
    let (min, max) = (Vec3::new(body.x0, plinth, body.z0), Vec3::new(body.x1, h, body.z1));
    match style {
        Style::Block => {
            shaft(set, pal, body, plinth, h, 0.1, seed);
            // Horizontal armour louvres across the east/west faces.
            let rows = ((h - plinth) / 0.5) as i32;
            for r in 0..rows.min(8) {
                let y = plinth + 0.35 + r as f32 * 0.5;
                set.m(Layer::Steel).cuboid_faces(Vec3::new(body.x0 + 0.2, y, body.z1), Vec3::new(body.x1 - 0.2, y + 0.12, body.z1 + 0.05), Surf::Plain, 0.5, true, false);
            }
            if rng.chance(0.6) {
                let c = Vec3::new(body.x0 + rng.range(0.4, body.w() - 0.4), h, body.z0 + rng.range(0.4, body.d() - 0.4));
                set.m(Layer::Steel).cylinder(c, 0.35, 0.18, 10, Surf::Plain, 0.5);
                set.m(Layer::Steel).beam(c + Vec3::Y * 0.2, c + Vec3::new(0.3, 0.9, 0.1), 0.04, Surf::Plain);
            }
            // Amber hazard lamp strip on the plinth.
            set.m(Layer::Amber).cuboid(Vec3::new(body.x0 + 0.2, 0.55, pl.z1), Vec3::new(body.x1 - 0.2, 0.65, pl.z1 + 0.03), Surf::Lamp, 0.5);
            crown(set, rng, body, h, 0.2);
        }
        Style::Slab | Style::Notch | Style::Braced => {
            shaft(set, pal, body, plinth, h, 0.16, seed);
            fins(set, rng, body, plinth + 0.3, h - 0.2, pal);
            let face = (rng.next_u32() % 4) as u8;
            let inset = if style == Style::Notch { 0.14 } else { 0.3 };
            glass_face(set, min, max, face, inset, seed);
            if style == Style::Notch {
                // Balcony nubs down the glass edge, the Rebuild "notched" tower.
                let nubs = (((h - plinth) / 1.4) as i32).min(14);
                for k in 0..nubs {
                    let y = plinth + 0.8 + k as f32 * 1.4;
                    let (a, b) = match face {
                        0 => (Vec3::new(max.x, y, min.z + 0.02), Vec3::new(max.x + 0.16, y + 0.35, min.z + 0.26)),
                        1 => (Vec3::new(min.x - 0.16, y, min.z + 0.02), Vec3::new(min.x, y + 0.35, min.z + 0.26)),
                        2 => (Vec3::new(min.x + 0.02, y, max.z), Vec3::new(min.x + 0.26, y + 0.35, max.z + 0.16)),
                        _ => (Vec3::new(min.x + 0.02, y, min.z - 0.16), Vec3::new(min.x + 0.26, y + 0.35, min.z)),
                    };
                    set.m(Layer::ConcreteDark).cuboid_faces(a, b, Surf::Plain, 0.5, true, false);
                }
            }
            if style == Style::Braced {
                // Diagonal X-bracing on one face, bay height ~2.4 m.
                let bay = 2.4;
                let n = ((h - plinth) / bay) as i32;
                let (a0, a1, fixed, along_x) = if rng.chance(0.5) {
                    (body.x0 + 0.12, body.x1 - 0.12, body.z0 - 0.045, true)
                } else {
                    (body.z0 + 0.12, body.z1 - 0.12, body.x0 - 0.045, false)
                };
                for k in 0..n.min(12) {
                    let (ya, yb) = (plinth + k as f32 * bay, plinth + (k as f32 + 1.0) * bay);
                    let p = |a: f32, y: f32| if along_x { Vec3::new(a, y, fixed) } else { Vec3::new(fixed, y, a) };
                    set.m(Layer::Steel).beam(p(a0, ya), p(a1, yb), 0.05, Surf::Plain);
                    set.m(Layer::Steel).beam(p(a1, ya), p(a0, yb), 0.05, Surf::Plain);
                }
            }
            crown(set, rng, body, h, 0.45);
        }
        Style::Stepped => {
            let tiers = 2 + (rng.next_u32() % 2) as i32;
            let mut y = plinth;
            let mut cur = body;
            for t in 0..tiers {
                let top = if t == tiers - 1 { h } else { y + (h - plinth) * (0.62 - 0.2 * t as f32) };
                shaft(set, pal, cur, y, top, 0.14, seed + t as f32 * 0.07);
                glass_face(set, Vec3::new(cur.x0, y, cur.z0), Vec3::new(cur.x1, top, cur.z1), (t as u8 + 1) % 4, 0.22, seed);
                // Setback terrace rail.
                set.m(Layer::Steel).cuboid(Vec3::new(cur.x0, top, cur.z0), Vec3::new(cur.x1, top + 0.12, cur.z1), Surf::Plain, 0.5);
                y = top;
                let (sx, sz) = (cur.w() * 0.2, cur.d() * 0.2);
                cur = Lot { x0: cur.x0 + sx * 0.5, z0: cur.z0 + sz * 0.5, x1: cur.x1 - sx * 0.5, z1: cur.z1 - sz * 0.5 };
            }
            crown(set, rng, cur, h, 0.5);
        }
        Style::Twin => {
            let long_x = body.w() >= body.d();
            let (a, b) = if long_x {
                let m = body.cx();
                (Lot { x1: m - 0.12, ..body }, Lot { x0: m + 0.12, ..body })
            } else {
                let m = body.cz();
                (Lot { z1: m - 0.12, ..body }, Lot { z0: m + 0.12, ..body })
            };
            let (ha, hb) = (h, h * rng.range(0.78, 0.92));
            shaft(set, pal, a, plinth, ha, 0.1, seed);
            shaft(set, pal, b, plinth, hb, 0.1, seed + 0.3);
            glass_face(set, Vec3::new(a.x0, plinth, a.z0), Vec3::new(a.x1, ha, a.z1), if long_x { 2 } else { 0 }, 0.14, seed);
            glass_face(set, Vec3::new(b.x0, plinth, b.z0), Vec3::new(b.x1, hb, b.z1), if long_x { 3 } else { 1 }, 0.14, seed);
            // Sky bridge between the shafts.
            let by = h * 0.62;
            let (bmin, bmax) = if long_x {
                (Vec3::new(a.x1, by, body.z0 + 0.1), Vec3::new(b.x0, by + 1.1, body.z1 - 0.1))
            } else {
                (Vec3::new(body.x0 + 0.1, by, a.z1), Vec3::new(body.x1 - 0.1, by + 1.1, b.z0))
            };
            set.m(Layer::Steel).cuboid(bmin, bmax, Surf::Plain, 0.5);
            // Spires.
            for (l, top) in [(a, ha), (b, hb)] {
                let base = Vec3::new(l.cx(), top, l.cz());
                let mast = rng.range(3.0, 6.5);
                set.m(Layer::Steel).beam(base, base + Vec3::Y * mast, 0.04, Surf::Plain);
                let tip = base + Vec3::Y * mast;
                set.m(Layer::Beacon).cuboid(tip - Vec3::splat(0.08), tip + Vec3::splat(0.08), Surf::Lamp, 0.5);
            }
        }
    }
}

fn east_factor(cx: i32) -> bool {
    cx >= GRID
}

/// Hero canyon ring around the fight grid (same cells the Kenney pass used,
/// street and gameplay grid untouched). East of the grid the towers stay
/// low so the battle camera sees the sunset skyline over the street end.
fn hero_ring(set: &mut LayerSet, rng: &mut Rng, reserved: &[(i32, i32)], blocks: &mut Vec<Block>) {
    let mut taken = vec![false; ((GRID + 2 * MARGIN) * (GRID + 2 * MARGIN)) as usize];
    let idx = |x: i32, z: i32| ((x + MARGIN) * (GRID + 2 * MARGIN) + (z + MARGIN)) as usize;
    for x in -MARGIN..GRID + MARGIN {
        for z in -MARGIN..GRID + MARGIN {
            if !(x < 0 || z < 0 || x >= GRID || z >= GRID) || taken[idx(x, z)] {
                continue;
            }
            // Pop-up sites own their cell; the east end keeps an open boulevard
            // so the battle camera sees the pylons and the sunset down the street.
            if reserved.contains(&(x, z)) || (x >= GRID && (2..=6).contains(&z)) {
                continue;
            }
            let ring = (-x).max(x - (GRID - 1)).max((-z).max(z - (GRID - 1)));
            let allowed = if x < 0 { (2..=4).contains(&ring) } else { (1..=4).contains(&ring) };
            if !allowed {
                continue;
            }
            // Merge with the next cell along z into a slab when it is free.
            let mut span = 1;
            if z + 1 < GRID + MARGIN && !taken[idx(x, z + 1)] && !reserved.contains(&(x, z + 1)) && !(x >= GRID && (2..=6).contains(&(z + 1))) && rng.chance(0.38) {
                let ring2 = (-x).max(x - (GRID - 1)).max((-(z + 1)).max(z + 1 - (GRID - 1)));
                let ok = if x < 0 { (2..=4).contains(&ring2) } else { (1..=4).contains(&ring2) };
                if ok && (z + 1 < 0 || z + 1 >= GRID || x < 0 || x >= GRID) {
                    span = 2;
                }
            }
            for k in 0..span {
                taken[idx(x, z + k)] = true;
            }
            let inset = rng.range(0.0, 0.2);
            let lot = Lot {
                x0: x as f32 * CELL - CELL * 0.5 + inset * 0.5,
                z0: z as f32 * CELL - CELL * 0.5 + inset * 0.5,
                x1: x as f32 * CELL + CELL * 0.5 - inset * 0.5,
                z1: (z + span - 1) as f32 * CELL + CELL * 0.5 - inset * 0.5,
            };
            let h = if east_factor(x) {
                match ring {
                    1 => rng.range(3.2, 5.0),
                    2 => rng.range(4.0, 6.5),
                    3 => rng.range(5.0, 9.0),
                    _ => rng.range(6.0, 11.0),
                }
            } else {
                match ring {
                    1 => rng.range(8.5, 15.0),
                    2 => rng.range(13.0, 22.0),
                    3 => rng.range(17.5, 30.0),
                    _ => rng.range(23.0, 39.0),
                }
            };
            let style = pick_style(rng, h);
            tower(set, rng, lot, h, style);
            blocks.push(Block {
                x0: lot.x0,
                z0: lot.z0,
                x1: lot.x1,
                z1: lot.z1,
                height: h,
                ring,
            });
        }
    }
}

/// Hazard-striped sleeve + guide posts + hydraulic rams around a pop-up
/// tower footprint. Static: the body model slides inside it.
fn sleeve(set: &mut LayerSet, c: Vec3, w: f32, d: f32) {
    let g = 0.1;
    let (ox, oz) = (w * 0.5 + g + 0.2, d * 0.5 + g + 0.2);
    let (x0, x1, z0, z1) = (c.x - ox, c.x + ox, c.z - oz, c.z + oz);
    let t = 0.2;
    let (ya, yb) = (-0.6, 1.3);
    let walls = [
        (Vec3::new(x0, ya, z0), Vec3::new(x1, yb, z0 + t)),
        (Vec3::new(x0, ya, z1 - t), Vec3::new(x1, yb, z1)),
        (Vec3::new(x0, ya, z0 + t), Vec3::new(x0 + t, yb, z1 - t)),
        (Vec3::new(x1 - t, ya, z0 + t), Vec3::new(x1, yb, z1 - t)),
    ];
    for (a, b) in walls {
        set.m(Layer::ConcreteWarm).cuboid_faces(a, b, Surf::Plain, 0.5, true, false);
    }
    // Hazard stripes on the outer faces: alternating blocks of amber and
    // dark concrete along the rim, bold enough to read from the overview.
    let (sy0, sy1) = (yb - 0.62, yb - 0.1);
    let seg = 0.5;
    let nx = ((x1 - x0) / seg) as usize;
    let nz = ((z1 - z0) / seg) as usize;
    for i in 0..nx {
        let ax = x0 + i as f32 * seg;
        let l = if i % 2 == 0 { Layer::Amber } else { Layer::ConcreteDark };
        let surf = if i % 2 == 0 { Surf::Lamp } else { Surf::Plain };
        set.m(l).cuboid(Vec3::new(ax, sy0, z0 - 0.03), Vec3::new(ax + seg, sy1, z0 + 0.02), surf, 0.5);
        set.m(l).cuboid(Vec3::new(ax, sy0, z1 - 0.02), Vec3::new(ax + seg, sy1, z1 + 0.03), surf, 0.5);
    }
    for j in 0..nz {
        let az = z0 + j as f32 * seg;
        let l = if j % 2 == 0 { Layer::Amber } else { Layer::ConcreteDark };
        let surf = if j % 2 == 0 { Surf::Lamp } else { Surf::Plain };
        set.m(l).cuboid(Vec3::new(x0 - 0.03, sy0, az), Vec3::new(x0 + 0.02, sy1, az + seg), surf, 0.5);
        set.m(l).cuboid(Vec3::new(x1 - 0.02, sy0, az), Vec3::new(x1 + 0.03, sy1, az + seg), surf, 0.5);
    }
    // Hazard lamps on the rim: alternating amber blocks.
    let n = 9;
    for i in 0..n {
        let f = (i as f32 + 0.5) / n as f32;
        let (ax, az) = (x0 + (x1 - x0) * f, z0 + (z1 - z0) * f);
        set.m(Layer::Amber).cuboid(Vec3::new(ax - 0.12, yb, z0), Vec3::new(ax + 0.12, yb + 0.05, z0 + t), Surf::Lamp, 0.5);
        set.m(Layer::Amber).cuboid(Vec3::new(ax - 0.12, yb, z1 - t), Vec3::new(ax + 0.12, yb + 0.05, z1), Surf::Lamp, 0.5);
        set.m(Layer::Amber).cuboid(Vec3::new(x0, yb, az - 0.12), Vec3::new(x0 + t, yb + 0.05, az + 0.12), Surf::Lamp, 0.5);
        set.m(Layer::Amber).cuboid(Vec3::new(x1 - t, yb, az - 0.12), Vec3::new(x1, yb + 0.05, az + 0.12), Surf::Lamp, 0.5);
    }
    // Corner guide posts with brace rings and beacon caps.
    let post = 0.14;
    let ph = 6.5;
    for (px, pz) in [(x0, z0), (x1 - post, z0), (x0, z1 - post), (x1 - post, z1 - post)] {
        set.m(Layer::Steel).cuboid_faces(Vec3::new(px, yb, pz), Vec3::new(px + post, yb + ph, pz + post), Surf::Plain, 0.5, true, false);
        set.m(Layer::Beacon).cuboid(Vec3::new(px + 0.02, yb + ph, pz + 0.02), Vec3::new(px + post - 0.02, yb + ph + 0.14, pz + post - 0.02), Surf::Lamp, 0.5);
    }
    for k in 1..=2 {
        let y = yb + ph * k as f32 / 3.0;
        set.m(Layer::Steel).cuboid(Vec3::new(x0, y, z0), Vec3::new(x1, y + 0.06, z0 + 0.06), Surf::Plain, 0.5);
        set.m(Layer::Steel).cuboid(Vec3::new(x0, y, z1 - 0.06), Vec3::new(x1, y + 0.06, z1), Surf::Plain, 0.5);
    }
    // Hydraulic rams on the long sides: fat cylinder with a bright rod.
    for &(rx, rz) in &[(c.x, z0 - 0.12), (c.x, z1 + 0.12)] {
        set.m(Layer::Steel).cylinder(Vec3::new(rx, yb, rz), 0.13, 1.65, 10, Surf::Plain, 0.5);
        set.m(Layer::ConcreteCool).cylinder(Vec3::new(rx, yb + 1.65, rz), 0.06, 2.6, 8, Surf::Plain, 0.5);
    }
    // Armoured steel blast-collar apron flaring around the retractable shaft mouth.
    let ap = 0.20;
    set.m(Layer::Steel).cuboid_faces(
        Vec3::new(x0 - ap, 0.0, z0 - ap),
        Vec3::new(x1 + ap, 0.14, z1 + ap),
        Surf::Plain,
        0.5,
        true,
        false,
    );
    // Steel bumper ribs locking the shaft collar to the street deck.
    for &(bx, bz) in &[(x0 - ap, c.z), (x1 + ap - 0.18, c.z)] {
        set.m(Layer::ConcreteDark).cuboid_faces(
            Vec3::new(bx, 0.14, bz - 0.35),
            Vec3::new(bx + 0.16, 0.26, bz + 0.35),
            Surf::Plain,
            0.5,
            true,
            false,
        );
    }
}

/// Flush armoured street-level blast plates and recessed retraction-shaft
/// hatch seams bordering the Tokyo-3 battle block (kept low, y <= 0.07, so
/// street traffic, combat grid and sight lines stay completely clear).
fn street_blast_plates(set: &mut LayerSet) {
    // North & south perimeter sidewalk blast-hatch strips bordering the fight grid.
    for gz in [-1i32, GRID] {
        let zc = gz as f32 * CELL;
        for gx in 0..GRID {
            if (gx + gz) % 2 != 0 {
                continue;
            }
            let xc = gx as f32 * CELL;
            // Heavy bolted steel retraction hatch plate flush with the street edge.
            set.m(Layer::Steel).cuboid_faces(
                Vec3::new(xc - 0.78, 0.0, zc - 0.62),
                Vec3::new(xc + 0.78, 0.055, zc + 0.62),
                Surf::Plain,
                0.5,
                true,
                false,
            );
            // Recessed dark seam & corner amber warning markers.
            set.m(Layer::ConcreteDark).cuboid_faces(
                Vec3::new(xc - 0.56, 0.055, zc - 0.42),
                Vec3::new(xc + 0.56, 0.07, zc + 0.42),
                Surf::Plain,
                0.5,
                true,
                false,
            );
            let edge_z = if gz < 0 { zc + 0.58 } else { zc - 0.58 };
            set.m(Layer::Amber).cuboid(
                Vec3::new(xc - 0.36, 0.04, edge_z - 0.04),
                Vec3::new(xc + 0.36, 0.075, edge_z + 0.04),
                Surf::Lamp,
                0.5,
            );
        }
    }
    // East boulevard armoured deck plates (visible down-street in the battle camera).
    for gx in [GRID, GRID + 1, GRID + 2] {
        let xc = gx as f32 * CELL;
        for gz in [2i32, 4, 6] {
            let zc = gz as f32 * CELL;
            set.m(Layer::Steel).cuboid_faces(
                Vec3::new(xc - 0.72, 0.0, zc - 0.72),
                Vec3::new(xc + 0.72, 0.045, zc + 0.72),
                Surf::Plain,
                0.5,
                true,
                false,
            );
            set.m(Layer::Amber).cuboid(
                Vec3::new(xc - 0.68, 0.045, zc - 0.06),
                Vec3::new(xc - 0.56, 0.065, zc + 0.06),
                Surf::Lamp,
                0.5,
            );
        }
    }
}

/// Body models for the pop-up towers (local origin = footprint centre,
/// base at y = 0, so the instance Y is -height * (1 - extension)).
fn popup_body(variant: usize, rng: &mut Rng) -> (LayerSet, f32, f32, f32) {
    let mut set = LayerSet::new();
    let (w, d) = (1.4, 1.4);
    let h = [21.0, 27.0, 17.0, 24.0][variant % 4];
    let lot = Lot { x0: -w * 0.5, z0: -d * 0.5, x1: w * 0.5, z1: d * 0.5 };
    let style = [Style::Notch, Style::Braced, Style::Slab, Style::Twin][variant % 4];
    tower(&mut set, rng, lot, h, style);
    (set, w, d, h)
}

fn pylon_line(set: &mut LayerSet, a: Vec3, b: Vec3, count: usize, h: f32) {
    let dir = (b - a).normalize_or_zero();
    // Local +X (cross-arm axis) runs perpendicular to the line.
    let side = Vec3::Y.cross(dir).normalize_or_zero();
    let mut prev: Option<Vec<Vec3>> = None;
    for i in 0..count {
        let t = if count > 1 { i as f32 / (count - 1) as f32 } else { 0.0 };
        let base = a.lerp(b, t);
        let pts = pylon(set, base, side, dir, h);
        if let Some(p) = prev {
            for (pa, pb) in p.iter().zip(pts.iter()) {
                catenary(set, *pa, *pb);
            }
        }
        prev = Some(pts);
    }
}

/// Lattice transmission tower. Returns the cable attach points (4 phase
/// conductors on two cross-arms + the earth wire at the peak).
fn pylon(set: &mut LayerSet, base: Vec3, side: Vec3, fwd: Vec3, h: f32) -> Vec<Vec3> {
    let p = |x: f32, y: f32, z: f32| base + side * x + Vec3::Y * y + fwd * z;
    let bw = h * 0.105;
    let levels: [(f32, f32); 5] = [(0.0, bw), (0.22, bw * 0.72), (0.42, bw * 0.46), (0.60, bw * 0.31), (0.74, bw * 0.26)];
    let th = 0.06;
    let corner = |lv: (f32, f32), sx: f32, sz: f32| p(sx * lv.1, lv.0 * h, sz * lv.1);
    let cs = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    let s = set.m(Layer::Steel);
    for w in levels.windows(2) {
        let (lo, hi) = (w[0], w[1]);
        for (i, &(sx, sz)) in cs.iter().enumerate() {
            let (nx, nz) = cs[(i + 1) % 4];
            s.beam(corner(lo, sx, sz), corner(hi, sx, sz), th * 1.5, Surf::Plain);
            s.beam(corner(hi, sx, sz), corner(hi, nx, nz), th, Surf::Plain);
            s.beam(corner(lo, sx, sz), corner(hi, nx, nz), th, Surf::Plain);
            s.beam(corner(lo, nx, nz), corner(hi, sx, sz), th, Surf::Plain);
        }
    }
    s.beam(corner(levels[0], -1.0, -1.0), corner(levels[0], 1.0, -1.0), th, Surf::Plain);
    s.beam(corner(levels[0], -1.0, 1.0), corner(levels[0], 1.0, 1.0), th, Surf::Plain);
    // Neck above the last level, then two cross-arms and the peak.
    let top = levels[4];
    let mut pts = Vec::new();
    for (ya, reach) in [(0.62, 0.30), (0.80, 0.22)] {
        let y = ya * h;
        let r = reach * h;
        let hw = top.1;
        for (i, &(sx, sz)) in cs.iter().enumerate() {
            let (nx, nz) = cs[(i + 1) % 4];
            s.beam(p(sx * hw, y, sz * hw), p(nx * hw, y, nz * hw), th, Surf::Plain);
        }
        for sgn in [-1.0f32, 1.0] {
            let tip = p(sgn * r, y, 0.0);
            s.beam(p(sgn * hw, y, 0.0), tip, th * 1.5, Surf::Plain);
            s.beam(p(sgn * hw, y - 0.14 * h, 0.0), tip, th, Surf::Plain);
            let drop = tip - Vec3::Y * 0.6;
            s.beam(tip, drop, th * 0.8, Surf::Plain);
            pts.push(drop);
        }
    }
    for &(sx, sz) in &cs {
        s.beam(corner(top, sx, sz), p(0.0, 0.93 * h, 0.0), th * 1.2, Surf::Plain);
    }
    let peak = p(0.0, h * 1.0, 0.0);
    s.beam(p(0.0, 0.93 * h, 0.0), peak, th * 1.2, Surf::Plain);
    pts.push(peak);
    set.m(Layer::Beacon).cuboid(peak - Vec3::splat(0.08), peak + Vec3::splat(0.08), Surf::Lamp, 0.5);
    pts
}

/// Parabolic sag between two attach points, 12 straight beams.
fn catenary(set: &mut LayerSet, a: Vec3, b: Vec3) {
    let span = (b - a).length();
    let sag = span * 0.045;
    let n = 12;
    let pt = |i: usize| {
        let t = i as f32 / n as f32;
        a.lerp(b, t) - Vec3::Y * (sag * 4.0 * t * (1.0 - t))
    };
    for i in 0..n {
        set.m(Layer::Steel).beam(pt(i), pt(i + 1), 0.045, Surf::Plain);
    }
}

/// True when (x, z) sits under a pylon run: far towers keep clear of them.
fn near_pylon(x: f32, z: f32) -> bool {
    PYLON_RUNS.iter().any(|&(a, b, _, _)| {
        let (ab, ap) = (b - a, Vec3::new(x, 0.0, z) - Vec3::new(a.x, 0.0, a.z));
        let ab = Vec3::new(ab.x, 0.0, ab.z);
        let t = (ap.dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
        (ap - ab * t).length() < 5.0
    })
}

fn far_tower(set: &mut LayerSet, rng: &mut Rng, cx: f32, cz: f32, h: f32) {
    if near_pylon(cx, cz) {
        return;
    }
    let style = rng.f();
    // Widths vary a lot (slim needles to broad blocks); tall ones run slimmer.
    let slim = if h > 30.0 { 0.72 } else { 1.0 };
    let (w, d) = (rng.range(1.9, 6.2) * slim, rng.range(1.9, 5.4) * slim);
    let (x0, z0, x1, z1) = (cx - w * 0.5, cz - d * 0.5, cx + w * 0.5, cz + d * 0.5);
    let cham = 0.2_f32.min(w * 0.2);
    let far = |set: &mut LayerSet, a: Vec3, b: Vec3, seed: f32| set.m(Layer::FarTower).chamfered(a, b, cham.min((b.x - a.x) * 0.25), Surf::Concrete, seed);
    let mast = |set: &mut LayerSet, rng: &mut Rng, base: Vec3, lo: f32, hi: f32, beacon: f32| {
        let m = rng.range(lo, hi);
        set.m(Layer::Steel).beam(base, base + Vec3::Y * m, 0.05, Surf::Plain);
        if rng.chance(beacon) {
            let t = base + Vec3::Y * m;
            set.m(Layer::Beacon).cuboid(t - Vec3::splat(0.12), t + Vec3::splat(0.12), Surf::Lamp, 0.5);
        }
    };
    let top = Vec3::new(cx, h, cz);
    if style < 0.26 {
        // Plain slab with a crown step and antenna.
        far(set, Vec3::new(x0, -0.1, z0), Vec3::new(x1, h, z1), rng.f());
        set.m(Layer::FarTower).cuboid(top + Vec3::new(-w * 0.28, 0.0, -d * 0.28), top + Vec3::new(w * 0.28, 0.9, d * 0.28), Surf::Concrete, 0.5);
        if rng.chance(0.55) {
            mast(set, rng, top + Vec3::Y * 0.9, 3.0, 8.0, 0.6);
        }
    } else if style < 0.5 {
        // Stepped crown: three setbacks like a wedding-cake office tower.
        let (h1, h2) = (h * 0.74, h * 0.9);
        far(set, Vec3::new(x0, -0.1, z0), Vec3::new(x1, h1, z1), rng.f());
        let (a, b) = (w * 0.34, d * 0.34);
        far(set, Vec3::new(cx - a, h1, cz - b), Vec3::new(cx + a, h2, cz + b), rng.f());
        let (a, b) = (w * 0.2, d * 0.2);
        far(set, Vec3::new(cx - a, h2, cz - b), Vec3::new(cx + a, h, cz + b), rng.f());
        mast(set, rng, top, 2.0, 6.0, 0.7);
    } else if style < 0.66 {
        // Spire: a slab with a tall tapering needle and a lit tip.
        far(set, Vec3::new(x0, -0.1, z0), Vec3::new(x1, h, z1), rng.f());
        let sp = rng.range(5.0, 11.0);
        set.m(Layer::FarTower).spike(top, top + Vec3::Y * sp, Vec3::new(w * 0.36, 0.0, 0.0), Vec3::new(0.0, 0.0, d * 0.36), Surf::Concrete, 0.5);
        let t = top + Vec3::Y * sp;
        set.m(Layer::Steel).beam(t, t + Vec3::Y * 2.5, 0.05, Surf::Plain);
        set.m(Layer::Beacon).cuboid(t + Vec3::Y * 2.5 - Vec3::splat(0.14), t + Vec3::Y * 2.5 + Vec3::splat(0.14), Surf::Lamp, 0.5);
    } else if style < 0.8 {
        // Twin shafts of different heights tied by a skybridge.
        let (ww, dd) = (w * 0.42, d * 0.9);
        let (hl, hr) = (h, h * rng.range(0.62, 0.85));
        far(set, Vec3::new(x0, -0.1, cz - dd * 0.5), Vec3::new(x0 + ww, hl, cz + dd * 0.5), rng.f());
        far(set, Vec3::new(x1 - ww, -0.1, cz - dd * 0.5), Vec3::new(x1, hr, cz + dd * 0.5), rng.f());
        let by = hr * 0.8;
        set.m(Layer::FarTower).cuboid(Vec3::new(x0 + ww, by, cz - dd * 0.2), Vec3::new(x1 - ww, by + 0.7, cz + dd * 0.2), Surf::Concrete, 0.5);
        mast(set, rng, Vec3::new(x0 + ww * 0.5, hl, cz), 2.0, 5.0, 0.6);
    } else if style < 0.9 {
        // Sloped crown: the roof rises to a ridge on one side.
        let rise = rng.range(1.5, 3.5);
        far(set, Vec3::new(x0, -0.1, z0), Vec3::new(x1, h, z1), rng.f());
        let pts = [
            Vec3::new(x0, h, z0), Vec3::new(x1, h, z0), Vec3::new(x1, h, z1), Vec3::new(x0, h, z1),
            Vec3::new(x0 + w * 0.2, h + rise, cz), Vec3::new(x1 - w * 0.2, h + rise, cz),
        ];
        set.m(Layer::FarTower).convex(&pts, Surf::Concrete, 0.5);
    } else {
        // Needle: very slim, taller than its neighbours.
        let (nw, nd) = (w.min(2.6) * 0.7, d.min(2.6) * 0.7);
        let nh = h * rng.range(1.2, 1.5);
        far(set, Vec3::new(cx - nw * 0.5, -0.1, cz - nd * 0.5), Vec3::new(cx + nw * 0.5, nh, cz + nd * 0.5), rng.f());
        mast(set, rng, Vec3::new(cx, nh, cz), 4.0, 9.0, 0.9);
    }
}

/// A business-district cluster: dense and tall in the middle, thinning out.
fn cluster(set: &mut LayerSet, rng: &mut Rng, c: Vec2, size: Vec2, pitch: f32, hmin: f32, hmax: f32) {
    let (nx, nz) = ((size.x / pitch) as i32, (size.y / pitch) as i32);
    for i in 0..nx {
        for j in 0..nz {
            let dx = (i as f32 + 0.5) / nx as f32 * 2.0 - 1.0;
            let dz = (j as f32 + 0.5) / nz as f32 * 2.0 - 1.0;
            let core = (1.0 - (dx * dx + dz * dz).sqrt()).max(0.0);
            if !rng.chance(0.3 + 0.65 * core) {
                continue;
            }
            let cx = c.x + dx * size.x * 0.5 + rng.range(-0.25, 0.25) * pitch;
            let cz = c.y + dz * size.y * 0.5 + rng.range(-0.25, 0.25) * pitch;
            let h = hmin + (hmax - hmin) * (core * 0.75 + rng.f() * 0.35).min(1.0);
            far_tower(set, rng, cx, cz, h);
        }
    }
}

/// Mid + far field: lower armoured blocks around the hero ring, business
/// clusters at the east and north-east (the battle camera's view corridor
/// and the overview's look direction), and a sparse outer ring so every
/// direction has a skyline.
fn far_field(set: &mut LayerSet, rng: &mut Rng) {
    let (lo, hi) = (-(MARGIN + 5), GRID + MARGIN + 5);
    for x in lo..hi {
        for z in lo..hi {
            let ox = if x < 0 { -x } else { (x - (GRID - 1)).max(0) };
            let oz = if z < 0 { -z } else { (z - (GRID - 1)).max(0) };
            let ring = ox.max(oz);
            if ring <= MARGIN || !rng.chance(0.62) {
                continue;
            }
            // Open boulevard east of the street end.
            if x >= GRID && (0..=8).contains(&z) {
                continue;
            }
            let cx = x as f32 * CELL + rng.range(-0.3, 0.3);
            let cz = z as f32 * CELL + rng.range(-0.3, 0.3);
            let hmax = if x >= GRID { 10.0 } else { 17.0 };
            let h = rng.range(5.0, hmax) * (0.7 + 0.05 * (ring - MARGIN) as f32).min(1.3);
            far_tower(set, rng, cx, cz, h);
        }
    }
    cluster(set, rng, Vec2::new(96.0, 7.0), Vec2::new(70.0, 90.0), 6.2, 24.0, 62.0);
    cluster(set, rng, Vec2::new(56.0, 78.0), Vec2::new(48.0, 40.0), 6.0, 20.0, 48.0);
    for k in 0..50 {
        let a = k as f32 / 50.0 * std::f32::consts::TAU + rng.range(-0.05, 0.05);
        let r = rng.range(52.0, 120.0);
        let (cx, cz) = (7.0 + a.cos() * r, 7.0 + a.sin() * r);
        if cx > 28.0 && (-30.0..50.0).contains(&cz) {
            continue; // keep the street-end sky open
        }
        let h = rng.range(14.0, 46.0);
        far_tower(set, rng, cx, cz, h);
    }
}

/// City-light plain, ground disc and two ridge layers.
fn basin(set: &mut LayerSet, rng: &mut Rng) {
    let centre = Vec3::new(7.0, -0.05, 7.0);
    let sides = 40;
    let radius = 420.0;
    for i in 0..sides {
        let (a0, a1) = (i as f32 / sides as f32 * std::f32::consts::TAU, (i + 1) as f32 / sides as f32 * std::f32::consts::TAU);
        let p = |a: f32| centre + Vec3::new(a.cos(), 0.0, a.sin()) * radius;
        set.m(Layer::Ground).tri([centre, p(a1), p(a0)], centre - Vec3::Y, Surf::Plain, 0.5);
    }
    // City lights scattered on the plain, denser toward the east CBD.
    for _ in 0..900 {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let r = rng.range(38.0, 260.0);
        let p = Vec3::new(centre.x + a.cos() * r, 0.02, centre.z + a.sin() * r);
        let s = 0.35 + r * 0.007;
        let layer = match rng.f() {
            f if f < 0.58 => Layer::LightsWarm,
            f if f < 0.82 => Layer::LightsCyan,
            _ => Layer::LightsRed,
        };
        set.m(layer).quad(
            [p + Vec3::new(-s, 0.0, -s), p + Vec3::new(s, 0.0, -s), p + Vec3::new(s, 0.0, s), p + Vec3::new(-s, 0.0, s)],
            p - Vec3::Y,
            Surf::Lamp,
            0.5,
        );
    }
    // Ridge rings: inward-facing strips with a value-noise skyline.
    for (layer, r, base_h, amp, seed) in [(Layer::RidgeFar, 520.0, 60.0, 50.0, 7u32), (Layer::RidgeNear, 360.0, 26.0, 30.0, 31u32)] {
        let n = 96;
        let height = |i: usize| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            let mut v = 0.0;
            let mut f = 2.0;
            let mut w = 1.0;
            let mut norm = 0.0;
            for o in 0..4 {
                let ph = seed as f32 * 1.7 + o as f32 * 2.3;
                v += w * ((a * f + ph).sin() * 0.5 + 0.5) * ((a * f * 1.7 + ph * 0.6).cos() * 0.25 + 0.75);
                norm += w;
                f *= 2.1;
                w *= 0.5;
            }
            base_h + amp * (v / norm)
        };
        for i in 0..n {
            let (a0, a1) = (i as f32 / n as f32 * std::f32::consts::TAU, (i + 1) as f32 / n as f32 * std::f32::consts::TAU);
            let (h0, h1) = (height(i), height((i + 1) % n));
            let p = |a: f32, y: f32| Vec3::new(centre.x + a.cos() * r, y, centre.z + a.sin() * r);
            // The inside point is the basin centre axis, so faces look inward.
            let am = (a0 + a1) * 0.5;
            let outside = Vec3::new(centre.x + am.cos() * r * 3.0, 20.0, centre.z + am.sin() * r * 3.0);
            set.m(layer).quad([p(a0, -2.0), p(a0, h0), p(a1, h1), p(a1, -2.0)], outside, Surf::Plain, 0.5);
        }
    }
}

/// Height of the Geofront cavern ceiling.
pub const CAVERN_CEILING: f32 = 48.0;

/// Build one vertical Eva launch shaft with open-frame steel truss columns,
/// dual catapult guide rails, sequential amber/cyan status lights, and
/// armoured blast-door collars at both the cavern floor and ceiling.
fn eva_launch_shaft(set: &mut LayerSet, pos: Vec2, top_y: f32) {
    let (cx, cz) = (pos.x, pos.y);
    let r = 1.55;
    // Floor docking collar & blast doors.
    set.m(Layer::ConcreteDark).cuboid_faces(
        Vec3::new(cx - r - 0.8, -0.4, cz - r - 0.8),
        Vec3::new(cx + r + 0.8, 1.6, cz + r + 0.8),
        Surf::Plain,
        0.5,
        true,
        false,
    );
    set.m(Layer::Steel).cuboid_faces(
        Vec3::new(cx - r - 1.1, -0.2, cz - r - 1.1),
        Vec3::new(cx + r + 1.1, 0.55, cz + r + 1.1),
        Surf::Plain,
        0.5,
        true,
        false,
    );
    // Ceiling penetration armoured collar (connecting to surface pop-up shafts).
    set.m(Layer::Steel).cuboid_faces(
        Vec3::new(cx - r - 1.2, top_y - 2.6, cz - r - 1.2),
        Vec3::new(cx + r + 1.2, top_y + 0.4, cz + r + 1.2),
        Surf::Plain,
        0.5,
        false,
        true,
    );
    // 4 heavy corner truss columns rising from floor dock to ceiling.
    let col = 0.24;
    for &(sx, sz) in &[(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let px = cx + sx * r;
        let pz = cz + sz * r;
        set.m(Layer::Steel).cuboid_faces(
            Vec3::new(px - col, 1.4, pz - col),
            Vec3::new(px + col, top_y - 2.4, pz + col),
            Surf::Plain,
            0.5,
            false,
            false,
        );
    }
    // Dual parallel Eva catapult guide rails inside the shaft.
    for sx in [-0.72f32, 0.72] {
        set.m(Layer::ConcreteCool).cuboid_faces(
            Vec3::new(cx + sx - 0.14, 0.6, cz - 0.22),
            Vec3::new(cx + sx + 0.14, top_y - 1.5, cz + 0.22),
            Surf::Plain,
            0.5,
            false,
            false,
        );
    }
    // Horizontal truss rings & sequential launch-bay status lights every 4.2 m.
    let mut y = 4.0;
    let mut step = 0;
    while y < top_y - 3.0 {
        let m = set.m(Layer::Steel);
        m.cuboid(Vec3::new(cx - r, y, cz - r - 0.1), Vec3::new(cx + r, y + 0.22, cz - r + 0.1), Surf::Plain, 0.5);
        m.cuboid(Vec3::new(cx - r, y, cz + r - 0.1), Vec3::new(cx + r, y + 0.22, cz + r + 0.1), Surf::Plain, 0.5);
        m.cuboid(Vec3::new(cx - r - 0.1, y, cz - r), Vec3::new(cx - r + 0.1, y + 0.22, cz + r), Surf::Plain, 0.5);
        m.cuboid(Vec3::new(cx + r - 0.1, y, cz - r), Vec3::new(cx + r + 0.1, y + 0.22, cz + r), Surf::Plain, 0.5);
        let lamp = if step % 3 == 0 { Layer::LightsCyan } else { Layer::Amber };
        set.m(lamp).cuboid(
            Vec3::new(cx - 0.55, y + 0.04, cz - r - 0.14),
            Vec3::new(cx + 0.55, y + 0.18, cz - r + 0.14),
            Surf::Lamp,
            0.5,
        );
        set.m(lamp).cuboid(
            Vec3::new(cx - 0.55, y + 0.04, cz + r - 0.14),
            Vec3::new(cx + 0.55, y + 0.18, cz + r + 0.14),
            Surf::Lamp,
            0.5,
        );
        y += 4.2;
        step += 1;
    }
}

/// Build the NERV Pyramid HQ, foundation island, and 4 radial lake causeways.
fn nerv_pyramid(set: &mut LayerSet, centre: Vec2) {
    let (cx, cz) = (centre.x, centre.y);
    // Broad armoured concrete & steel island plinth rising out of the Geofront lake.
    let island_r = 16.5;
    set.m(Layer::ConcreteDark).cylinder(Vec3::new(cx, -1.2, cz), island_r, 1.9, 8, Surf::Plain, 0.5);
    set.m(Layer::Steel).cylinder(Vec3::new(cx, 0.7, cz), island_r - 0.8, 0.45, 8, Surf::Plain, 0.5);
    // Perimeter island amber warning lights.
    for i in 0..8 {
        let a = i as f32 / 8.0 * std::f32::consts::TAU + 0.39;
        let p = Vec3::new(cx + a.cos() * (island_r - 1.1), 1.22, cz + a.sin() * (island_r - 1.1));
        set.m(Layer::Amber).cuboid(p - Vec3::splat(0.18), p + Vec3::splat(0.18), Surf::Lamp, 0.5);
    }

    // Iconic 4-sided NERV Pyramid HQ (lofted in 4 tiers with glowing command slits).
    let y0 = 1.15;
    let h = 16.2;
    let base_half = 11.4;
    let tier_fracs = [0.0f32, 0.34, 0.66, 0.92, 1.0];
    let ring = |f: f32| -> Vec<Vec3> {
        let y = y0 + h * f;
        let s = base_half * (1.0 - f * 0.94);
        vec![
            Vec3::new(cx - s, y, cz - s),
            Vec3::new(cx + s, y, cz - s),
            Vec3::new(cx + s, y, cz + s),
            Vec3::new(cx - s, y, cz + s),
        ]
    };
    let rings: Vec<Vec<Vec3>> = tier_fracs.iter().map(|&f| ring(f)).collect();
    set.m(Layer::Pyramid).loft(&rings, true, true, Surf::Plain, 0.5);

    // Bold steel corner structural ribs climbing all 4 pyramid edges.
    let apex = Vec3::new(cx, y0 + h, cz);
    for &(sx, sz) in &[(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let corner = Vec3::new(cx + sx * base_half, y0, cz + sz * base_half);
        set.m(Layer::Steel).beam(corner, apex + Vec3::new(sx * 0.65, 0.0, sz * 0.65), 0.34, Surf::Plain);
    }

    // Horizontal glowing amber NERV command-deck window bands & steel collars.
    for &f in &[0.34f32, 0.66] {
        let y = y0 + h * f;
        let s = base_half * (1.0 - f * 0.94) + 0.14;
        set.m(Layer::Steel).cuboid(
            Vec3::new(cx - s, y - 0.25, cz - s),
            Vec3::new(cx + s, y + 0.35, cz + s),
            Surf::Plain,
            0.5,
        );
        set.m(Layer::Amber).cuboid(
            Vec3::new(cx - s - 0.05, y - 0.06, cz - s - 0.05),
            Vec3::new(cx + s + 0.05, y + 0.16, cz + s + 0.05),
            Surf::Lamp,
            0.5,
        );
    }

    // Apex observation crown, NERV spire & crimson beacon.
    set.m(Layer::Steel).cuboid(
        Vec3::new(cx - 1.1, y0 + h - 0.3, cz - 1.1),
        Vec3::new(cx + 1.1, y0 + h + 0.7, cz + 1.1),
        Surf::Plain,
        0.5,
    );
    set.m(Layer::Steel).beam(apex + Vec3::Y * 0.6, apex + Vec3::Y * 4.4, 0.09, Surf::Plain);
    set.m(Layer::Beacon).cuboid(
        apex + Vec3::new(-0.24, 4.3, -0.24),
        apex + Vec3::new(0.24, 4.85, 0.24),
        Surf::Lamp,
        0.5,
    );

    // 4 radial concrete causeway bridges crossing the Geofront lake to the forest shore.
    let lake_r = 41.0;
    for dir in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
        let perp = Vec2::new(-dir.y, dir.x);
        let p0 = centre + dir * (island_r - 1.5);
        let p1 = centre + dir * (lake_r + 2.5);
        let lo = p0.min(p1) - perp.abs() * 1.9;
        let hi = p0.max(p1) + perp.abs() * 1.9;
        set.m(Layer::ConcreteWarm).cuboid_faces(
            Vec3::new(lo.x, -0.2, lo.y),
            Vec3::new(hi.x, 0.65, hi.y),
            Surf::Plain,
            0.5,
            true,
            false,
        );
        // Causeway edge lamp posts.
        for k in 1..=4 {
            let p = p0.lerp(p1, k as f32 / 5.0);
            for side in [-1.65f32, 1.65] {
                let lp = p + perp * side;
                set.m(Layer::Amber).cuboid(
                    Vec3::new(lp.x - 0.12, 0.65, lp.y - 0.12),
                    Vec3::new(lp.x + 0.12, 0.92, lp.y + 0.12),
                    Surf::Lamp,
                    0.5,
                );
            }
        }
    }
}

/// The Evangelion Geofront underground: vaulted armored dome cavern, hanging
/// inverted Tokyo-3 stalactite towers, glowing sunlight-collector ceiling
/// panels & diagonal light shafts, NERV Pyramid HQ on a subterranean lake
/// encircled by forest, and vertical Eva launch shafts & catapult rails.
pub fn cavern() -> LayerSet {
    let c = CAVERN_CEILING;
    let mut rng = Rng::new(0x6e0f_407);
    let mut set = LayerSet::new();
    let centre = Vec2::new(4.0, 12.0);

    // 1. Vaulted armored dome cavern (lofted inward-facing dome + 3 concentric
    //    armored plate rings + 12 curved steel structural arch ribs).
    let dome_sides = 24;
    let dome_levels: [(f32, f32); 5] = [
        (-4.0, 96.0),
        (12.0, 95.0),
        (26.0, 90.0),
        (38.0, 82.0),
        (c, 70.0),
    ];
    let dome_rings: Vec<Vec<Vec3>> = dome_levels
        .iter()
        .map(|&(y, r)| {
            (0..dome_sides)
                .map(|i| {
                    let a = i as f32 / dome_sides as f32 * std::f32::consts::TAU;
                    Vec3::new(centre.x + a.cos() * r, y, centre.y + a.sin() * r)
                })
                .collect()
        })
        .collect();
    let mut dome = Mesh::default();
    dome.loft(&dome_rings, false, true, Surf::Plain, 0.5);
    dome.invert();
    set.m(Layer::ConcreteDark).append(&dome);

    // Armored concentric plate rings & 12 sweeping steel dome arch ribs.
    for &(ry, rr) in &[(13.0f32, 92.6), (26.5, 87.4), (38.5, 79.0)] {
        for i in 0..dome_sides {
            let a0 = i as f32 / dome_sides as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / dome_sides as f32 * std::f32::consts::TAU;
            let p0 = Vec3::new(centre.x + a0.cos() * rr, ry, centre.y + a0.sin() * rr);
            let p1 = Vec3::new(centre.x + a1.cos() * rr, ry, centre.y + a1.sin() * rr);
            set.m(Layer::Steel).beam(p0, p1, 1.05, Surf::Plain);
            if i % 2 == 0 && (ry - 26.5).abs() < 1.0 {
                set.m(Layer::Amber).beam(
                    p0 + Vec3::Y * 0.9,
                    p1 + Vec3::Y * 0.9,
                    0.22,
                    Surf::Lamp,
                );
            }
        }
    }
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU;
        let dir = Vec2::new(a.cos(), a.sin());
        for w in dome_levels.windows(2) {
            let p0 = Vec3::new(centre.x + dir.x * (w[0].1 - 1.5), w[0].0.max(0.0), centre.y + dir.y * (w[0].1 - 1.5));
            let p1 = Vec3::new(centre.x + dir.x * (w[1].1 - 1.5), w[1].0, centre.y + dir.y * (w[1].1 - 1.5));
            set.m(Layer::Steel).beam(p0, p1, 0.95, Surf::Plain);
        }
    }

    // 2. Glowing sunlight-collector ceiling panels & armored optical light-wells.
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU + 0.13;
        let p = centre + Vec2::new(a.cos(), a.sin()) * 25.5;
        // Armored steel collector bezel framing each ceiling light-well.
        set.m(Layer::Steel).cuboid(
            Vec3::new(p.x - 4.8, c - 0.85, p.y - 4.8),
            Vec3::new(p.x + 4.8, c - 0.05, p.y + 4.8),
            Surf::Plain,
            0.5,
        );
        set.m(Layer::ShaftGlow).cuboid(
            Vec3::new(p.x - 3.9, c - 1.0, p.y - 3.9),
            Vec3::new(p.x + 3.9, c - 0.75, p.y + 3.9),
            Surf::Lamp,
            0.5,
        );
    }
    // Outer ring of upper-dome sunlight louver panels along the curved vault.
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU + 0.26;
        let p = centre + Vec2::new(a.cos(), a.sin()) * 56.0;
        set.m(Layer::ShaftGlow).cuboid(
            Vec3::new(p.x - 3.2, c - 0.9, p.y - 3.2),
            Vec3::new(p.x + 3.2, c - 0.35, p.y + 3.2),
            Surf::Lamp,
            0.5,
        );
    }
    // Central hexagonal sunlight collector & armored housing directly above the NERV Pyramid.
    set.m(Layer::Steel).cylinder(Vec3::new(centre.x, c - 1.1, centre.y), 12.0, 0.9, 6, Surf::Plain, 0.5);
    set.m(Layer::ShaftGlow).cylinder(Vec3::new(centre.x, c - 1.25, centre.y), 10.2, 0.35, 6, Surf::Lamp, 0.5);

    // 3. Hanging inverted Tokyo-3 stalactite buildings anchored to the ceiling vault.
    let mut sites: Vec<(Vec2, f32)> = Vec::new();
    for ring in 0..2 {
        let n = 14 + ring * 6;
        let r = 34.0 + ring as f32 * 14.0;
        for i in 0..n {
            let a = (i as f32 + 0.45 * ring as f32) / n as f32 * std::f32::consts::TAU;
            let p = centre + Vec2::new(a.cos(), a.sin()) * r;
            // Keep the default overview camera's south-west foreground sightline open.
            if p.x < centre.x - 10.0 && p.y < centre.y - 10.0 {
                continue;
            }
            sites.push((p, rng.range(12.0, 26.0)));
        }
    }
    for p in [
        centre + Vec2::new(16.0, 22.0),
        centre + Vec2::new(-14.0, 24.0),
        centre + Vec2::new(24.0, -4.0),
        centre + Vec2::new(-22.0, 8.0),
    ] {
        sites.push((p, rng.range(10.0, 15.0)));
    }
    for (p, h) in sites {
        let (w, d) = (rng.range(3.0, 5.8), rng.range(3.0, 5.8));
        let lot = Lot { x0: p.x - w * 0.5, z0: p.y - d * 0.5, x1: p.x + w * 0.5, z1: p.y + d * 0.5 };
        // Armoured ceiling anchor collar where the inverted building mounts.
        set.m(Layer::Steel).cuboid_faces(
            Vec3::new(lot.x0 - 0.5, c - 1.4, lot.z0 - 0.5),
            Vec3::new(lot.x1 + 0.5, c, lot.z1 + 0.5),
            Surf::Plain,
            0.5,
            false,
            true,
        );
        let mut t = LayerSet::new();
        let style = pick_style(&mut rng, h);
        tower(&mut t, &mut rng, lot, h, style);
        // Underside glowing panel on the inverted roof.
        t.m(Layer::Amber).cuboid(
            Vec3::new(lot.x0 + 0.15, h, lot.z0 + 0.15),
            Vec3::new(lot.x1 - 0.15, h + 0.14, lot.z1 - 0.15),
            Surf::Lamp,
            0.5,
        );
        for l in LAYERS {
            let mut m = t.get(l).clone();
            if m.is_empty() {
                continue;
            }
            m.mirror_y(c * 0.5);
            set.m(l).append(&m);
        }
    }

    // 4. Subterranean lake, concrete shoreline embankment & forested parkland floor.
    let lake_r = 41.0;
    set.m(Layer::Water).cylinder(Vec3::new(centre.x, -0.65, centre.y), lake_r, 0.5, 24, Surf::Plain, 0.5);
    // Terraced forest earth ring encircling the lake out to the dome wall.
    let shore_in: Vec<Vec3> = (0..24)
        .map(|i| {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            Vec3::new(centre.x + a.cos() * lake_r, 0.25, centre.y + a.sin() * lake_r)
        })
        .collect();
    let shore_mid: Vec<Vec3> = (0..24)
        .map(|i| {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            Vec3::new(centre.x + a.cos() * 64.0, 1.8, centre.y + a.sin() * 64.0)
        })
        .collect();
    let shore_out: Vec<Vec3> = (0..24)
        .map(|i| {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            Vec3::new(centre.x + a.cos() * 96.0, 4.2, centre.y + a.sin() * 96.0)
        })
        .collect();
    set.m(Layer::Forest).loft(&[shore_out, shore_mid, shore_in], false, false, Surf::Plain, 0.5);
    // Concrete shoreline retaining ring.
    for i in 0..24 {
        let a0 = i as f32 / 24.0 * std::f32::consts::TAU;
        let a1 = (i + 1) as f32 / 24.0 * std::f32::consts::TAU;
        let p0 = Vec3::new(centre.x + a0.cos() * lake_r, 0.35, centre.y + a0.sin() * lake_r);
        let p1 = Vec3::new(centre.x + a1.cos() * lake_r, 0.35, centre.y + a1.sin() * lake_r);
        set.m(Layer::ConcreteWarm).beam(p0, p1, 0.55, Surf::Plain);
    }
    // Stylized procedural Geofront pine forest groves around the lake shore.
    for i in 0..175 {
        let a = (i as f32 * 2.399_963) + rng.range(-0.18, 0.18);
        let r = rng.range(lake_r + 3.5, 84.0);
        let p = centre + Vec2::new(a.cos(), a.sin()) * r;
        // Keep the 4 causeway approaches clear of trees.
        if (p.x - centre.x).abs() < 4.5 || (p.y - centre.y).abs() < 4.5 {
            continue;
        }
        let ground_y = 0.25 + ((r - lake_r) / (96.0 - lake_r)).clamp(0.0, 1.0) * 3.8;
        let th = rng.range(3.2, 6.4);
        let tw = th * rng.range(0.32, 0.44);
        let base = Vec3::new(p.x, ground_y, p.y);
        set.m(Layer::Forest).spike(base + Vec3::Y * (th * 0.18), base + Vec3::Y * th, Vec3::X * tw, Vec3::Z * tw, Surf::Plain, 0.5);
        set.m(Layer::Forest).spike(base + Vec3::Y * (th * 0.48), base + Vec3::Y * (th * 1.18), Vec3::X * (tw * 0.72), Vec3::Z * (tw * 0.72), Surf::Plain, 0.5);
    }

    // 5. NERV Pyramid HQ & radial lake causeways.
    nerv_pyramid(&mut set, centre);

    // 6. Three towering vertical Eva launch shafts connecting to the surface
    //    pop-up towers, plus an inclined catapult rail spur from the Pyramid.
    let shaft_positions = [
        centre + Vec2::new(26.0, 22.0),
        centre + Vec2::new(-24.0, 24.0),
        centre + Vec2::new(28.0, -16.0),
    ];
    for sp in shaft_positions {
        eva_launch_shaft(&mut set, sp, c);
    }
    // Inclined Eva catapult rail spur linking NERV HQ directly into the east launch shaft.
    let cat_a = Vec3::new(centre.x + 12.5, 1.1, centre.y + 8.5);
    let cat_b = Vec3::new(shaft_positions[0].x - 1.5, 5.2, shaft_positions[0].y - 1.2);
    let cat_perp = Vec3::new(-(cat_b.z - cat_a.z), 0.0, cat_b.x - cat_a.x).normalize() * 0.85;
    for side in [-1.0f32, 1.0] {
        set.m(Layer::Steel).beam(cat_a + cat_perp * side, cat_b + cat_perp * side, 0.24, Surf::Plain);
        set.m(Layer::LightsCyan).beam(
            cat_a + cat_perp * (side * 0.55) + Vec3::Y * 0.25,
            cat_b + cat_perp * (side * 0.55) + Vec3::Y * 0.25,
            0.09,
            Surf::Lamp,
        );
    }
    for k in 0..8 {
        let p = cat_a.lerp(cat_b, k as f32 / 7.0);
        set.m(Layer::Steel).beam(p - cat_perp * 1.1, p + cat_perp * 1.1, 0.16, Surf::Plain);
        if k % 2 == 0 {
            set.m(Layer::Amber).cuboid(p - Vec3::splat(0.16), p + Vec3::splat(0.16), Surf::Lamp, 0.5);
        }
    }

    set
}

/// Open street rectangle (min xz, max xz): the fight grid plus the empty
/// ring-1 cell west of it (the hero ring only starts at ring 2 there),
/// shrunk by 'margin' on every side. The hero ring keeps all concrete
/// outside the 0.3-margin rectangle (see the test below), so a camera kept
/// inside the 0.5-margin one is never in or behind a wall.
pub fn street_bounds(margin: f32) -> (Vec2, Vec2) {
    let lo_z = -CELL * 0.5 + margin;
    let lo_x = -CELL * 1.5 + margin;
    let hi = (GRID as f32 - 0.5) * CELL - margin;
    (Vec2::new(lo_x, lo_z), Vec2::splat(hi))
}

/// Pylon runs (start, end, count, height): one across the street end,
/// framed by the battle camera's sunset; one crossing the basin north of
/// the block; one west.
const PYLON_RUNS: [(Vec3, Vec3, usize, f32); 3] = [
    (Vec3::new(27.0, -0.05, -36.0), Vec3::new(27.0, -0.05, 52.0), 5, 17.0),
    (Vec3::new(-46.0, -0.05, -17.0), Vec3::new(62.0, -0.05, -17.0), 6, 16.0),
    (Vec3::new(-26.0, -0.05, -40.0), Vec3::new(-26.0, -0.05, 30.0), 4, 15.0),
];

fn pylons(set: &mut LayerSet) {
    for &(a, b, n, h) in &PYLON_RUNS {
        pylon_line(set, a, b, n, h);
    }
}

/// Pop-up tower sites: grid cells just outside the fight grid.
const POPUP_SITES: [(i32, i32, usize, f32); 6] = [
    (8, 1, 0, 0.10),
    (8, 7, 1, 0.55),
    (2, -1, 2, 0.30),
    (6, 8, 3, 0.80),
    (-2, 3, 0, 0.62),
    (-3, 6, 3, 0.95),
];

pub fn build() -> Skyline {
    let mut rng = Rng::new(0x70_4b_79_03);
    let mut city = LayerSet::new();
    let mut blocks = Vec::new();
    let reserved: Vec<(i32, i32)> = POPUP_SITES.iter().map(|&(x, z, _, _)| (x, z)).collect();
    hero_ring(&mut city, &mut rng, &reserved, &mut blocks);
    street_blast_plates(&mut city);
    far_field(&mut city, &mut rng);
    pylons(&mut city);
    basin(&mut city, &mut rng);

    let mut popup_models = Vec::new();
    let mut dims = Vec::new();
    for v in 0..4 {
        let (set, w, d, h) = popup_body(v, &mut rng);
        dims.push((w, d, h));
        popup_models.push(set);
    }
    let mut popups = Vec::new();
    for (i, &(cx, cz, variant, phase)) in POPUP_SITES.iter().enumerate() {
        let (w, d, h) = dims[variant];
        let pos = Vec3::new(cx as f32 * CELL, 0.0, cz as f32 * CELL);
        sleeve(&mut city, pos, w, d);
        popups.push(PopupSpec {
            variant,
            pos,
            height: h,
            lo: if i % 3 == 2 { 0.16 } else { 0.38 },
            phase,
            period: 70.0 + 9.0 * i as f32,
        });
    }
    Skyline { city, popup_models, popups, blocks }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic() {
        let a = build();
        let b = build();
        assert_eq!(a.city.triangle_count(), b.city.triangle_count());
        assert_eq!(a.popups.len(), b.popups.len());
    }

    #[test]
    fn budget_stays_sane() {
        let s = build();
        let city = s.city.triangle_count();
        let popups: usize = s.popup_models.iter().map(LayerSet::triangle_count).sum();
        assert!(city > 5_000, "city suspiciously small: {city}");
        assert!(city < 120_000, "city over budget: {city}");
        assert!(popups < 12_000, "popups over budget: {popups}");
    }

    #[test]
    fn indices_in_range_and_normals_unit() {
        let s = build();
        for set in std::iter::once(&s.city).chain(s.popup_models.iter()) {
            for (_, m) in set.layers() {
                assert_eq!(m.indices.len() % 3, 0);
                assert!(m.indices.iter().all(|&i| (i as usize) < m.verts.len()));
                for v in &m.verts {
                    let l = v.normal.length();
                    assert!((l - 1.0).abs() < 1e-3 || l == 0.0, "bad normal {l}");
                    assert!(v.pos.is_finite());
                }
            }
        }
    }

    #[test]
    fn cuboid_faces_point_outward() {
        let mut m = Mesh::default();
        let c = Vec3::new(1.0, 2.0, 3.0);
        m.cuboid(c - Vec3::new(1.0, 2.0, 0.5), c + Vec3::new(1.0, 2.0, 0.5), Surf::Plain, 0.0);
        assert_eq!(m.triangle_count(), 12);
        for t in m.indices.chunks(3) {
            let (a, b, cc) = (m.verts[t[0] as usize], m.verts[t[1] as usize], m.verts[t[2] as usize]);
            let geo = (b.pos - a.pos).cross(cc.pos - a.pos).normalize();
            assert!(geo.dot(a.normal) > 0.99, "winding disagrees with normal");
            assert!(a.normal.dot(a.pos - c) > 0.0, "normal points inward");
        }
    }

    #[test]
    fn hull_is_flagged_and_welded() {
        let mut m = Mesh::default();
        m.cuboid(Vec3::ZERO, Vec3::ONE, Surf::Concrete, 0.2);
        let h = m.to_hull();
        assert!(h.hull);
        // Every corner normal is the averaged diagonal, so the shell stays closed.
        for v in &h.verts {
            assert!((v.normal.abs() - Vec3::splat(0.577)).abs().max_element() < 0.01);
        }
    }

    #[test]
    fn popup_extension_stays_in_range_and_moves() {
        let s = build();
        assert!(s.popups.len() >= 4);
        for p in &s.popups {
            let mut lo = f32::MAX;
            let mut hi = f32::MIN;
            for k in 0..400 {
                let e = p.extension(k as f32 * p.period / 400.0);
                assert!((0.0..=1.0).contains(&e));
                lo = lo.min(e);
                hi = hi.max(e);
            }
            assert!(hi - lo > 0.3, "popup never moves");
            assert!(p.base_y(1.0).abs() < 1e-6 && p.base_y(0.0) < -p.height + 0.01);
        }
    }

    #[test]
    fn hero_ring_leaves_the_street_clear() {
        // Every hero tower footprint stays outside the 8x8 fight grid.
        let s = build();
        let (lo, hi) = street_bounds(0.3);
        for (l, m) in s.city.layers() {
            if matches!(l, Layer::ConcreteWarm | Layer::ConcreteCool | Layer::ConcreteDark) {
                for v in &m.verts {
                    let inside = v.pos.x > lo.x && v.pos.x < hi.x && v.pos.z > lo.y && v.pos.z < hi.y && v.pos.y > 0.3;
                    assert!(!inside, "geometry on the street at {:?}", v.pos);
                }
            }
        }
    }

    #[test]
    fn cavern_is_sane() {
        let c = cavern();
        let tris = c.triangle_count();
        assert!(tris > 5_000 && tris < 80_000, "cavern triangle count out of range: {tris}");
        assert!(!c.get(Layer::Pyramid).is_empty(), "missing NERV pyramid");
        assert!(!c.get(Layer::Water).is_empty(), "missing Geofront lake");
        assert!(!c.get(Layer::Forest).is_empty(), "missing Geofront forest");
        assert!(!c.get(Layer::ShaftGlow).is_empty(), "missing ceiling collectors / light shafts");
        for (_, m) in c.layers() {
            assert!(m.indices.iter().all(|&i| (i as usize) < m.verts.len()));
            assert!(m.verts.iter().all(|v| v.pos.is_finite() && v.normal.is_finite()));
        }
    }

    #[test]
    fn catenary_sags_between_attach_points() {
        let mut set = LayerSet::new();
        catenary(&mut set, Vec3::new(0.0, 10.0, 0.0), Vec3::new(30.0, 10.0, 0.0));
        let ys: Vec<f32> = set.get(Layer::Steel).verts.iter().map(|v| v.pos.y).collect();
        let min = ys.iter().cloned().fold(f32::MAX, f32::min);
        assert!(min < 9.0 && min > 8.0, "sag {min}");
    }
}
