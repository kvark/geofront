//! Procedural units on screen: one Blade object per rigid part, moved every
//! frame from the procgen pose (see src/procgen/units.rs). Replaces the
//! skinned Quaternius GLBs, so Eva mechs and Angels share the toon ramp,
//! baked ink hulls and the team tint with the skyline.

use std::cell::RefCell;
use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};

use super::skyline::{geometry, ModelHandle};
use crate::procgen::units::{self as pu, Anim, UnitKind};
use crate::units::{AlienKind, Mech, Team};

struct Cached {
    parents: Vec<Option<usize>>,
    offsets: Vec<Vec3>,
    rests: Vec<Quat>,
    models: Vec<ModelHandle>,
}

thread_local! {
    // GPU models outlive the Arena (view switches respawn it).
    static CACHE: RefCell<HashMap<UnitKind, std::rc::Rc<Cached>>> = RefCell::new(HashMap::new());
}

pub fn kind_for(mech: &Mech) -> UnitKind {
    match mech.alien {
        Some(AlienKind::Mass) => UnitKind::Mass,
        Some(AlienKind::Splinter) => UnitKind::Splinter,
        None => match (mech.team, mech.id % 2) {
            (Team::Player, 0) => UnitKind::Coil,
            (Team::Player, _) => UnitKind::Bastion,
            (Team::Enemy, 0) => UnitKind::Mass,
            (Team::Enemy, _) => UnitKind::Splinter,
        },
    }
}

fn cached(engine: &mut blade_engine::Engine, kind: UnitKind) -> std::rc::Rc<Cached> {
    CACHE.with(|c| {
        c.borrow_mut()
            .entry(kind)
            .or_insert_with(|| {
                let rig = pu::build(kind);
                log::info!("Unit {}: {} parts, {} triangles", kind.name(), rig.parts.len(), rig.triangle_count());
                let models = rig
                    .parts
                    .iter()
                    .map(|p| {
                        let geoms = p.set.layers().map(|(l, m)| geometry(l.name(), l.spec(kind), m)).collect();
                        engine.create_model(&format!("{}-{}", kind.name(), p.name), geoms)
                    })
                    .collect();
                std::rc::Rc::new(Cached {
                    parents: rig.parts.iter().map(|p| p.parent).collect(),
                    offsets: rig.parts.iter().map(|p| p.offset).collect(),
                    rests: rig.parts.iter().map(|p| p.rest).collect(),
                    models,
                })
            })
            .clone()
    })
}

fn transform(m: Mat4) -> blade_engine::Transform {
    let (_, q, t) = m.to_scale_rotation_translation();
    blade_engine::Transform {
        position: t.into(),
        orientation: mint::Quaternion { s: q.w, v: [q.x, q.y, q.z].into() },
    }
}

pub struct UnitRig {
    kind: UnitKind,
    handles: Vec<blade_engine::ObjectHandle>,
    shape: std::rc::Rc<Cached>,
}

impl UnitRig {
    pub fn spawn(engine: &mut blade_engine::Engine, kind: UnitKind, name: &str, pos: Vec3, yaw: f32) -> Self {
        let shape = cached(engine, kind);
        let handles = shape
            .models
            .iter()
            .map(|&model| engine.add_object_with_model(name, model, transform(Mat4::from_translation(pos)), blade_engine::DynamicInput::SetPosition))
            .collect();
        let mut rig = Self { kind, handles, shape };
        rig.update(engine, pos, yaw, &Anim::default());
        rig
    }

    /// Pose the parts: world = root * (offset * rest * anim) down the chain.
    pub fn update(&mut self, engine: &mut blade_engine::Engine, pos: Vec3, yaw: f32, anim: &Anim) {
        let pose = pu::pose(self.kind, anim);
        let root = Mat4::from_translation(pos) * Mat4::from_quat(Quat::from_rotation_y(yaw));
        let mut world: Vec<Mat4> = Vec::with_capacity(self.handles.len());
        for i in 0..self.handles.len() {
            let local = Mat4::from_translation(self.shape.offsets[i]) * Mat4::from_quat(self.shape.rests[i] * pose.rots[i]);
            let m = match self.shape.parents[i] {
                Some(p) => world[p] * local,
                None => root * Mat4::from_translation(Vec3::Y * pose.dy) * Mat4::from_quat(Quat::from_rotation_x(pose.pitch)) * local,
            };
            world.push(m);
            engine.teleport_object(self.handles[i], transform(m));
        }
    }

    pub fn tint(&self, engine: &mut blade_engine::Engine, tint: [f32; 4]) {
        for &h in &self.handles {
            engine.set_color_tint(h, tint);
        }
    }

    pub fn remove(&self, engine: &mut blade_engine::Engine) {
        for &h in &self.handles {
            engine.remove_object(h);
        }
    }
}
