//! Tokyo-3 skyline: turns the procgen city into Blade procedural models
//! (no Kenney buildings) and animates the pop-up towers.
//!
//! Blade's procedural-model API has no mirrored visual for the inverted-hull
//! ink, so the hull is its own geometry whose vertices carry
//! bitangent_sign = HULL_FLAG; raster.wgsl reads that flag instead of the
//! mirrored model matrix.

use std::cell::RefCell;

use glam::{Quat, Vec3};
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

/// Möller-Trumbore: distance along 'dir' to the triangle, if it is hit.
fn ray_tri(o: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let t0 = o - a;
    let u = t0.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = t0.cross(e1);
    let v = dir.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 1e-4).then_some(t)
}

/// Ray hits against the city's solid triangles: 'f' sees (distance) for each.
fn city_hits(o: Vec3, dir: Vec3, mut f: impl FnMut(f32)) {
    MODELS.with(|cell| {
        let cache = cell.borrow();
        let Some((sky, _)) = cache.as_ref() else {
            return;
        };
        for (_, mesh) in sky.city.layers() {
            if mesh.hull {
                continue;
            }
            for t in mesh.indices.chunks_exact(3) {
                let (a, b, c) = (mesh.verts[t[0] as usize].pos, mesh.verts[t[1] as usize].pos, mesh.verts[t[2] as usize].pos);
                if let Some(d) = ray_tri(o, dir, a, b, c) {
                    f(d);
                }
            }
        }
    });
}

/// Coarse height map of the city (1 m cells, max solid height per cell),
/// built once from the city triangles. Sight tests march it instead of
/// ray-casting every triangle, so a vantage search costs milliseconds.
struct HeightMap {
    half: f32,
    n: usize,
    h: Vec<f32>,
}

const HM_HALF: f32 = 300.0;

impl HeightMap {
    fn build() -> Option<Self> {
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
            Some(Self { half: HM_HALF, n, h })
        })
    }

    /// Lowest height within a metre: drops slivers, pylons and the 1 m
    /// rounding of cell footprints, keeps real tower walls.
    fn eroded(&self, x: f32, z: f32) -> f32 {
        [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)]
            .iter()
            .map(|(dx, dz)| self.at(x + dx, z + dz))
            .fold(f32::MAX, f32::min)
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

/// The eye is inside a building, or has a wall within a few metres (a lens
/// that near a facade shows only windows).
pub fn inside_city(p: Vec3) -> bool {
    with_heights(|m| {
        if m.at(p.x, p.z) >= p.y {
            return true;
        }
        (0..8).any(|i| {
            let a = std::f32::consts::TAU * i as f32 / 8.0;
            m.at(p.x + a.cos() * 6.0, p.z + a.sin() * 6.0) >= p.y
        })
    })
    .unwrap_or(false)
}

/// Nothing solid between 'eye' and 'target'.
pub fn sight_clear(eye: Vec3, target: Vec3) -> bool {
    with_heights(|m| {
        let d = target - eye;
        let len = d.length();
        let steps = (len / 0.75) as usize;
        // Stop short of the target so the cross's own street (and the
        // towers lining it) never count against the view.
        (1..steps).all(|i| {
            let t = i as f32 / steps as f32;
            let p = eye + d * t;
            p.y > m.eroded(p.x, p.z) || (target - p).length() < 4.0
        })
    })
    .unwrap_or(true)
}

thread_local! {
    static ESTABLISH: std::cell::Cell<Option<([u32; 3], Option<Vec3>)>> = const { std::cell::Cell::new(None) };
}

/// A high, far vantage for the kill's establishing shot of the cross at 'c':
/// above the rooftops, outside the street, not inside any building, with a
/// clear line of sight to the base, middle and top of the cross. Directions
/// nearest 'prefer' (the street's axis) are tried first. Cached per cross.
pub fn establishing_eye(c: Vec3, prefer: Vec3, dist: f32, height: f32) -> Option<Vec3> {
    let key = [c.x.to_bits(), c.z.to_bits(), dist.to_bits()];
    if let Some((k, v)) = ESTABLISH.with(|e| e.get()) {
        if k == key {
            return v;
        }
    }
    let mut dirs: Vec<Vec3> = (0..36)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 36.0;
            Vec3::new(a.cos(), 0.0, a.sin())
        })
        .collect();
    let p = prefer.normalize_or_zero();
    dirs.sort_by(|a, b| b.dot(p).partial_cmp(&a.dot(p)).unwrap_or(std::cmp::Ordering::Equal));
    #[cfg(not(target_arch = "wasm32"))]
    let t0 = std::time::Instant::now();
    let mut found: Option<Vec3> = None;
    let mut best = 0;
    let (mut n_in, mut n_sight) = (0, 0);
    // A fan of sight lines (three heights, five offsets across the view), so a
    // thin slit between two towers does not count as a view.
    let fan = |eye: Vec3| -> usize {
        let to = Vec3::new(c.x - eye.x, 0.0, c.z - eye.z).normalize_or_zero();
        let side = to.cross(Vec3::Y);
        let mut n = 0;
        for lat in [-6.0f32, -3.0, 0.0, 3.0, 6.0] {
            for y in [2.0f32, 12.0, 24.0] {
                if sight_clear(eye, c + side * lat + Vec3::Y * y) {
                    n += 1;
                }
            }
        }
        n
    };
    // Flattest pitch first (about 17 deg); steeper only when towers force it.
    'ladder: for limit in [0.31f32, 0.37, 0.45] {
    'search: for scale in [1.0f32, 0.9, 0.8] {
        for hh in [0.0f32, 8.0] {
            for d in &dirs {
                let eye = Vec3::new(c.x, height + hh, c.z) + *d * dist * scale;
                // Keep the pitch near 15 deg (17 at most) from eye to the cross's middle.
                let flat = glam::Vec2::new(eye.x - c.x, eye.z - c.z).length().max(1.0);
                if (eye.y - (c.y + 11.0)) / flat > limit {
                    continue;
                }
                if inside_city(eye) {
                    n_in += 1;
                    continue;
                }
                if ![1.0f32, 12.0, 25.0].iter().all(|y| sight_clear(eye, c + Vec3::Y * *y)) {
                    n_sight += 1;
                    continue;
                }
                let score = fan(eye);
                if score > best {
                    best = score;
                    found = Some(eye);
                }
                if best >= 15 {
                    break 'search;
                }
            }
        }
    }
    if best >= 12 {
        break 'ladder;
    }
    }
    #[cfg(not(target_arch = "wasm32"))]
    info!("establishing_eye search took {:?}", t0.elapsed());
    info!("establishing_eye tried: {n_in} inside/crowded, {n_sight} blocked, best fan {best}/15");
    info!("establishing_eye: cross {c:?} -> {found:?}");
    ESTABLISH.with(|e| e.set(Some((key, found))));
    found
}

impl Skyline {
    pub fn spawn(engine: &mut blade_engine::Engine) -> Self {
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
