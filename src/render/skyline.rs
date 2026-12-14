//! Tokyo-3 skyline: turns the procgen city into Blade procedural models
//! (no Kenney buildings) and animates the pop-up towers.
//!
//! Blade's procedural-model API has no mirrored visual for the inverted-hull
//! ink, so the hull is its own geometry whose vertices carry
//! bitangent_sign = HULL_FLAG; raster.wgsl reads that flag instead of the
//! mirrored model matrix.

use std::cell::RefCell;

use glam::{Quat, Vec2, Vec3};
use log::info;

use crate::procgen::skyline::{self as pg, LayerSet, MatSpec, PopupSpec};
use crate::procgen::Mesh;

/// Vertex marker for ink-hull geometry (real bitangent signs are +-1); the
/// shadow pass reads it per vertex.
const HULL_FLAG: f32 = 2.0;
/// Hull draws are flagged for the colour pass by an impossible metalness.
const HULL_METALNESS: f32 = 8.0;

pub(super) type ModelHandle = blade_asset::Handle<blade_render::Model>;

struct Models {
    city: ModelHandle,
    popups: Vec<ModelHandle>,
}

thread_local! {
    // Models live as long as the engine; view switches respawn the Arena,
    // so cache the GPU buffers instead of rebuilding them each time.
    static MODELS: RefCell<Option<(pg::Skyline, Models)>> = const { RefCell::new(None) };
}

fn pack_snorm(v: Vec3) -> u32 {
    let q = |f: f32| ((f.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8) as u32;
    q(v.x) | (q(v.y) << 8) | (q(v.z) << 16)
}

fn tangent_for(n: Vec3) -> Vec3 {
    let helper = if n.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    n.cross(helper).normalize_or_zero()
}

/// One Blade geometry for a layer mesh (shared with render::units).
pub(super) fn geometry(name: &str, spec: MatSpec, mesh: &Mesh) -> blade_render::ProceduralGeometry {
    let (vertices, indices) = convert(mesh);
    blade_render::ProceduralGeometry {
        name: name.to_string(),
        vertices,
        indices,
        base_color_factor: spec.color,
        metalness: if mesh.hull { HULL_METALNESS } else { spec.metalness },
        roughness: spec.roughness,
        emissive_factor: spec.emissive,
    }
}

/// One Blade geometry per non-empty layer.
fn geometries(set: &LayerSet) -> Vec<blade_render::ProceduralGeometry> {
    set.layers().map(|(layer, mesh)| geometry(layer.name(), layer.spec(), mesh)).collect()
}

fn convert(mesh: &Mesh) -> (Vec<blade_render::Vertex>, Vec<u32>) {
    let verts = mesh
        .verts
        .iter()
        .map(|v| blade_render::Vertex {
            position: v.pos.to_array(),
            bitangent_sign: if mesh.hull { HULL_FLAG } else { 1.0 },
            tex_coords: [v.surf.uv_tag(), v.seed],
            normal: pack_snorm(v.normal),
            tangent: pack_snorm(tangent_for(v.normal)),
        })
        .collect();
    (verts, mesh.indices.clone())
}

struct Popup {
    spec: PopupSpec,
    handle: blade_engine::ObjectHandle,
}

pub struct Skyline {
    handles: Vec<blade_engine::ObjectHandle>,
    popups: Vec<Popup>,
    t: f32,
}

fn transform(pos: Vec3) -> blade_engine::Transform {
    let q = Quat::IDENTITY;
    blade_engine::Transform {
        position: pos.into(),
        orientation: mint::Quaternion { s: q.w, v: [q.x, q.y, q.z].into() },
    }
}

thread_local! {
    static CAVERN: RefCell<Option<ModelHandle>> = const { RefCell::new(None) };
}

/// The Geofront cavern shell (ceiling lamps, hanging towers, rock wall, floor).
pub fn spawn_cavern(engine: &mut blade_engine::Engine) -> blade_engine::ObjectHandle {
    let model = CAVERN.with(|c| {
        *c.borrow_mut().get_or_insert_with(|| {
            let set = pg::cavern();
            info!("Cavern: {} triangles", set.triangle_count());
            engine.create_model("geofront-cavern", geometries(&set))
        })
    });
    engine.add_object_with_model("geofront-cavern", model, transform(Vec3::ZERO), blade_engine::DynamicInput::Empty)
}

/// Coarse height map of the city (1 m cells, max solid height per cell),
/// built once from the city triangles. Sight tests march it instead of
/// ray-casting every triangle, so a vantage search costs milliseconds.
struct HeightMap {
    half: f32,
    n: usize,
    h: Vec<f32>,
    /// 'h' eroded by a metre (min over the cell and its four neighbours),
    /// precomputed so sight tests are one lookup per step.
    er: Vec<f32>,
}

const HM_HALF: f32 = 300.0;

impl HeightMap {
    fn build() -> Option<Self> {
        #[cfg(not(target_arch = "wasm32"))]
        let t0 = std::time::Instant::now();
        let built = Self::build_inner();
        #[cfg(not(target_arch = "wasm32"))]
        if built.is_some() {
            info!("height map built in {:?}", t0.elapsed());
        }
        built
    }

    fn build_inner() -> Option<Self> {
        MODELS.with(|cell| {
            let cache = cell.borrow();
            let (sky, _) = cache.as_ref()?;
            let n = (HM_HALF * 2.0) as usize;
            let mut h = vec![0.0f32; n * n];
            for (_, mesh) in sky.city.layers() {
                if mesh.hull {
                    continue;
                }
                for t in mesh.indices.chunks_exact(3) {
                    let p = [mesh.verts[t[0] as usize].pos, mesh.verts[t[1] as usize].pos, mesh.verts[t[2] as usize].pos];
                    let lo = p[0].min(p[1]).min(p[2]);
                    let hi = p[0].max(p[1]).max(p[2]);
                    // Skip flat sheets and long thin things (ground, wires):
                    // walls under every roof already carry the height.
                    if hi.y - lo.y < 0.5 || hi.x - lo.x > 40.0 || hi.z - lo.z > 40.0 {
                        continue;
                    }
                    let x0 = ((lo.x + HM_HALF).floor().max(0.0)) as usize;
                    let x1 = ((hi.x + HM_HALF).floor().max(0.0) as usize).min(n - 1);
                    let z0 = ((lo.z + HM_HALF).floor().max(0.0)) as usize;
                    let z1 = ((hi.z + HM_HALF).floor().max(0.0) as usize).min(n - 1);
                    for z in z0..=z1 {
                        for x in x0..=x1 {
                            let c = &mut h[z * n + x];
                            *c = c.max(hi.y);
                        }
                    }
                }
            }
            // Pop-up towers rise and fall, so count each at full height.
            for spec in &sky.popups {
                let Some(set) = sky.popup_models.get(spec.variant) else { continue };
                let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                for (_, mesh) in set.layers().filter(|(_, m)| !m.hull) {
                    for v in &mesh.verts {
                        lo = lo.min(v.pos);
                        hi = hi.max(v.pos);
                    }
                }
                if lo.x > hi.x {
                    continue;
                }
                let top = spec.pos.y + hi.y;
                let x0 = ((spec.pos.x + lo.x + HM_HALF).floor().max(0.0)) as usize;
                let x1 = ((spec.pos.x + hi.x + HM_HALF).floor().max(0.0) as usize).min(n - 1);
                let z0 = ((spec.pos.z + lo.z + HM_HALF).floor().max(0.0)) as usize;
                let z1 = ((spec.pos.z + hi.z + HM_HALF).floor().max(0.0) as usize).min(n - 1);
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        let c = &mut h[z * n + x];
                        *c = c.max(top);
                    }
                }
            }
            let mut er = h.clone();
            for z in 1..n - 1 {
                for x in 1..n - 1 {
                    let i = z * n + x;
                    er[i] = h[i].min(h[i - 1]).min(h[i + 1]).min(h[i - n]).min(h[i + n]);
                }
            }
            Some(Self { half: HM_HALF, n, h, er })
        })
    }

    /// Lowest height within a metre: drops slivers, pylons and the 1 m
    /// rounding of cell footprints, keeps real tower walls.
    fn eroded(&self, x: f32, z: f32) -> f32 {
        let (fx, fz) = (x + self.half, z + self.half);
        if fx < 0.0 || fz < 0.0 || fx >= self.n as f32 || fz >= self.n as f32 {
            return 0.0;
        }
        self.er[fz as usize * self.n + fx as usize]
    }

    fn at(&self, x: f32, z: f32) -> f32 {
        let (fx, fz) = (x + self.half, z + self.half);
        if fx < 0.0 || fz < 0.0 || fx >= self.n as f32 || fz >= self.n as f32 {
            return 0.0;
        }
        self.h[fz as usize * self.n + fx as usize]
    }
}

thread_local! {
    static HEIGHTS: RefCell<Option<HeightMap>> = const { RefCell::new(None) };
}

fn with_heights<R>(f: impl FnOnce(&HeightMap) -> R) -> Option<R> {
    HEIGHTS.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = HeightMap::build();
        }
        c.as_ref().map(f)
    })
}

impl HeightMap {
    fn inside(&self, p: Vec3) -> bool {
        if self.at(p.x, p.z) >= p.y {
            return true;
        }
        (0..8).any(|i| {
            let a = std::f32::consts::TAU * i as f32 / 8.0;
            self.at(p.x + a.cos() * 6.0, p.z + a.sin() * 6.0) >= p.y
        })
    }

    fn sight_clear(&self, eye: Vec3, target: Vec3) -> bool {
        let d = target - eye;
        let len = d.length();
        let steps = (len / 1.5) as usize;
        // Stop short of the target so the cross's own street (and the
        // towers lining it) never count against the view.
        (1..steps).all(|i| {
            let p = eye + d * (i as f32 / steps as f32);
            p.y > self.eroded(p.x, p.z) || (target - p).length() < 4.0
        })
    }
}

/// Eye heights and distances the vantage search tries, and its directions.
const EYE_HEIGHTS: [f32; 12] = [14.0, 17.0, 20.0, 24.0, 28.0, 32.0, 38.0, 44.0, 50.0, 56.0, 62.0, 70.0];
const EYE_DISTS: [f32; 12] = [60.0, 75.0, 90.0, 110.0, 130.0, 150.0, 170.0, 190.0, 210.0, 230.0, 250.0, 270.0];
const EYE_DIRS: usize = 48;
const TOP_K: usize = 24;
const PER_TIER: usize = EYE_HEIGHTS.len() * EYE_DISTS.len() * EYE_DIRS;
/// Pitch limit (tan 15 deg) and the sight-line clearance needed (of 15). The
/// second pass relaxes the clearance, never the pitch.
const TIERS: [(f32, usize); 2] = [(0.26, 13), (0.26, 10)];

/// Height of the cross's visual centre above its base, and the pillar height
/// the shot frames (see render/fx.rs PILLAR_H).
const CROSS_MID: f32 = 12.0;
pub const CROSS_FRAME_H: f32 = 22.0;

/// A vantage search that can run a slice at a time: the render loop warms it
/// up for each living Angel, so the kill's cut finds the answer cached.
struct Search {
    c: Vec3,
    prefer: Vec3,
    i: usize,
    /// The best few vantages, apart from each other, best first.
    top: Vec<(f32, Vec3)>,
    tried: usize,
    spent_ms: f32,
    worst_ms: f32,
}

impl Search {
    fn new(c: Vec3, prefer: Vec3) -> Self {
        Self { c, prefer: prefer.normalize_or_zero(), i: 0, top: Vec::new(), tried: 0, spent_ms: 0.0, worst_ms: 0.0 }
    }

    /// Examine up to 'n' candidates; true when the search is over.
    fn step(&mut self, m: &HeightMap, n: usize, budget_ms: f32) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let t0 = std::time::Instant::now();
        let mut done = false;
        for _ in 0..n {
            #[cfg(not(target_arch = "wasm32"))]
            if t0.elapsed().as_secs_f32() * 1000.0 > budget_ms {
                break;
            }
            #[cfg(target_arch = "wasm32")]
            let _ = budget_ms;
            if self.i >= PER_TIER * TIERS.len() || (self.i > 0 && self.i % PER_TIER == 0 && !self.top.is_empty()) {
                done = true;
                break;
            }
            let (tier, j) = (self.i / PER_TIER, self.i % PER_TIER);
            self.i += 1;
            let h = EYE_HEIGHTS[j / (EYE_DIRS * EYE_DISTS.len())];
            let dist = EYE_DISTS[(j / EYE_DIRS) % EYE_DISTS.len()];
            let a = std::f32::consts::TAU * (j % EYE_DIRS) as f32 / EYE_DIRS as f32;
            self.eval(m, TIERS[tier], h, dist, Vec3::new(a.cos(), 0.0, a.sin()));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            self.spent_ms += ms;
            self.worst_ms = self.worst_ms.max(ms);
        }
        done
    }

    fn eval(&mut self, m: &HeightMap, (limit, need): (f32, usize), h: f32, dist: f32, d: Vec3) {
        let c = self.c;
        let mid = c + Vec3::Y * CROSS_MID;
        let eye = Vec3::new(c.x + d.x * dist, h, c.z + d.z * dist);
        if (h - mid.y) / dist > limit {
            return;
        }
        let len = (eye - mid).length();
        let fov = 2.0 * (CROSS_FRAME_H / len).atan();
        if !(0.14..=0.7).contains(&fov) || m.inside(eye) {
            return;
        }
        // Centre lines first (cheap), then the fan across the view.
        if ![12.0f32, 2.0, 24.0].iter().all(|y| m.sight_clear(eye, c + Vec3::Y * *y)) {
            return;
        }
        self.tried += 1;
        let side = Vec3::new(c.x - eye.x, 0.0, c.z - eye.z).normalize_or_zero().cross(Vec3::Y);
        let (mut clear, mut base) = (0, 0);
        for lat in [-6.0f32, -3.0, 0.0, 3.0, 6.0] {
            for y in [2.0f32, 12.0, 24.0] {
                if m.sight_clear(eye, c + side * lat + Vec3::Y * y) {
                    clear += 1;
                    if y < 3.0 {
                        base += 1;
                    }
                }
            }
        }
        if clear < need {
            return;
        }
        // How far above the rooftops the lens looks across the first three
        // quarters of the way, to the cross's top and to either side of it.
        let (mut blocked, mut total) = (0usize, 0usize);
        for lat in [-36.0f32, -24.0, -12.0, 0.0, 12.0, 24.0, 36.0] {
            let to = c + side * lat + Vec3::Y * 10.0;
            let n = ((to - eye).length() / 2.0) as usize;
            for i in 1..(n * 3 / 4).max(2) {
                let q = eye + (to - eye) * (i as f32 / n as f32);
                total += 1;
                if q.y - m.eroded(q.x, q.z) < 3.0 {
                    blocked += 1;
                }
            }
        }
        let margin = blocked as f32 / total.max(1) as f32;
        // Foreground crowding: rays across the whole frame (the lens is fitted
        // to the cross, aspect about 1), counting those that strike a tower
        // within the nearer half of the way. Towers hugging either side of
        // the cross show up here; the cross's own street does not.
        let fwd = (mid - eye).normalize_or_zero();
        let right = fwd.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(fwd);
        let half = (fov * 0.5).tan();
        let (mut near, mut rays) = (0usize, 0usize);
        for iu in -4..=4 {
            for iv in -3..=3 {
                let dir = (fwd + right * (iu as f32 / 4.0 * half * 1.05) + up * (iv as f32 / 3.0 * half)).normalize_or_zero();
                rays += 1;
                let mut t = 2.0;
                while t < len * 0.55 {
                    let q = eye + dir * t;
                    if q.y < m.eroded(q.x, q.z) {
                        near += 1;
                        break;
                    }
                    t += 2.0;
                }
            }
        }
        let crowd = near as f32 / rays as f32;
        // Sky behind the cross: the sight line through its upper arm, carried
        // on past it, clears the far towers.
        let dir = (c + Vec3::Y * 20.0 - eye).normalize_or_zero();
        let t0 = (c + Vec3::Y * 20.0 - eye).length();
        let mut sky = 0;
        for i in 0..60 {
            let q = eye + dir * (t0 + 6.0 + i as f32 * 4.0);
            if q.y > m.eroded(q.x, q.z) + 1.0 && q.y > 0.0 {
                sky += 1;
            }
        }
        let sky = sky as f32 / 60.0;
        let score = clear as f32 * 4.0 + base as f32 * 10.0 - margin * 150.0 - crowd * 260.0 + sky * 60.0 + d.dot(self.prefer) * 6.0 - (len - 120.0).abs() * 0.04;
        // Keep the best few, one per neighbourhood.
        if let Some(near) = self.top.iter().position(|(_, e)| (*e - eye).length() < 15.0) {
            if self.top[near].0 >= score {
                return;
            }
            self.top.remove(near);
        }
        let at = self.top.iter().position(|(s, _)| *s < score).unwrap_or(self.top.len());
        self.top.insert(at, (score, eye));
        self.top.truncate(TOP_K);
    }
}

type Candidates = Vec<(f32, Vec3)>;

thread_local! {
    /// Finished searches: cross position -> its best vantages (empty: none clear).
    static ESTABLISH: RefCell<Vec<(Vec3, Candidates)>> = const { RefCell::new(Vec::new()) };
    static SEARCH: RefCell<Option<Search>> = const { RefCell::new(None) };
    /// The vantage chosen for a cross with its Evas where they stood.
    static PICKS: RefCell<Vec<(Vec3, Vec3, Option<Vec3>)>> = const { RefCell::new(Vec::new()) };
}

fn cached(c: Vec3) -> Option<Candidates> {
    ESTABLISH.with(|e| e.borrow().iter().find(|(k, _)| (*k - c).length() < 1.5).map(|(_, v)| v.clone()))
}

fn finish(s: Search) -> Candidates {
    info!(
        "establishing_eye: cross {:?}: {} candidates scored, {} kept; search {:.1} ms total, longest slice {:.1} ms",
        s.c,
        s.tried,
        s.top.len(),
        s.spent_ms,
        s.worst_ms
    );
    ESTABLISH.with(|e| {
        let mut e = e.borrow_mut();
        if e.len() >= 8 {
            e.remove(0);
        }
        e.push((s.c, s.top.clone()));
    });
    s.top
}

/// Warm the vantage for a cross that may come at 'c' (a living Angel): a
/// small slice of the search per call, nothing once it is cached.
pub fn prewarm(c: Vec3, prefer: Vec3) {
    if cached(c).is_some() {
        return;
    }
    let done = with_heights(|m| {
        SEARCH.with(|s| {
            let mut s = s.borrow_mut();
            let search = s.get_or_insert_with(|| Search::new(c, prefer));
            if search.step(m, if cfg!(target_arch = "wasm32") { 40 } else { 100_000 }, 1.5) {
                s.take()
            } else {
                None
            }
        })
    })
    .flatten();
    if let Some(search) = done {
        finish(search);
    }
}

/// A far vantage for the kill's establishing shot of the cross at 'c': a
/// lens at a pitch of 15 degrees or less, outside the street, not inside or
/// beside a tower, with clear sight lines to the cross and its base, little
/// foreground crowding and, when the city allows, sky behind it. The search
/// ('prewarm' does it a slice per frame while the Angel lives) keeps the best
/// few; the pick among them also wants the Evas ('units', the Evas' ground
/// positions) in sight, for scale and story. Chosen once per cross.
pub fn establishing_eye(c: Vec3, prefer: Vec3, units: &[Vec3]) -> Option<Vec3> {
    let ukey = units.iter().fold(Vec3::ZERO, |a, u| a + (*u * 2.0).round());
    if let Some(p) = PICKS.with(|p| p.borrow().iter().find(|(k, u, _)| (*k - c).length() < 1.5 && *u == ukey).map(|(_, _, e)| *e)) {
        return p;
    }
    let list = cached(c).unwrap_or_else(|| {
        let pending = SEARCH.with(|s| s.borrow_mut().take_if(|s| (s.c - c).length() < 1.5));
        let mut search = pending.unwrap_or_else(|| Search::new(c, prefer));
        let _ = with_heights(|m| while !search.step(m, usize::MAX, f32::MAX) {});
        finish(search)
    });
    let pick = with_heights(|m| {
        list.iter()
            .map(|&(score, eye)| {
                let seen: f32 = units
                    .iter()
                    .map(|u| {
                        let low = m.sight_clear(eye, *u + Vec3::Y * 2.5);
                        let high = m.sight_clear(eye, *u + Vec3::Y * 6.0);
                        (low as u8 + high as u8) as f32 * 0.5
                    })
                    .sum();
                (score + seen * 70.0, eye, seen)
            })
            .inspect(|(s, e, seen)| log::debug!("  candidate {e:?} score {s:.0} evas seen {seen}"))
            .max_by(|a, b| a.0.total_cmp(&b.0))
    })
    .flatten();
    let eye = pick.map(|(_, e, _)| e);
    let pitch = eye.map(|e| ((e.y - c.y - CROSS_MID) / Vec2::new(e.x - c.x, e.z - c.z).length()).atan().to_degrees());
    info!("establishing_eye: cross {c:?} with Evas {units:?} -> {eye:?}, pitch {pitch:?} deg");
    PICKS.with(|p| {
        let mut p = p.borrow_mut();
        if p.len() >= 16 {
            p.remove(0);
        }
        p.push((c, ukey, eye));
    });
    eye
}

impl Skyline {
    pub fn spawn(engine: &mut blade_engine::Engine) -> Self {
        let sky = Self::spawn_models(engine);
        // Height map for the kill shot's vantage search, built now (mission
        // load) so the first kill doesn't pay for it.
        let _ = with_heights(|_| ());
        sky
    }

    fn spawn_models(engine: &mut blade_engine::Engine) -> Self {
        MODELS.with(|cell| {
            let mut cache = cell.borrow_mut();
            if cache.is_none() {
                let sky = pg::build();
                info!(
                    "Skyline: {} city triangles, {} pop-up towers",
                    sky.city.triangle_count(),
                    sky.popups.len()
                );
                let city = engine.create_model("tokyo3-city", geometries(&sky.city));
                let popups = sky
                    .popup_models
                    .iter()
                    .enumerate()
                    .map(|(i, set)| engine.create_model(&format!("tokyo3-popup-{i}"), geometries(set)))
                    .collect();
                *cache = Some((sky, Models { city, popups }));
            }
            let (sky, models) = cache.as_ref().expect("skyline models");
            let mut handles = Vec::new();
            handles.push(engine.add_object_with_model(
                "tokyo3-city",
                models.city,
                transform(Vec3::ZERO),
                blade_engine::DynamicInput::Empty,
            ));
            let mut popups = Vec::new();
            for spec in &sky.popups {
                let pos = Vec3::new(spec.pos.x, spec.base_y(spec.extension(0.0)), spec.pos.z);
                let handle = engine.add_object_with_model(
                    "tokyo3-popup",
                    models.popups[spec.variant],
                    transform(pos),
                    blade_engine::DynamicInput::SetPosition,
                );
                popups.push(Popup { spec: *spec, handle });
            }
            Self { handles, popups, t: 0.0 }
        })
    }

    /// Aircraft beacon caps (tall ones), one point per lamp, for the blink FX.
    pub fn beacon_points(min_y: f32, max: usize) -> Vec<Vec3> {
        MODELS.with(|cell| {
            let cache = cell.borrow();
            let Some((sky, _)) = cache.as_ref() else { return Vec::new() };
            let mesh = sky.city.get(pg::Layer::Beacon);
            let mut pts: Vec<(Vec3, f32)> = Vec::new();
            for v in mesh.verts.iter().filter(|v| v.pos.y >= min_y) {
                match pts.iter_mut().find(|(c, n)| (*c / *n - v.pos).length() < 0.9) {
                    Some((c, n)) => {
                        *c += v.pos;
                        *n += 1.0;
                    }
                    None => pts.push((v.pos, 1.0)),
                }
            }
            let mut out: Vec<Vec3> = pts.into_iter().map(|(c, n)| c / n + Vec3::Y * 0.25).collect();
            out.sort_by(|a, b| b.y.partial_cmp(&a.y).unwrap_or(std::cmp::Ordering::Equal));
            out.truncate(max);
            out
        })
    }

    /// Slide each pop-up tower along its shaft. Cheap: one teleport per tower.
    pub fn tick(&mut self, engine: &mut blade_engine::Engine, dt: f32) {
        self.t += dt;
        for p in &self.popups {
            let e = p.spec.extension(self.t);
            let pos = Vec3::new(p.spec.pos.x, p.spec.base_y(e), p.spec.pos.z);
            engine.teleport_object(p.handle, transform(pos));
        }
    }

    pub fn clear(&mut self, engine: &mut blade_engine::Engine) {
        for h in self.handles.drain(..) {
            engine.remove_object(h);
        }
        for p in self.popups.drain(..) {
            engine.remove_object(p.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procgen::Surf;

    #[test]
    fn grid_scale_matches_render_cell() {
        assert_eq!(pg::CELL, super::super::CELL);
    }

    #[test]
    fn snorm_packs_axes() {
        assert_eq!(pack_snorm(Vec3::X) & 0xff, 127);
        assert_eq!((pack_snorm(Vec3::Y) >> 8) & 0xff, 127);
        assert_eq!((pack_snorm(-Vec3::Z) >> 16) & 0xff, 0x81);
    }

    #[test]
    fn hull_vertices_carry_the_flag_and_plain_class() {
        let mut m = Mesh::default();
        m.cuboid(Vec3::ZERO, Vec3::ONE, Surf::Concrete, 0.3);
        let (plain, _) = convert(&m);
        assert!(plain.iter().all(|v| v.bitangent_sign == 1.0 && v.tex_coords[0] == Surf::Concrete.uv_tag()));
        let (hull, _) = convert(&m.to_hull());
        assert!(hull.iter().all(|v| v.bitangent_sign == HULL_FLAG && v.tex_coords[0] == Surf::Plain.uv_tag()));
    }
}
