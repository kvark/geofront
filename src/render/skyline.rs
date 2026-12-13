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
