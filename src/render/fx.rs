//! Procedural impact FX through the existing raster pass: hit sparks and
//! debris, struck-limb recoil, Angel core flares, AT Field hex ripples, the
//! cross-shaped Angel blast, wreck fires and smoke, smoke from collateral
//! damage, dim cores, lost limbs and blinking aircraft beacons.
//!
//! Every effect is a pooled Blade object (small procedural meshes, no
//! textures). Pools grow on demand and shrink when idle, so a quiet frame
//! costs almost nothing. Timing comes from the combat presentation timers:
//! hits land when Arena's deferred strike lands, blasts when the wreck locks.

use std::collections::{HashMap, HashSet};

use glam::{Quat, Vec3};

use super::skyline::{geometry, ModelHandle};
use super::units::limb_index;
use super::MechVisual;
use crate::combat::Mission;
use crate::units::AlienKind;
use crate::procgen::skyline::MatSpec;
use crate::procgen::{Mesh, Rng, Surf};

/// Tint alpha that tells raster.wgsl to scale a flat-emissive draw by its
/// tint (other draws use 1.0, Angels 0.5).
pub const FX_TAG: f32 = 0.2;
/// Like FX_TAG, but tone-mapped hue-preserving (raster.wgsl) so a saturated
/// emissive stays saturated. 4 + opacity is the screen-door form.
pub const FX_SAT_TAG: f32 = 0.25;
const FX_SAT_DITHER: f32 = 4.0;
const HIDE: Vec3 = Vec3::new(0.0, -500.0, 0.0);

const PUFF_R: [f32; 4] = [0.35, 0.62, 0.95, 1.35];
const FLAME_R: [f32; 2] = [0.2, 0.36];
const CHUNK_R: [f32; 2] = [0.13, 0.24];
const HEX_R: [f32; 4] = [0.7, 1.15, 1.65, 2.2];
const SHOCK_R: [f32; 4] = [1.4, 2.8, 4.3, 5.8];
/// Eva ground rings: (radius, band width) of the outer and the inner ring.
/// Height and half-width of the light column over each player Eva in a kill shot.
const EVA_BEAM_H: f32 = 36.0;
const EVA_BEAM_HALF: f32 = 0.5;
const FLARE_R: [f32; 3] = [0.42, 0.66, 0.95];
const DIM_R: [f32; 4] = [0.3, 0.4, 0.52, 0.68];
const PILLAR_H: f32 = 24.0;
/// Crossbar at ~73% of the pillar, as in the NGE crosses.
const BAR_Y: f32 = 17.5;
const BAR_HALF: f32 = 5.2;
/// Half-width of the shaft and half-height of the bar: bold enough to read
/// from the far establishing vantage.
const SHAFT_HALF: f32 = 0.8;
const BAR_THICK: f32 = 0.7;
/// Beacon halo radii: small in the street, big for the surface overview.
const BLINK_R: [f32; 3] = [0.32, 0.8, 1.5];
/// Seconds the cross blast lives: rise, hold, launch.
const BLAST_SECS: f32 = 2.6;

/// Height of the cross's foot above its ground point at 'age' seconds: it
/// climbs out of the street (negative), holds, then launches skyward.
fn cross_y(a: f32) -> f32 {
    if a < 0.28 {
        -PILLAR_H * (1.0 - super::smooth01(a / 0.28))
    } else if a < 1.5 {
        0.0
    } else {
        let u = a - 1.5;
        5.0 * u * u + 1.0 * u
    }
}

/// How far the standing cross has lifted off the street (0 until the launch):
/// the kill camera follows it up.
pub fn cross_lift(age: f32) -> f32 {
    cross_y(age).max(0.0)
}
/// Max smoke puffs alive (lavapipe budget).
const MAX_PARTICLES: usize = 260;

#[derive(Clone, Copy, Debug)]
enum Shape {
    Spark,
    Chunk(usize),
    Puff(usize),
    Flame(usize),
    Hex(usize),
    Shock(usize),
    Flare(usize),
    DimCore(usize),
    Cross,
    /// Dark red outline plate behind the cross.
    CrossEdge,
    Blink(usize),
    CrossCore,
    Flash,
    /// Screen-door glow plates around the cross (0: wide and faint, 1: tight).
    CrossHalo(usize),
    /// Faint vertical light shaft climbing from the cross into the sky.
    CrossShaft,
    /// Thin amber light column from a player Eva up past the rooftops, so it
    /// reads from a vantage that cannot see the street.
    EvaBeam,
    /// Orange octagonal AT Field panel that flashes at an absorbed impact.
    Panel,
    /// One orange shard of a shattered AT Field panel.
    Shard,
    /// Ground warning chevron laid from an Angel toward its target.
    Warn,
    /// Large facade rubble chunk, sized by distance from the live camera.
    Rubble(usize),
    /// Expanding screen-door dust on a damaged facade.
    FacadeDust(usize),
}

const POOLS: usize = 51;
const FACADE_SCALE: [f32; 3] = [1.0, 1.3, 1.6];
/// Bounding radii of the pooled facade-dust meshes, from small to large.
const FACADE_DUST_R: [f32; 10] = [0.18, 0.25, 0.34, 0.44, 0.56, 0.70, 0.86, 1.04, 1.25, 1.48];
const FACADE_DUST_MAX: [f32; 3] = [0.86, 1.15, 1.48];
const FACADE_DUST_SECS: f32 = 1.5;
/// Bottom of the upper HUD band, in normalized 800-high screen coordinates.
const DUST_HUD_BOTTOM: f32 = 228.0;
const FACADE_RUBBLE_R: [f32; 3] = [0.42, 0.55, 0.70];

fn pool_of(s: Shape) -> usize {
    match s {
        Shape::Spark => 0,
        Shape::Chunk(i) => 1 + i,
        Shape::Puff(i) => 3 + i,
        Shape::Flame(i) => 7 + i,
        Shape::Hex(i) => 9 + i,
        Shape::Shock(i) => 13 + i,
        Shape::Flare(i) => 17 + i,
        Shape::DimCore(i) => 20 + i,
        Shape::Cross => 24,
        Shape::Blink(i) => 25 + i,
        Shape::CrossCore => 28,
        Shape::Flash => 29,
        Shape::CrossHalo(i) => 30 + i,
        Shape::CrossShaft => 32,
        Shape::CrossEdge => 33,
        Shape::EvaBeam => 34,
        Shape::Panel => 35,
        Shape::Shard => 36,
        Shape::Warn => 37,
        Shape::Rubble(i) => 38 + i,
        Shape::FacadeDust(i) => 41 + i,
    }
}

/// Grow a facade puff monotonically with its age, up to the size chosen at spawn.
fn facade_dust_size(max: usize, k: f32) -> usize {
    let radius = FACADE_DUST_R[max] * (0.50 + 0.50 * k.clamp(0.0, 1.0));
    (0..=max)
        .rev()
        .find(|&i| FACADE_DUST_R[i] <= radius + 0.0001)
        .unwrap_or(0)
}

fn glow(e: [f32; 3]) -> MatSpec {
    MatSpec { color: [1.0; 4], metalness: 0.0, roughness: 1.0, emissive: e }
}

fn matte(c: [f32; 3], roughness: f32) -> MatSpec {
    MatSpec { color: [c[0], c[1], c[2], 1.0], metalness: 0.0, roughness, emissive: [0.0; 3] }
}

/// A flat plate (0.04 m thick, in the plane of 'along' and 'across') from
/// 'a' to 'b' along 'along', 'half' wide about 'centre' on the 'across' axis.
/// The ends taper linearly over 40% of the length: both ends when 'top' is 0,
/// only the far (b) end when it is 1 (a pillar standing on the ground).
fn taper_plate(m: &mut Mesh, along: Vec3, across: Vec3, a: f32, b: f32, half: f32, centre: f32, top: f32) {
    const N: usize = 10;
    let len = b - a;
    let width = |s: f32| {
        let t = (s - a) / len;
        let edge = if top > 0.5 { (1.0 - t) / 0.4 } else { (t.min(1.0 - t)) / 0.4 };
        half * edge.clamp(0.08, 1.0)
    };
    let n = along.cross(across);
    let c = across * centre;
    for k in 0..N {
        let (s0, s1) = (a + len * k as f32 / N as f32, a + len * (k + 1) as f32 / N as f32);
        let (w0, w1) = (width(s0), width(s1));
        let q = [along * s0 - across * w0 + c, along * s0 + across * w0 + c, along * s1 + across * w1 + c, along * s1 - across * w1 + c];
        m.quad(q, n * 0.02, Surf::Lamp, 0.5);
        m.quad(q, -n * 0.02, Surf::Lamp, 0.5);
    }
}

/// Flat band polygon (ring) in the plane spanned by u, v; both faces.
fn ring(m: &mut Mesh, sides: usize, r: f32, band: f32, u: Vec3, v: Vec3, phase: f32) {
    let n = u.cross(v);
    for k in 0..sides {
        let a0 = phase + k as f32 / sides as f32 * std::f32::consts::TAU;
        let a1 = phase + (k + 1) as f32 / sides as f32 * std::f32::consts::TAU;
        let d0 = u * a0.cos() + v * a0.sin();
        let d1 = u * a1.cos() + v * a1.sin();
        let q = [d0 * r, d1 * r, d1 * (r - band), d0 * (r - band)];
        m.quad(q, n * 0.2, Surf::Lamp, 0.5);
        m.quad(q, -n * 0.2, Surf::Lamp, 0.5);
    }
}

fn build_models(engine: &mut blade_engine::Engine) -> Vec<ModelHandle> {
    let mut out = Vec::with_capacity(POOLS);
    let mut add = |engine: &mut blade_engine::Engine, name: &str, spec: MatSpec, mesh: Mesh| {
        let flat = spec.roughness > 0.93;
        let mut g = geometry(name, spec, &mesh);
        if flat {
            // Self-lit FX cast no shadow (shadow pass culls flagged verts).
            for v in g.vertices.iter_mut() {
                v.bitangent_sign = 2.0;
            }
        }
        out.push(engine.create_model(name, vec![g]));
    };
    let mut m = Mesh::default();
    m.spike(Vec3::Y * -0.1, Vec3::Y * 0.32, Vec3::X * 0.045, Vec3::Z * 0.045, Surf::Lamp, 0.5);
    add(engine, "fx-spark", glow([3.2, 1.7, 0.6]), m);
    let mut rng = Rng::new(0xdeb1);
    for (i, r) in CHUNK_R.iter().enumerate() {
        let mut m = Mesh::default();
        let pts: Vec<Vec3> = (0..8)
            .map(|_| Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.7, 0.7), rng.range(-1.0, 1.0)) * *r)
            .collect();
        m.convex(&pts, Surf::Plain, 0.3);
        add(engine, &format!("fx-chunk-{i}"), matte([0.34, 0.31, 0.3], 0.85), m);
    }
    for (i, r) in PUFF_R.iter().enumerate() {
        let mut m = Mesh::default();
        m.sphere(Vec3::ZERO, *r, 4, 7, Surf::Plain, 0.5);
        // Light, warm-grey wisps; screen-door alpha fades them (see raster.wgsl).
        add(engine, &format!("fx-puff-{i}"), MatSpec { color: [0.74, 0.66, 0.62, 1.0], metalness: 0.0, roughness: 0.94, emissive: [0.0; 3] }, m);
    }
    for (i, r) in FLAME_R.iter().enumerate() {
        let mut m = Mesh::default();
        m.sphere(Vec3::ZERO, *r, 3, 5, Surf::Lamp, 0.5);
        add(engine, &format!("fx-flame-{i}"), glow([3.0, 1.0, 0.2]), m);
    }
    for (i, r) in HEX_R.iter().enumerate() {
        let mut m = Mesh::default();
        ring(&mut m, 6, *r, 0.09 + 0.04 * i as f32, Vec3::X, Vec3::Y, std::f32::consts::FRAC_PI_6);
        if i == 0 {
            // Honeycomb heart: six small cells around the first ring.
            for k in 0..6 {
                let a = k as f32 / 6.0 * std::f32::consts::TAU;
                let c = Vec3::new(a.cos(), a.sin(), 0.0) * (*r * 0.48);
                let mut cell = Mesh::default();
                ring(&mut cell, 6, *r * 0.3, 0.05, Vec3::X, Vec3::Y, std::f32::consts::FRAC_PI_6);
                cell.translate(c);
                m.append(&cell);
            }
        }
        add(engine, &format!("fx-hex-{i}"), glow([2.6, 1.1, 0.25]), m);
    }
    for (i, r) in SHOCK_R.iter().enumerate() {
        let mut m = Mesh::default();
        ring(&mut m, 16, *r, 0.35, Vec3::X, Vec3::Z, 0.0);
        add(engine, &format!("fx-shock-{i}"), glow([2.8, 1.3, 0.5]), m);
    }
    for (i, r) in FLARE_R.iter().enumerate() {
        let mut m = Mesh::default();
        m.sphere(Vec3::ZERO, *r, 5, 8, Surf::Lamp, 0.5);
        add(engine, &format!("fx-flare-{i}"), glow([3.5, 0.6, 0.35]), m);
    }
    for (i, r) in DIM_R.iter().enumerate() {
        let mut m = Mesh::default();
        m.sphere(Vec3::ZERO, *r, 6, 10, Surf::Plain, 0.5);
        add(engine, &format!("fx-dimcore-{i}"), matte([0.2, 0.03, 0.035], 0.55), m);
    }
    // The Angel cross: a thin warm orange-pink plate with a hot white ridge
    // proud of it (two objects, so the core can burn white while the rim
    // keeps its colour). The bar sits high and is slimmer than the shaft.
    let mut m = Mesh::default();
    m.cuboid(Vec3::new(-0.25, 0.0, -SHAFT_HALF), Vec3::new(0.25, PILLAR_H, SHAFT_HALF), Surf::Lamp, 0.5);
    m.cuboid(Vec3::new(-0.25, BAR_Y - BAR_THICK, -BAR_HALF), Vec3::new(0.25, BAR_Y + BAR_THICK, BAR_HALF), Surf::Lamp, 0.5);
    // Bright yellow-orange body (a dark red edge plate behind it, CrossEdge,
    // makes it pop against the dusk).
    add(engine, "fx-cross", glow([9.0, 3.4, 0.7]), m);
    for (i, r) in BLINK_R.iter().enumerate() {
        let mut m = Mesh::default();
        m.sphere(Vec3::ZERO, *r, 3, 6, Surf::Lamp, 0.5);
        add(engine, &format!("fx-blink-{i}"), glow([7.0, 0.35, 0.18]), m);
    }
    let mut m = Mesh::default();
    m.cuboid(Vec3::new(-0.34, 0.0, -0.22), Vec3::new(0.34, PILLAR_H + 0.4, 0.22), Surf::Lamp, 0.5);
    m.cuboid(Vec3::new(-0.34, BAR_Y - 0.22, -BAR_HALF - 0.2), Vec3::new(0.34, BAR_Y + 0.22, BAR_HALF + 0.2), Surf::Lamp, 0.5);
    add(engine, "fx-cross-core", glow([30.0, 26.0, 22.0]), m);
    let mut m = Mesh::default();
    m.sphere(Vec3::ZERO, 1.5, 5, 8, Surf::Lamp, 0.5);
    add(engine, "fx-flash", glow([14.0, 10.0, 8.0]), m);
    // Glow halos: flat plates around the cross, drawn screen-door translucent
    // (tint alpha 4 + opacity, saturated; see raster.wgsl): a wide faint one, a tight one.
    for (i, (sh, bh, bt)) in [(3.4f32, 8.6f32, 3.4f32), (1.9, 6.6, 1.9)].into_iter().enumerate() {
        let mut m = Mesh::default();
        // Both plates taper to a point at their free ends, so the screen-door
        // edge there stays short instead of a long noisy rectangle end.
        taper_plate(&mut m, Vec3::Y, Vec3::Z, -0.5, PILLAR_H + sh * 0.6, sh, 0.0, 1.0);
        taper_plate(&mut m, Vec3::Z, Vec3::Y, -bh, bh, bt, BAR_Y, 0.0);
        add(engine, &format!("fx-cross-halo-{i}"), glow([6.0, 1.3, 0.55]), m);
    }
    // A faint column of light climbing past the cross into the sky.
    let mut m = Mesh::default();
    m.cuboid(Vec3::new(-0.02, PILLAR_H, -2.4), Vec3::new(0.02, 140.0, 2.4), Surf::Lamp, 0.5);
    add(engine, "fx-cross-shaft", glow([5.0, 1.6, 0.9]), m);
    // Dark red edge: slightly wider plates, so a bold outline shows around the
    // bright body from any distance.
    let mut m = Mesh::default();
    m.cuboid(Vec3::new(-0.07, -0.35, -SHAFT_HALF - 0.55), Vec3::new(0.0, PILLAR_H + 0.55, SHAFT_HALF + 0.55), Surf::Lamp, 0.5);
    m.cuboid(Vec3::new(-0.07, BAR_Y - BAR_THICK - 0.55, -BAR_HALF - 0.55), Vec3::new(0.0, BAR_Y + BAR_THICK + 0.55, BAR_HALF + 0.55), Surf::Lamp, 0.5);
    add(engine, "fx-cross-edge", glow([1.3, 0.04, 0.07]), m);
    // Two crossed plates, so the column reads from any side.
    let mut m = Mesh::default();
    m.cuboid(Vec3::new(-0.02, 0.0, -EVA_BEAM_HALF), Vec3::new(0.02, EVA_BEAM_H, EVA_BEAM_HALF), Surf::Lamp, 0.5);
    m.cuboid(Vec3::new(-EVA_BEAM_HALF, 0.0, -0.02), Vec3::new(EVA_BEAM_HALF, EVA_BEAM_H, 0.02), Surf::Lamp, 0.5);
    add(engine, "fx-eva-beam", glow([3.0, 1.45, 0.3]), m);
    // AT Field panel: concentric octagon bands in the XY plane.
    let mut m = Mesh::default();
    for (r0, r1) in [(2.35f32, 1.95f32), (1.62, 1.28), (0.98, 0.22)] {
        ring(&mut m, 8, r0, r0 - r1, Vec3::X, Vec3::Y, std::f32::consts::FRAC_PI_8);
    }
    add(engine, "fx-panel", glow([3.6, 1.45, 0.22]), m);
    let mut m = Mesh::default();
    let shard = [
        Vec3::new(-0.28, -0.46, 0.0),
        Vec3::new(0.32, -0.34, 0.0),
        Vec3::new(0.20, 0.50, 0.0),
        Vec3::new(-0.34, 0.30, 0.0),
    ];
    m.quad(shard, Vec3::Z, Surf::Lamp, 0.5);
    m.quad(shard, -Vec3::Z, Surf::Lamp, 0.5);
    add(engine, "fx-shard", glow([3.8, 1.6, 0.3]), m);
    let mut m = Mesh::default();
    let chev = [
        Vec3::new(0.0, 0.0, 1.35),
        Vec3::new(1.05, 0.0, 0.02),
        Vec3::new(0.52, 0.0, 0.02),
        Vec3::new(0.0, 0.0, 0.62),
        Vec3::new(-0.52, 0.0, 0.02),
        Vec3::new(-1.05, 0.0, 0.02),
    ];
    for n in [Vec3::Y, -Vec3::Y] {
        m.tri([chev[0], chev[1], chev[2]], n, Surf::Lamp, 0.5);
        m.tri([chev[0], chev[2], chev[3]], n, Surf::Lamp, 0.5);
        m.tri([chev[0], chev[3], chev[4]], n, Surf::Lamp, 0.5);
        m.tri([chev[0], chev[4], chev[5]], n, Surf::Lamp, 0.5);
    }
    add(engine, "fx-warn", glow([3.4, 0.75, 0.22]), m);
    let mut rng = Rng::new(0xb17);
    let rubble: Vec<Vec3> = (0..8)
        .map(|_| Vec3::new(rng.range(-1.0, 1.0), rng.range(-0.8, 0.8), rng.range(-1.0, 1.0)))
        .collect();
    for (i, r) in FACADE_RUBBLE_R.iter().enumerate() {
        let mut m = Mesh::default();
        let pts: Vec<Vec3> = rubble.iter().map(|p| *p * *r).collect();
        m.convex(&pts, Surf::Plain, 0.3);
        add(engine, &format!("fx-rubble-{i}"), MatSpec {
            color: [0.85, 0.62, 0.39, 1.0], metalness: 0.0, roughness: 0.86,
            emissive: [0.60, 0.38, 0.19],
        }, m);
    }
    for (i, r) in FACADE_DUST_R.iter().enumerate() {
        let mut m = Mesh::default();
        for (offset, radius) in [
            (Vec3::ZERO, 0.78),
            (Vec3::new(-0.48, -0.12, 0.0), 0.55),
            (Vec3::new(0.46, -0.08, 0.08), 0.57),
            (Vec3::new(0.08, 0.42, -0.05), 0.56),
        ] {
            m.sphere(offset * *r, radius * *r, 4, 8, Surf::Lamp, 0.5);
        }
        add(engine, &format!("fx-facade-dust-{i}"), glow([1.0, 1.0, 1.0]), m);
    }
    out
}

thread_local! {
    static MODELS: std::cell::RefCell<Vec<ModelHandle>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct Pool {
    model: ModelHandle,
    handles: Vec<blade_engine::ObjectHandle>,
    used: usize,
    shown: usize,
    idle: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Spark,
    Chunk,
    Puff,
    Flame,
}

#[derive(Clone, Copy)]
struct Particle {
    kind: Kind,
    pos: Vec3,
    vel: Vec3,
    rot: Quat,
    spin: Vec3,
    age: f32,
    life: f32,
    size: usize,
    tint: [f32; 3],
}

struct Timed {
    pos: Vec3,
    rot: Quat,
    age: f32,
}

/// Orange AT Field panel at an absorbed impact. A shatter breaks it into shards.
struct FieldFlash {
    pos: Vec3,
    rot: Quat,
    age: f32,
    shattered: bool,
}

/// Angel wind-up cue. The life outlasts a short telegraph so the cue still reads.
struct Windup {
    id: u32,
    from: Vec3,
    to: Vec3,
    kind: AlienKind,
    age: f32,
    life: f32,
}

const FIELD_ABSORB_SECS: f32 = 1.35;
const FIELD_SHATTER_SECS: f32 = 1.45;
const WINDUP_MIN_SECS: f32 = 1.35;

fn field_life(shattered: bool) -> f32 {
    if shattered { FIELD_SHATTER_SECS } else { FIELD_ABSORB_SECS }
}

struct UnitState {
    /// Limb HP as of the last landed strike (what the screen shows).
    hp: [f32; 5],
    max: [f32; 5],
    kick: [f32; 5],
    blasted: bool,
    smoke_acc: f32,
    flame_acc: f32,
    wreck_age: f32,
}

pub struct Fx {
    pools: Vec<Pool>,
    parts: Vec<Particle>,
    ripples: Vec<Timed>,
    fields: Vec<FieldFlash>,
    windups: Vec<Windup>,
    blasts: Vec<Timed>,
    flares: Vec<(u32, f32)>,
    units: HashMap<u32, UnitState>,
    burn_sites: Vec<(Vec3, f32)>,
    city_seen: f32,
    camera: Option<DebrisCamera>,
    beacons: Vec<(Vec3, f32)>,
    big_beacons: bool,
    rng: Rng,
    t: f32,
}

/// Live camera snapshot, taken only when a collateral burst is about to spawn.
#[derive(Clone, Copy)]
struct DebrisCamera {
    eye: Vec3,
    fwd: Vec3,
    right: Vec3,
    up: Vec3,
    half: f32,
    aspect: f32,
    /// Right edge of the scene, in normalized 1280-wide coordinates.
    limit: f32,
}

impl DebrisCamera {
    fn new(cam: &blade_engine::FrameCamera, aspect: f32, hud_frac: f32) -> Self {
        let o = cam.transform.orientation;
        let q = Quat::from_xyzw(o.v.x, o.v.y, o.v.z, o.s);
        Self {
            eye: Vec3::from(cam.transform.position),
            fwd: q * -Vec3::Z,
            right: q * Vec3::X,
            up: q * Vec3::Y,
            half: (cam.fov_y * 0.5).tan(),
            aspect,
            limit: 1280.0 * (1.0 - hud_frac),
        }
    }

    fn screen(&self, p: Vec3) -> Option<(f32, f32)> {
        let d = p - self.eye;
        let depth = d.dot(self.fwd);
        if depth < 0.5 {
            return None;
        }
        let x = d.dot(self.right) / depth / (self.half * self.aspect);
        let y = d.dot(self.up) / depth / self.half;
        Some(((x + 1.0) * 0.5 * 1280.0, (1.0 - y) * 0.5 * 800.0))
    }

    fn pixels(&self, p: Vec3, radius: f32) -> f32 {
        let depth = (p - self.eye).dot(self.fwd).max(0.5);
        radius / depth / self.half * 400.0
    }

    /// Largest radius around p that stays below the upper HUD band.
    /// The boundary is a plane through the camera.
    fn dust_room(&self, p: Vec3) -> f32 {
        let c = 1.0 - 2.0 * DUST_HUD_BOTTOM / 800.0;
        let n = self.up - self.fwd * (c * self.half);
        -(p - self.eye).dot(n) / n.length().max(f32::EPSILON)
    }

    /// Base, plume height and final puff radius, capped once at spawn.
    fn dust_plume(&self, at: Vec3, into: Vec3, level: usize) -> (Vec3, f32, f32) {
        let mut base = at + into * 0.20;
        let desired = 2.6 * FACADE_SCALE[level];
        let mut radius = FACADE_DUST_MAX[level];
        // Lower the cloud when the impact leaves too little room below the HUD.
        while base.y > 1.2 && self.dust_room(base) < radius * 2.5 {
            base.y = (base.y - 0.2).max(1.2);
        }
        let room = self.dust_room(base).max(0.0);
        radius = radius.min(room * 0.65);
        let (mut lo, mut hi) = (0.0, desired);
        let top_room = radius * 0.75;
        if self.dust_room(base + Vec3::Y * desired) >= top_room {
            lo = desired;
        } else {
            for _ in 0..12 {
                let mid = (lo + hi) * 0.5;
                if self.dust_room(base + Vec3::Y * mid) >= top_room {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
        }
        (base, lo, radius)
    }

    /// Whether a dust sphere covers a fighter from this camera.
    fn dust_covers_fighter(&self, p: Vec3, radius: f32, e: Vec3) -> bool {
        let depth = (p - self.eye).dot(self.fwd);
        let body_depth = (e + Vec3::Y * 2.2 - self.eye).dot(self.fwd);
        // A fighter in front of the dust keeps its silhouette.
        if depth - radius > body_depth + 1.2 {
            return false;
        }
        let Some((x, y)) = self.screen(p) else { return false; };
        let (Some((ex, head)), Some((_, feet))) =
            (self.screen(e + Vec3::Y * 5.0), self.screen(e)) else { return false; };
        let half_w = self.pixels(e + Vec3::Y * 2.2, 1.35);
        let dx = ((x - ex).abs() - half_w).max(0.0);
        let dy = (head.min(feet) - y).max(y - feet.max(head)).max(0.0);
        let pr = self.pixels(p, radius) * 1.15;
        dx * dx + dy * dy < pr * pr
    }

    fn level(&self, p: Vec3) -> usize {
        let depth = (p - self.eye).dot(self.fwd) * self.half / (1.1f32 * 0.5).tan();
        if depth < 11.0 { 0 } else if depth < 15.0 { 1 } else { 2 }
    }
}

impl Fx {
    pub fn spawn(engine: &mut blade_engine::Engine, beacons: Vec<Vec3>, big_beacons: bool) -> Self {
        let models = MODELS.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_empty() {
                *c = build_models(engine);
            }
            c.clone()
        });
        let pools = models
            .into_iter()
            .map(|model| Pool { model, handles: Vec::new(), used: 0, shown: 0, idle: 0.0 })
            .collect();
        let beacons = beacons
            .into_iter()
            .enumerate()
            .map(|(i, p)| (p, (i as f32 * 0.618).fract()))
            .collect();
        Self {
            pools,
            parts: Vec::new(),
            ripples: Vec::new(),
            fields: Vec::new(),
            windups: Vec::new(),
            blasts: Vec::new(),
            flares: Vec::new(),
            units: HashMap::new(),
            burn_sites: Vec::new(),
            city_seen: -1.0,
            camera: None,
            beacons,
            big_beacons,
            rng: Rng::new(0x1eaf),
            t: 0.0,
        }
    }

    pub fn clear(&mut self, engine: &mut blade_engine::Engine) {
        for p in &mut self.pools {
            for h in p.handles.drain(..) {
                engine.remove_object(h);
            }
        }
        self.parts.clear();
    }

    fn emit(&mut self, p: Particle) {
        if self.parts.len() < MAX_PARTICLES {
            self.parts.push(p);
        }
    }

    fn burst(&mut self, at: Vec3, away: Vec3, sparks: usize, chunks: usize, hot: [f32; 3]) {
        for _ in 0..sparks {
            let r = &mut self.rng;
            let d = (away * r.range(0.4, 1.0) + Vec3::new(r.range(-1.0, 1.0), r.range(0.1, 1.2), r.range(-1.0, 1.0))).normalize_or_zero();
            let p = Particle {
                kind: Kind::Spark,
                pos: at,
                vel: d * r.range(4.0, 10.0),
                rot: Quat::IDENTITY,
                spin: Vec3::ZERO,
                age: 0.0,
                life: r.range(0.35, 0.7),
                size: 0,
                tint: hot,
            };
            self.emit(p);
        }
        for i in 0..chunks {
            let r = &mut self.rng;
            let d = (away * 0.6 + Vec3::new(r.range(-1.0, 1.0), r.range(0.6, 1.6), r.range(-1.0, 1.0))).normalize_or_zero();
            let p = Particle {
                kind: Kind::Chunk,
                pos: at,
                vel: d * r.range(3.0, 7.0),
                rot: Quat::from_rotation_y(r.range(0.0, 6.0)),
                spin: Vec3::new(r.range(-9.0, 9.0), r.range(-9.0, 9.0), r.range(-9.0, 9.0)),
                age: 0.0,
                life: r.range(1.6, 2.6),
                size: i % 2,
                tint: [1.0; 3],
            };
            self.emit(p);
        }
    }

    fn puff(&mut self, at: Vec3, rise: f32, dark: f32) {
        let r = &mut self.rng;
        let p = Particle {
            kind: Kind::Puff,
            pos: at + Vec3::new(r.range(-0.3, 0.3), 0.0, r.range(-0.3, 0.3)),
            vel: Vec3::new(0.35 + r.range(-0.2, 0.2), rise * r.range(0.8, 1.2), r.range(-0.25, 0.25)),
            rot: Quat::from_rotation_y(r.range(0.0, 6.0)),
            spin: Vec3::Y * r.range(-0.6, 0.6),
            age: 0.0,
            life: r.range(3.2, 4.6),
            size: 0,
            tint: [dark; 3],
        };
        self.emit(p);
    }


    /// The collateral facade if the live camera sees it, otherwise the nearest
    /// visible building edge. Evaluated once, when the burst spawns.
    fn debris_anchor(cam: &DebrisCamera, facade: Vec3, evas: &[Vec3]) -> (Vec3, Vec3) {
        let (lo, hi) = crate::procgen::skyline::street_bounds(0.0);
        let south = facade.z < (lo.y + hi.y) * 0.5;
        let mut original = facade;
        original.y = facade.y.clamp(1.8, 2.3);
        original.z = if south { lo.y + 1.5 } else { hi.y - 1.5 };
        let original_dir = if south { Vec3::Z } else { Vec3::NEG_Z };

        let mut best = (original, original_dir);
        let mut best_score = f32::MAX;
        let mut consider = |cand: Vec3, dir: Vec3, keep: bool| {
            // Both long canyon walls carry tall towers. The east end is an
            // open boulevard, so it is not a fallback facade.
            if (cam.eye - cand).dot(dir) <= 0.0 {
                return;
            }
            let level = cam.level(cand);
            let (base, height, radius) = cam.dust_plume(cand, dir, level);
            let along = Vec3::new(dir.z, 0.0, -dir.x);
            let mut score = cand.distance(facade) + if keep { 0.0 } else { 3.0 };
            // Prefer a place where a capped plume still has room to show.
            score += (1.0 - radius / FACADE_DUST_MAX[level]) * 60.0;
            let spread = [
                base,
                base + Vec3::Y * height,
                base - along * radius * 1.45,
                base + along * radius * 1.45,
            ];
            for p in spread {
                let Some((x, y)) = cam.screen(p) else {
                    return;
                };
                let pr = cam.pixels(p, radius);
                let left = 20.0 + pr * 1.05;
                let right = cam.limit - 20.0 - pr * 1.05;
                let outside = (left - x).max(0.0) + (x - right).max(0.0)
                    + (DUST_HUD_BOTTOM + pr - y).max(0.0) + (y - 620.0).max(0.0);
                score += outside * 0.8;
                for e in evas {
                    let depth = (p - cam.eye).dot(cam.fwd);
                    let body_depth = (*e + Vec3::Y * 2.2 - cam.eye).dot(cam.fwd);
                    let (Some((ex, head)), Some((_, feet))) =
                        (cam.screen(*e + Vec3::Y * 5.0), cam.screen(*e)) else { continue };
                    let half_w = cam.pixels(*e + Vec3::Y * 2.2, 1.25);
                    let dx = ((x - ex).abs() - half_w).max(0.0);
                    let dy = (head - y).max(y - feet).max(0.0);
                    if dx * dx + dy * dy < (pr * 0.9).powi(2) {
                        // Dust behind a fighter does not cover its silhouette.
                        score += if depth < body_depth + radius { 180.0 } else { 8.0 };
                    }
                }
            }
            // A side wall close to the camera overwhelms the frame. Prefer
            // background facades, where the whole burst and fighters stay visible.
            let depth = (cand - cam.eye).dot(cam.fwd);
            score += (15.0 - depth).max(0.0) * 5.0;
            // Prefer a facade comfortably inside the scene over one at its edge.
            if let Some((x, _)) = cam.screen(cand) {
                score += (cam.limit * 0.5 - x).abs() * 0.008;
            }
            if score < best_score {
                best_score = score;
                best = (cand, dir);
            }
        };
        consider(original, original_dir, true);
        for i in 0..25 {
            let x = lo.x + 3.0 + i as f32 / 24.0 * (hi.x - lo.x - 4.0);
            let y = facade.y.clamp(1.8, 2.3);
            consider(Vec3::new(x, y, lo.y + 1.5), Vec3::Z, false);
            consider(Vec3::new(x, y, hi.y - 1.5), Vec3::NEG_Z, false);
        }
        best
    }

    /// Make room for a facade effect if ambient smoke filled the particle pool.
    fn reserve_facade(&mut self) {
        if self.parts.len() >= MAX_PARTICLES {
            if let Some(i) = self.parts.iter().position(|p| p.kind == Kind::Puff && p.tint[1] <= 1.5) {
                self.parts.swap_remove(i);
            }
        }
    }

    /// Debris and a dust plume off a damaged facade, thrown into the street.
    fn facade_burst(&mut self, at: Vec3, into: Vec3, level: usize, cam: &DebrisCamera, evas: &[Vec3]) {
        let scale = FACADE_SCALE[level];
        // Spread along the wall rather than throwing dust toward the fighters.
        let along = Vec3::new(into.z, 0.0, -into.x);
        let (base, height, radius) = cam.dust_plume(at, into, level);
        for i in 0..10 {
            self.reserve_facade();
            let r = &mut self.rng;
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let p = Particle {
                kind: Kind::Chunk,
                pos: Vec3::new(at.x, base.y, at.z) + into * r.range(0.7, 1.1)
                    + along * (side * r.range(0.5, 1.6) * scale)
                    + Vec3::Y * r.range(0.0, 0.4 + height * 0.6),
                vel: into * r.range(0.1, 0.25)
                    + along * (side * r.range(0.35, 0.9) * scale)
                    + Vec3::Y * r.range(0.6, 1.5),
                rot: Quat::from_rotation_y(r.range(0.0, 6.0)),
                spin: Vec3::new(r.range(-5.0, 5.0), r.range(-5.0, 5.0), r.range(-5.0, 5.0)),
                age: 0.0,
                life: r.range(4.2, 5.2),
                size: 2 + level,
                tint: [1.0; 3],
            };
            self.emit(p);
        }
        // (lateral spread, fraction of the plume height)
        const FAN: [(f32, f32); 12] = [
            (0.0, 0.25),
            (-0.55, 0.15), (0.55, 0.20),
            (-0.25, 0.65), (0.30, 0.70),
            (-1.05, 0.35), (1.05, 0.40),
            (0.0, 1.00),
            (-0.65, 0.85), (0.70, 0.85),
            (-1.45, 0.10), (1.45, 0.15),
        ];
        for (i, (lateral, vertical)) in FAN.into_iter().enumerate() {
            let start = base + along * (lateral * radius * 0.30) + Vec3::Y * (vertical * height * 0.30);
            let end = base + along * (lateral * radius * 1.05) + Vec3::Y * (vertical * height);
            // Fit the entire straight trajectory below the HUD and clear of
            // the Evas. Puffs grow through pooled meshes up to this limit.
            let room = cam.dust_room(start).min(cam.dust_room(end));
            let limit = radius.min(room);
            let mut chosen = FACADE_DUST_R.iter().rposition(|r| *r <= limit);
            while let Some(idx) = chosen {
                let r = FACADE_DUST_R[idx];
                let clear = [0.0, 0.25, 0.5, 0.75, 1.0].into_iter().all(|t| {
                    let p = start.lerp(end, t);
                    evas.iter().all(|e| !cam.dust_covers_fighter(p, r, *e))
                });
                if clear {
                    break;
                }
                chosen = idx.checked_sub(1);
            }
            let Some(idx) = chosen else { continue; };
            self.reserve_facade();
            let shade = if i % 3 == 0 { 0.80 } else { 1.0 };
            self.emit(Particle {
                kind: Kind::Puff,
                pos: start,
                vel: (end - start) / FACADE_DUST_SECS,
                rot: Quat::IDENTITY,
                spin: Vec3::ZERO,
                age: 0.0,
                life: FACADE_DUST_SECS,
                size: idx,
                tint: [shade, 2.0, 0.0],
            });
        }
        log::info!("FX: building debris at {:.1}s ({:.1}, {:.1}, {:.1}), size {}", self.t, at.x, at.y, at.z, level);
    }

    fn flame(&mut self, at: Vec3) {
        let r = &mut self.rng;
        let p = Particle {
            kind: Kind::Flame,
            pos: at + Vec3::new(r.range(-0.35, 0.35), 0.0, r.range(-0.35, 0.35)),
            vel: Vec3::new(0.0, r.range(1.4, 2.4), 0.0),
            rot: Quat::IDENTITY,
            spin: Vec3::ZERO,
            age: 0.0,
            life: r.range(0.35, 0.6),
            size: (r.f() > 0.5) as usize,
            tint: [1.0; 3],
        };
        self.emit(p);
    }

    fn unit(&mut self, mission: &Mission, id: u32) -> Option<&mut UnitState> {
        let mech = mission.mech(id)?;
        Some(self.units.entry(id).or_insert_with(|| {
            let mut hp = [0.0; 5];
            let mut max = [1.0; 5];
            for l in &mech.limbs {
                hp[limb_index(l.kind)] = l.hp;
                max[limb_index(l.kind)] = l.max_hp.max(1.0);
            }
            UnitState { hp, max, kick: [0.0; 5], blasted: mech.destroyed, smoke_acc: 0.0, flame_acc: 0.0, wreck_age: 10.0 }
        }))
    }

    /// A strike landed (Arena's deferred hit): sparks + debris at the contact
    /// point, the limb that lost HP recoils, an Angel core flares.
    pub fn hit(&mut self, id: u32, dir: Vec3, mission: &Mission, visuals: &HashMap<u32, MechVisual>) {
        let Some(vis) = visuals.get(&id) else { return };
        let chest = vis.pos + Vec3::Y * super::chest_height(vis.alien);
        let at = chest - dir * 0.6;
        let angel = vis.alien.is_some();
        let hot = if angel { [1.3, 0.55, 0.9] } else { [1.4, 1.0, 0.7] };
        let mut severed = false;
        if let Some(mech) = mission.mech(id) {
            let now: Vec<(usize, f32)> = mech.limbs.iter().map(|l| (limb_index(l.kind), l.hp)).collect();
            if let Some(st) = self.unit(mission, id) {
                for (li, hp) in now {
                    if hp < st.hp[li] - 0.01 {
                        st.kick[li] = 1.0;
                        severed |= li > 0 && hp <= 0.0 && st.hp[li] > 0.0;
                    }
                    st.hp[li] = hp;
                }
            }
        }
        if severed {
            log::info!("FX: unit {id} lost a limb at {:.1}s", self.t);
        }
        self.burst(at, -dir + Vec3::Y * 0.3, if severed { 26 } else { 16 }, if severed { 9 } else { 5 }, hot);
        if angel && vis.rig.core().is_some() {
            self.flares.push((id, 0.0));
        }
    }

    /// AT Field block: an orange hexagonal ripple facing the attacker, plus a
    /// larger octagonal panel. A shattered field breaks the panel into shards.
    pub fn block(&mut self, id: u32, dir: Vec3, shattered: bool, visuals: &HashMap<u32, MechVisual>) {
        let Some(vis) = visuals.get(&id) else { return };
        let face = (-dir).normalize_or_zero();
        let at = vis.pos + Vec3::Y * super::chest_height(vis.alien) + face * 1.25;
        let rot = Quat::from_rotation_arc(Vec3::Z, if face == Vec3::ZERO { Vec3::Z } else { face });
        self.ripples.push(Timed { pos: at, rot, age: 0.0 });
        self.fields.push(FieldFlash { pos: at, rot, age: 0.0, shattered });
        self.burst(at, face, 8, 0, [0.9, 0.7, 0.3]);
        log::info!(
            "FX: AT Field {} on unit {id} at {:.1}s",
            if shattered { "shatter" } else { "absorb" },
            self.t
        );
    }

    /// Angel wind-up: core pulse, a ground warning toward the target, and the
    /// attacker's weapon glow (Sachiel lance, Shamshel whips).
    pub fn windup(&mut self, id: u32, from: Vec3, to: Vec3, kind: AlienKind, telegraph: f32) {
        let life = telegraph.max(WINDUP_MIN_SECS) + 0.28;
        self.windups.retain(|w| w.id != id);
        self.windups.push(Windup { id, from, to, kind, age: 0.0, life });
        log::info!("FX: Angel wind-up on unit {id} at {:.1}s", self.t);
    }

    /// Turn standing crosses so the crossbar (local Z) is parallel to the
    /// image plane of a camera looking along 'fwd' (yaw only: the pillar
    /// stays vertical), so the bar reads horizontal on screen.
    pub fn face_crosses(&mut self, fwd: Vec3) {
        let right = fwd.cross(Vec3::Y);
        if right.length_squared() < 1e-6 {
            return;
        }
        for b in &mut self.blasts {
            b.rot = Quat::from_rotation_y(right.x.atan2(right.z));
        }
    }

    /// Seconds the standing death cross has been up (0 when there is none).
    pub fn cross_age(&self) -> f32 {
        self.blasts.first().map_or(0.0, |b| b.age)
    }

    /// Base of the Angel death cross while one is on screen.
    pub fn cross_pos(&self) -> Option<Vec3> {
        self.blasts.first().map(|b| b.pos)
    }

    /// Point lights for the cross blast (fit in the 8-light budget).
    /// Seconds for the shader's window flicker (wrapped).
    pub fn clock(&self) -> f32 {
        self.t.rem_euclid(600.0)
    }

    pub fn lights(&self) -> Vec<([f32; 3], [f32; 3], f32, f32)> {
        let mut out = Vec::new();
        for b in &self.blasts {
            if b.age < 1.6 {
                let k = 1.0 - (b.age / 1.6);
                let p = b.pos + Vec3::Y * 3.0;
                out.push(([p.x, p.y, p.z], [1.0, 0.55, 0.25], 2600.0 * k * k, 16.0));
            }
            // The cross lights its street for as long as it burns: a warm red
            // light at the bar, fading with the launch.
            let heat = if b.age < 1.5 { 1.0 } else { (1.0 - (b.age - 1.5) / (BLAST_SECS - 1.5)).max(0.0) };
            let p = b.pos + Vec3::Y * (BAR_Y - 2.0);
            out.push(([p.x, p.y, p.z], [1.0, 0.3, 0.18], 2200.0 * heat, 30.0));
        }
        out
    }

    fn place(&mut self, engine: &mut blade_engine::Engine, s: Shape, pos: Vec3, rot: Quat, tint: [f32; 4]) {
        let pool = &mut self.pools[pool_of(s)];
        if pool.used == pool.handles.len() {
            if pool.handles.len() >= 96 {
                return;
            }
            let h = engine.add_object_with_model("fx", pool.model, xf(HIDE, Quat::IDENTITY), blade_engine::DynamicInput::SetPosition);
            pool.handles.push(h);
        }
        let h = pool.handles[pool.used];
        pool.used += 1;
        engine.teleport_object(h, xf(pos, rot));
        engine.set_color_tint(h, tint);
    }

    pub fn tick(&mut self, engine: &mut blade_engine::Engine, mission: &Mission, visuals: &mut HashMap<u32, MechVisual>, battle: bool, dt: f32) {
        self.t += dt;
        let warm = self.t < 0.2;
        for p in &mut self.pools {
            p.used = 0;
        }

        // Aircraft beacons: short red blink, each on its own phase.
        for i in 0..self.beacons.len() {
            let (pos, ph) = self.beacons[i];
            let k = (self.t * 0.8 + ph).fract();
            if k < 0.2 {
                // A soft double pulse, like an aircraft strobe.
                let f = if k < 0.07 || k > 0.11 { 1.0 } else { 0.35 };
                let size = if self.big_beacons { 2 } else { 0 };
                self.place(engine, Shape::Blink(size), pos, Quat::IDENTITY, [f, f, f, FX_TAG]);
            }
        }

        if battle {
            self.tick_units(engine, mission, visuals, warm, dt);
        }

        // Particles.
        let mut parts = std::mem::take(&mut self.parts);
        parts.retain_mut(|p| {
            p.age += dt;
            if p.age >= p.life {
                return false;
            }
            let k = p.age / p.life;
            match p.kind {
                Kind::Spark => {
                    p.vel.y -= 11.0 * dt;
                    p.pos += p.vel * dt;
                    if p.pos.y < 0.02 {
                        return false;
                    }
                }
                Kind::Chunk => {
                    p.vel.y -= if p.size >= 2 { 6.0 } else { 14.0 } * dt;
                    p.pos += p.vel * dt;
                    p.rot = (Quat::from_scaled_axis(p.spin * dt) * p.rot).normalize();
                    let radius = if p.size >= 2 { FACADE_RUBBLE_R[p.size - 2] * 0.5 } else { CHUNK_R[p.size] };
                    let floor = radius * 0.6 - if k > 0.8 { (k - 0.8) * 2.0 } else { 0.0 };
                    if p.pos.y < floor {
                        p.pos.y = floor;
                        if p.vel.y < 0.0 {
                            p.vel.y *= -0.32;
                            p.vel.x *= 0.55;
                            p.vel.z *= 0.55;
                            p.spin *= 0.5;
                        }
                    }
                }
                Kind::Puff if p.tint[1] > 1.5 => {
                    // Straight, time-based billow over the path checked at spawn.
                    p.pos += p.vel * dt;
                }
                Kind::Puff => {
                    p.vel *= (-0.35 * dt).exp();
                    p.pos += p.vel * dt;
                    p.rot = (Quat::from_scaled_axis(p.spin * dt) * p.rot).normalize();
                    p.size = if k > 0.86 { 2 } else { ((k * 5.0) as usize).min(3) };
                }
                Kind::Flame => {
                    p.pos += p.vel * dt;
                }
            }
            true
        });
        for p in &parts {
            let k = p.age / p.life;
            match p.kind {
                Kind::Spark => {
                    let rot = Quat::from_rotation_arc(Vec3::Y, p.vel.normalize_or_zero().try_into_unit());
                    let f = (1.0 - k) * 1.6;
                    let c = [p.tint[0] * f, p.tint[1] * f * (1.0 - 0.5 * k), p.tint[2] * f * (1.0 - k), FX_TAG];
                    self.place(engine, Shape::Spark, p.pos, rot, c);
                }
                Kind::Chunk if p.size >= 2 => {
                    self.place(engine, Shape::Rubble(p.size - 2), p.pos, p.rot, [1.0, 1.0, 1.0, 1.0])
                }
                Kind::Chunk => self.place(engine, Shape::Chunk(p.size), p.pos, p.rot, [1.0, 1.0, 1.0, 1.0]),
                Kind::Puff => {
                    // Wisps: soft in, long fade out, darker near the fire.
                    let g = 0.55 + 0.5 * p.tint[0] + 0.5 * k;
                    let opacity = 0.62 * (1.0 - k).powf(1.4) * (k * 9.0).min(1.0);
                    if p.tint[1] > 1.5 {
                        // Grey concrete dust, translucent from the first frame
                        // and thinning out as each puff expands.
                        let size = facade_dust_size(p.size, k);
                        let opacity = 0.70 * (1.0 - k);
                        let shade = p.tint[0];
                        self.place(engine, Shape::FacadeDust(size), p.pos, p.rot,
                            [shade, shade, shade, 2.0 + opacity]);
                    } else {
                        self.place(engine, Shape::Puff(p.size), p.pos, p.rot, [g * 1.04, g, g * 0.98, 2.0 + opacity]);
                    }
                }
                Kind::Flame => {
                    let f = 1.0 - k;
                    self.place(engine, Shape::Flame(p.size), p.pos, Quat::IDENTITY, [1.0 * f + 0.2, 0.7 * f * f + 0.05, 0.5 * f * f, FX_TAG]);
                }
            }
        }
        self.parts.append(&mut parts);

        // AT Field ripples: three hex rings chase out from the contact point.
        let mut ripples = std::mem::take(&mut self.ripples);
        ripples.retain_mut(|r| {
            r.age += dt;
            r.age < 0.75
        });
        for r in &ripples {
            for j in 0..3 {
                let a = r.age - j as f32 * 0.09;
                if !(0.0..0.48).contains(&a) {
                    continue;
                }
                let k = a / 0.48;
                let s = ((k * 4.0) as usize).min(3);
                let f = (1.0 - k) * 1.5 + 0.2;
                let spin = Quat::from_rotation_z(j as f32 * 0.35);
                self.place(engine, Shape::Hex(s), r.pos, r.rot * spin, [f, f * 0.85, f * 0.6, FX_TAG]);
            }
        }
        self.ripples = ripples;

        // AT Field panel: an orange octagon facing the attacker, fading out.
        // Absorb holds the plate and lets the hex ripples chase across it.
        // Shatter flashes the plate, then throws its shards outward.
        let mut fields = std::mem::take(&mut self.fields);
        fields.retain_mut(|f| {
            f.age += dt;
            f.age < field_life(f.shattered)
        });
        for f in &fields {
            let life = field_life(f.shattered);
            let k = (f.age / life).clamp(0.0, 1.0);
            if f.shattered {
                if f.age < 0.55 {
                    let fade = 1.0 - f.age / 0.55;
                    let g = 1.6 + 1.8 * fade;
                    self.place(engine, Shape::Panel, f.pos, f.rot, [g, g * 0.78, g * 0.42, FX_SAT_TAG]);
                    self.place(engine, Shape::Panel, f.pos, f.rot * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), [g, g * 0.78, g * 0.42, FX_SAT_TAG]);
                }
                let fly = ((f.age - 0.12) / (life - 0.12)).clamp(0.0, 1.0);
                if f.age >= 0.12 {
                    let fade = (1.0 - fly).powf(0.8);
                    for i in 0..8 {
                        let a = i as f32 / 8.0 * std::f32::consts::TAU + std::f32::consts::FRAC_PI_8;
                        let local = Vec3::new(a.cos(), a.sin(), 0.15) * (1.35 + fly * 1.3);
                        let pos = f.pos + f.rot * local;
                        let spin = f.rot * Quat::from_rotation_z(a + fly * 2.2) * Quat::from_rotation_x(fly * 1.4);
                        let g = 0.35 + 1.8 * fade;
                        self.place(engine, Shape::Shard, pos, spin, [g, g * 0.55, g * 0.28, FX_SAT_TAG]);
                    }
                }
            } else {
                let fade = (1.0 - k).powf(0.7);
                let pulse = 0.85 + 0.25 * (f.age * 28.0).sin().abs();
                let g = (1.15 + 1.3 * fade) * pulse;
                let tint = [g, g * 0.68, g * 0.22, FX_SAT_TAG];
                self.place(engine, Shape::Panel, f.pos, f.rot, tint);
                self.place(engine, Shape::Panel, f.pos, f.rot * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), tint);
            }
        }

        self.fields = fields;

        // Angel wind-up cues.
        let mut windups = std::mem::take(&mut self.windups);
        windups.retain_mut(|w| {
            w.age += dt;
            w.age < w.life
        });
        for w in &windups {
            let k = (w.age / w.life).clamp(0.0, 1.0);
            let build = (w.age / 0.18).min(1.0);
            let fade = if k < 0.72 { 1.0 } else { (1.0 - k) / 0.28 };
            let pulse = 0.7 + 0.3 * (w.age * 16.0).sin().abs();
            let g = build * fade * pulse;
            if let Some(vis) = visuals.get(&w.id) {
                if let Some((c, _)) = vis.rig.core() {
                    let s = if g > 0.75 { 2 } else if g > 0.4 { 1 } else { 0 };
                    let hot = 0.6 + 2.4 * g;
                    self.place(engine, Shape::Flare(s), c, Quat::IDENTITY, [hot, hot * 0.45, hot * 0.35, FX_TAG]);
                }
                let side = Vec3::new(-vis.yaw.cos(), 0.0, vis.yaw.sin());
                let fwd = (w.to - vis.pos).with_y(0.0).normalize_or_zero();
                match w.kind {
                    AlienKind::Mass => {
                        // Sachiel: both hand-lances glow as the arms coil back.
                        for sign in [-1.0f32, 1.0] {
                            let at = vis.pos + Vec3::Y * 2.15 + fwd * 0.55 + side * (0.85 * sign);
                            let hot = 0.5 + 2.2 * g;
                            self.place(engine, Shape::Flare(1), at, Quat::IDENTITY, [hot, hot * 0.35, hot * 0.22, FX_TAG]);
                        }
                    }
                    AlienKind::Splinter => {
                        // Shamshel: whip tips crackle beside the body.
                        for sign in [-1.0f32, 1.0] {
                            let flick = (w.age * 22.0 + sign).sin();
                            let at = vis.pos + Vec3::Y * (1.7 + 0.25 * flick) + fwd * (1.3 + 0.3 * flick) + side * (1.15 * sign);
                            let hot = 0.4 + 2.0 * g;
                            self.place(engine, Shape::Spark, at, Quat::from_rotation_z(flick), [hot, hot * 0.35, hot * 0.85, FX_TAG]);
                            self.place(engine, Shape::Flare(0), at, Quat::IDENTITY, [hot * 0.8, hot * 0.25, hot * 0.7, FX_TAG]);
                        }
                    }
                }
            }
            let delta = (w.to - w.from).with_y(0.0);
            let dist = delta.length();
            if dist > 0.4 {
                let dir = delta / dist;
                let rot = Quat::from_rotation_arc(Vec3::Z, dir);
                let n = ((dist / 1.15).floor() as usize).clamp(2, 7);
                for i in 0..n {
                    let u = (i as f32 + 0.65) / (n as f32 + 0.3);
                    let at = w.from + dir * (dist * u) + Vec3::Y * 0.06;
                    let wave = 0.55 + 0.45 * (w.age * 9.0 - i as f32 * 0.7).sin().abs();
                    let hot = g * wave;
                    let tint = match w.kind {
                        AlienKind::Splinter => [hot * 1.1, hot * 0.35, hot * 0.9, FX_SAT_TAG],
                        AlienKind::Mass => [hot * 1.2, hot * 0.32, hot * 0.18, FX_SAT_TAG],
                    };
                    self.place(engine, Shape::Warn, at, rot, tint);
                }
            }
        }

        // Cross blast: a bright base flash, then the thin cross climbs out of
        // the street, holds, and launches skyward.
        let mut blasts = std::mem::take(&mut self.blasts);
        blasts.retain_mut(|b| {
            b.age += dt;
            b.age < BLAST_SECS
        });
        for b in &blasts {
            let a = b.age;
            let y = cross_y(a);
            let flick = 1.0 + 0.12 * (a * 47.0).sin();
            let heat = if a < 1.5 { 1.0 } else { 1.0 - (a - 1.5) / (BLAST_SECS - 1.5) };
            let q = flick * heat + 0.15;
            let rim = [q, q, q, FX_SAT_TAG];
            self.place(engine, Shape::Cross, b.pos + Vec3::Y * y, b.rot, rim);
            let w = (1.15 * flick * heat + 0.15).max(0.0);
            self.place(engine, Shape::CrossCore, b.pos + Vec3::Y * y, b.rot, [w, w * 0.96, w * 0.92, FX_TAG]);
            let e = (flick * heat).clamp(0.0, 1.0) * 0.9 + 0.1;
            self.place(engine, Shape::CrossEdge, b.pos + Vec3::Y * y, b.rot, [e, e, e, FX_TAG]);
            // Glow halos and the faint light shaft: screen-door translucent.
            let op = heat.clamp(0.0, 1.0);
            self.place(engine, Shape::CrossHalo(0), b.pos + Vec3::Y * y, b.rot, [1.0, 1.0, 1.0, FX_SAT_DITHER + 0.2 * op]);
            self.place(engine, Shape::CrossHalo(1), b.pos + Vec3::Y * y, b.rot, [1.0, 1.0, 1.0, FX_SAT_DITHER + 0.4 * op]);
            self.place(engine, Shape::CrossShaft, b.pos + Vec3::Y * y, b.rot, [1.0, 1.0, 1.0, FX_SAT_DITHER + 0.1 * op]);
            if a < 0.3 {
                let k = a / 0.3;
                let f = (1.0 - k) * (1.0 - k) * 1.1 + 0.05;
                self.place(engine, Shape::Flash, b.pos + Vec3::Y * 0.9, Quat::IDENTITY, [f, f * 0.9, f * 0.85, FX_TAG]);
            }
            if a < 0.8 {
                let k = a / 0.8;
                let s = ((k * 4.0) as usize).min(3);
                let f = (1.0 - k) * 1.8;
                self.place(engine, Shape::Shock(s), b.pos + Vec3::Y * 0.08, Quat::IDENTITY, [f, f * 0.6, f * 0.45, FX_TAG]);
            }
        }
        // A light column over each player Eva while a cross is up, so it reads
        // from the far establishing vantage where a body is a few pixels.
        if let Some(b) = blasts.first() {
            let fade_in = (b.age / 0.25).clamp(0.0, 1.0);
            let fade_out = if b.age < 1.5 { 1.0 } else { (1.0 - (b.age - 1.5) / (BLAST_SECS - 1.5)).clamp(0.0, 1.0) };
            let q = fade_in * fade_out * (0.8 + 0.2 * (self.t * 4.0).sin());
            for m in mission.mechs.iter().filter(|m| !m.destroyed && m.team == crate::units::Team::Player && m.alien.is_none()) {
                let Some(v) = visuals.get(&m.id) else { continue };
                let at = Vec3::new(v.pos.x, b.pos.y + 0.1, v.pos.z);
                self.place(engine, Shape::EvaBeam, at, Quat::IDENTITY, [q, q, q, 2.0 + 0.55 * fade_in * fade_out]);
            }
        }
        self.blasts = blasts;

        self.windups = windups;

        // Hide what is left over; trim pools that stayed oversized.
        for p in &mut self.pools {
            for j in p.used..p.shown.min(p.handles.len()) {
                engine.teleport_object(p.handles[j], xf(HIDE, Quat::IDENTITY));
            }
            p.shown = p.used;
            if p.handles.len() > p.used + 4 {
                p.idle += dt;
                if p.idle > 2.5 {
                    if let Some(h) = p.handles.pop() {
                        engine.remove_object(h);
                    }
                }
            } else {
                p.idle = 0.0;
            }
        }
    }

    pub fn needs_debris_camera(&self, mission: &Mission) -> bool {
        self.city_seen >= 0.0 && mission.city_hp < self.city_seen - 0.5 && self.burn_sites.len() < 5
    }

    pub fn set_debris_camera(&mut self, cam: &blade_engine::FrameCamera, aspect: f32, hud_frac: f32) {
        self.camera = Some(DebrisCamera::new(cam, aspect, hud_frac));
    }

    fn tick_units(&mut self, engine: &mut blade_engine::Engine, mission: &Mission, visuals: &mut HashMap<u32, MechVisual>, warm: bool, dt: f32) {
        // Collateral damage: each lost point of city protection lights a
        // facade fire along the canyon walls (capped).
        if self.city_seen < 0.0 {
            self.city_seen = mission.city_hp;
        }
        while mission.city_hp < self.city_seen - 0.5 {
            self.city_seen -= 3.0;
            if self.burn_sites.len() >= 5 {
                continue;
            }
            let (lo, hi) = crate::procgen::skyline::street_bounds(0.0);
            let n = self.burn_sites.len();
            let x = lo.x + 4.0 + (n as f32 * 0.37 + 0.2).fract() * (hi.x - lo.x - 3.0);
            let z = if n % 2 == 0 { lo.y - 1.6 } else { hi.y + 1.6 };
            let y = 3.0 + (n as f32 * 0.53).fract() * 5.0;
            let pos = Vec3::new(x, y, z);
            self.burn_sites.push((pos, 0.0));
            // Burst on the collateral facade this burn site belongs to. If
            // that wall is off the battle camera, use the nearest visible
            // building edge, and keep the plume off the Evas.
            let mut evas = [Vec3::ZERO; 8];
            let mut n_eva = 0usize;
            for v in visuals.values() {
                if n_eva < evas.len() {
                    evas[n_eva] = v.pos;
                    n_eva += 1;
                }
            }
            if let Some(cam) = self.camera {
                let (face, into) = Self::debris_anchor(&cam, pos, &evas[..n_eva]);
                self.facade_burst(face, into, cam.level(face), &cam, &evas[..n_eva]);
            }
        }

        for i in 0..self.burn_sites.len() {
            let (pos, acc) = self.burn_sites[i];
            let acc = acc + dt * 2.6;
            let n = acc as usize;
            for _ in 0..n {
                self.puff(pos, 1.3, 0.75);
                if self.rng.f() < 0.6 {
                    self.flame(pos + Vec3::Y * -0.3);
                }
            }
            self.burn_sites[i].1 = acc - n as f32;
        }

        let mut flares = std::mem::take(&mut self.flares);
        flares.retain_mut(|f| {
            f.1 += dt;
            f.1 < 0.42
        });
        for &(id, age) in &flares {
            if let Some((c, r)) = visuals.get(&id).and_then(|v| v.rig.core()) {
                let k = age / 0.42;
                let s = if k < 0.25 { 0 } else if k < 0.55 { 1 } else { 2 }.min(if r > 0.4 { 2 } else { 1 });
                let f = (1.0 - k) * 2.2 + 0.2;
                self.place(engine, Shape::Flare(s), c, Quat::IDENTITY, [f, f * 0.55, f * 0.5, FX_TAG]);
            }
        }
        self.flares = flares;

        for mech in &mission.mechs {
            let id = mech.id;
            let Some(vis) = visuals.get_mut(&id) else { continue };
            let locked = vis.death_locked;
            let pos = vis.pos;
            let core = vis.rig.core();
            let Some(st) = self.unit(mission, id) else { continue };
            for k in st.kick.iter_mut() {
                *k = (*k - dt / 0.45).max(0.0);
            }
            let ease: [f32; 5] = st.kick.map(|k| super::smooth01(k));
            let lost: [bool; 5] = std::array::from_fn(|i| i > 0 && st.hp[i] <= 0.0);
            let torso = st.hp[0] / st.max[0];
            let new_blast = locked && !st.blasted;
            if locked {
                st.blasted = true;
                st.wreck_age = if new_blast { 0.0 } else { st.wreck_age + dt };
            }
            let wreck_age = st.wreck_age;
            vis.rig.set_damage(lost, ease);
            let angel = vis.alien.is_some();
            if angel && !locked && !warm {
                // Search the kill shot's vantage a slice per frame while the
                // Angel lives, so its cut finds the answer ready.
                super::skyline::prewarm(pos, Vec3::ZERO);
            }
            if new_blast && !warm {
                if angel {
                    self.blasts.push(Timed { pos, rot: Quat::IDENTITY, age: 0.0 });
                }
                self.burst(pos + Vec3::Y * 1.6, Vec3::Y, 30, 12, [1.5, 0.9, 0.5]);
                for _ in 0..6 {
                    self.puff(pos + Vec3::Y * 0.8, 2.2, 0.6);
                }
            }
            if locked {
                // Wreck fire: hot for the first seconds, then a smoulder.
                let st = self.units.get_mut(&id).unwrap();
                st.smoke_acc += dt * if wreck_age < 5.0 { 4.0 } else { 2.2 };
                st.flame_acc += dt * if wreck_age < 5.0 { 7.0 } else { 2.5 };
                let (ns, nf) = (st.smoke_acc as usize, st.flame_acc as usize);
                st.smoke_acc -= ns as f32;
                st.flame_acc -= nf as f32;
                for _ in 0..ns {
                    self.puff(pos + Vec3::Y * 0.9, 1.5, 0.55);
                }
                for _ in 0..nf {
                    self.flame(pos + Vec3::Y * 0.35);
                }
                continue;
            }
            // Dim core: a dark shell closes over a weakened Angel core.
            if let (true, Some((c, r))) = (angel && torso < 0.4, core) {
                let s = DIM_R.iter().position(|&d| d >= r * 1.08).unwrap_or(DIM_R.len() - 1);
                let throb = if torso > 0.0 { 0.8 + 0.25 * (self.t * 6.0).sin().abs() } else { 0.6 };
                self.place(engine, Shape::DimCore(s), c, Quat::IDENTITY, [throb, throb, throb, 1.0]);
            }
            // Severed stumps drip sparks.
            for (li, gone) in lost.iter().enumerate() {
                if *gone && self.rng.f() < dt * 4.0 {
                    if let Some(at) = visuals.get(&id).and_then(|v| v.rig.stump(li)) {
                        self.burst(at, Vec3::Y * -0.2, 3, 0, [1.4, 0.9, 0.5]);
                    }
                }
            }
        }
        let alive: HashSet<u32> = mission.mechs.iter().map(|m| m.id).collect();
        self.units.retain(|id, _| alive.contains(id));
    }
}

trait UnitOr {
    fn try_into_unit(self) -> Vec3;
}
impl UnitOr for Vec3 {
    fn try_into_unit(self) -> Vec3 {
        if self == Vec3::ZERO { Vec3::Y } else { self }
    }
}

fn xf(pos: Vec3, q: Quat) -> blade_engine::Transform {
    blade_engine::Transform {
        position: pos.into(),
        orientation: mint::Quaternion { s: q.w, v: [q.x, q.y, q.z].into() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_indices_cover_every_shape_once() {
        let shapes: Vec<Shape> = std::iter::once(Shape::Spark)
            .chain((0..2).map(Shape::Chunk))
            .chain((0..4).map(Shape::Puff))
            .chain((0..2).map(Shape::Flame))
            .chain((0..4).map(Shape::Hex))
            .chain((0..4).map(Shape::Shock))
            .chain((0..3).map(Shape::Flare))
            .chain((0..4).map(Shape::DimCore))
            .chain([Shape::Cross])
            .chain((0..3).map(Shape::Blink))
            .chain([Shape::CrossCore, Shape::Flash])
            .chain((0..2).map(Shape::CrossHalo))
            .chain([Shape::CrossShaft, Shape::CrossEdge])
            .chain([Shape::EvaBeam, Shape::Panel, Shape::Shard, Shape::Warn])
            .chain((0..3).map(Shape::Rubble))
            .chain((0..FACADE_DUST_R.len()).map(Shape::FacadeDust))
            .collect();
        let idx: Vec<usize> = shapes.iter().map(|&s| pool_of(s)).collect();
        assert_eq!(idx, (0..POOLS).collect::<Vec<_>>());
    }

    #[test]
    fn shatter_outlives_an_absorbed_field() {
        assert!(field_life(true) > field_life(false));
        assert!(field_life(false) > 0.5);
    }

    #[test]
    fn collateral_bursts_follow_the_live_camera() {
        let (lo, hi) = crate::procgen::skyline::street_bounds(0.0);
        let left_cam = super::super::frame_camera(Vec3::new(3.0, 4.5, 16.0), Vec3::new(3.0, 4.5, 0.0), 0.6, 0.0);
        let right_cam = super::super::frame_camera(Vec3::new(13.0, 4.5, 16.0), Vec3::new(13.0, 4.5, 0.0), 0.6, 0.0);
        let left = DebrisCamera::new(&left_cam, 1.6, 0.0);
        let right = DebrisCamera::new(&right_cam, 1.6, 0.0);
        let hidden = Vec3::new(13.0, 2.2, lo.y - 1.6);
        let visible = Vec3::new(3.0, 2.2, lo.y - 1.6);
        let street = Vec3::new(visible.x, visible.y, lo.y + 1.5);
        assert_eq!(Fx::debris_anchor(&left, visible, &[]).0, street);
        let (at, into) = Fx::debris_anchor(&left, hidden, &[]);
        let (x, y) = left.screen(at).unwrap();
        assert!((0.0..left.limit).contains(&x) && (0.0..800.0).contains(&y));
        assert!(at.z > lo.y && at.z < hi.y && into.z.abs() > 0.5);
        let (kept, _) = Fx::debris_anchor(&right, hidden, &[]);
        assert_eq!(kept, Vec3::new(hidden.x, hidden.y, lo.y + 1.5));
        assert_ne!(at, kept, "the same facade should move with the live camera");
        assert!(left.level(left.eye + left.fwd * 25.0) > left.level(left.eye + left.fwd * 8.0));
    }

    #[test]
    fn facade_dust_stays_below_the_hud_and_grows() {
        let camera = super::super::frame_camera(Vec3::new(3.0, 3.0, 18.0), Vec3::new(3.0, 1.0, 0.0), 1.1, 0.0);
        let cam = DebrisCamera::new(&camera, 1.6, 0.3);
        let mut fx = Fx {
            pools: Vec::new(),
            parts: Vec::new(),
            ripples: Vec::new(),
            fields: Vec::new(),
            windups: Vec::new(),
            blasts: Vec::new(),
            flares: Vec::new(),
            units: HashMap::new(),
            burn_sites: Vec::new(),
            city_seen: 0.0,
            camera: Some(cam),
            beacons: Vec::new(),
            big_beacons: false,
            rng: Rng::new(1),
            t: 0.0,
        };
        let fighter = Vec3::new(3.0, 0.0, 3.0);
        for y in [1.0, 2.3, 4.0, 6.0, 12.0] {
            fx.parts.clear();
            let at = Vec3::new(3.0, y, 0.5);
            let (_, height, _) = cam.dust_plume(at, Vec3::Z, 2);
            assert!((0.0..=2.6 * FACADE_SCALE[2]).contains(&height));
            fx.facade_burst(at, Vec3::Z, 2, &cam, &[fighter]);
            let dust: Vec<_> = fx.parts.iter().filter(|p| p.kind == Kind::Puff).collect();
            assert!(!dust.is_empty());
            for p in dust {
                assert_eq!(p.life, 1.5);
                let mut previous = 0;
                for i in 0..=10 {
                    let k = i as f32 / 10.0;
                    let size = facade_dust_size(p.size, k);
                    assert!(size >= previous);
                    previous = size;
                    let center = p.pos + p.vel * (p.life * k);
                    let radius = FACADE_DUST_R[size];
                    assert!(!cam.dust_covers_fighter(center, radius, fighter));
                    for dir in [cam.up, -cam.up, cam.right, -cam.right, cam.fwd, -cam.fwd] {
                        let (_, screen_y) = cam.screen(center + dir * radius).unwrap();
                        assert!(screen_y >= DUST_HUD_BOTTOM - 0.1, "dust at y={y} reaches {screen_y}");
                    }
                }
                assert!(FACADE_DUST_R[facade_dust_size(p.size, 0.0)] < FACADE_DUST_R[p.size]);
            }
        }
        let max = FACADE_DUST_R.len() - 1;
        let mut previous = facade_dust_size(max, 0.0);
        assert!(previous < max);
        for i in 1..=15 {
            let size = facade_dust_size(max, i as f32 / 15.0);
            assert!(size >= previous && size <= max);
            previous = size;
        }
        assert_eq!(previous, max);

        let eva = Vec3::new(3.0, 0.0, 5.0);
        assert!(cam.dust_covers_fighter(Vec3::new(3.0, 2.0, 7.0), 0.8, eva));
        assert!(!cam.dust_covers_fighter(Vec3::new(3.0, 2.0, 0.5), 0.8, eva));
        assert!(!cam.dust_covers_fighter(Vec3::new(9.0, 2.0, 7.0), 0.8, eva));
    }

    #[test]
    fn windup_cue_outlasts_a_short_telegraph() {
        let splinter = 0.12f32;
        let life = splinter.max(WINDUP_MIN_SECS) + 0.28;
        assert!(life > splinter + 0.4);
        let mass = 0.45f32;
        assert!(mass.max(WINDUP_MIN_SECS) + 0.28 >= WINDUP_MIN_SECS);
    }
}
