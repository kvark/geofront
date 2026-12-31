//! Procedural units on screen: one Blade object per rigid part, moved every
//! frame from the procgen pose (see src/procgen/units.rs). Replaces the
//! skinned Quaternius GLBs, so Eva mechs and Angels share the toon ramp,
//! baked ink hulls and the team tint with the skyline.

use std::cell::RefCell;
use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};

use super::skyline::{geometry, ModelHandle};
use crate::procgen::units::{self as pu, Anim, UnitKind};
use crate::units::{AlienKind, LimbKind, Mech, Team};

struct Cached {
    parents: Vec<Option<usize>>,
    offsets: Vec<Vec3>,
    rests: Vec<Quat>,
    models: Vec<ModelHandle>,
    /// (part, local centre, radius) of the Angel core sphere.
    core: Option<(usize, Vec3, f32)>,
}

/// Limb order used by the damage visuals (matches LimbKind).
pub fn limb_index(l: LimbKind) -> usize {
    match l {
        LimbKind::Torso => 0,
        LimbKind::LeftArm => 1,
        LimbKind::RightArm => 2,
        LimbKind::LeftLeg => 3,
        LimbKind::RightLeg => 4,
    }
}

/// Part hidden when a limb is lost (the stub above it stays).
fn lost_part(kind: UnitKind, limb: usize) -> Option<usize> {
    match kind {
        UnitKind::Splinter => [None, Some(pu::S_WHIP_L), Some(pu::S_WHIP_R), None, None][limb],
        _ => [None, Some(pu::H_ARM_L + 1), Some(pu::H_ARM_R + 1), Some(pu::H_LEG_L + 1), Some(pu::H_LEG_R + 1)][limb],
    }
}

/// Part that recoils when a limb is struck, and how far it swings.
fn kick_part(kind: UnitKind, limb: usize) -> (usize, Quat) {
    match kind {
        UnitKind::Splinter => [
            (pu::S_HEAD, Quat::from_rotation_x(-0.45)),
            (pu::S_WHIP_L, Quat::from_rotation_z(0.8)),
            (pu::S_WHIP_R, Quat::from_rotation_z(-0.8)),
            (pu::S_LEG, Quat::from_rotation_z(-0.7)),
            (pu::S_LEG + 1, Quat::from_rotation_z(0.7)),
        ][limb],
        _ => [
            (pu::H_TORSO, Quat::from_rotation_x(-0.42)),
            (pu::H_ARM_L, Quat::from_rotation_x(-0.9) * Quat::from_rotation_z(0.5)),
            (pu::H_ARM_R, Quat::from_rotation_x(-0.9) * Quat::from_rotation_z(-0.5)),
            (pu::H_LEG_L, Quat::from_rotation_x(0.55)),
            (pu::H_LEG_R, Quat::from_rotation_x(0.55)),
        ][limb],
    }
}

thread_local! {
    // GPU models outlive the Arena (view switches respawn it).
    static CACHE: RefCell<HashMap<(UnitKind, u32), std::rc::Rc<Cached>>> = RefCell::new(HashMap::new());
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

fn cached(engine: &mut blade_engine::Engine, kind: UnitKind, scale: f32) -> std::rc::Rc<Cached> {
    CACHE.with(|c| {
        c.borrow_mut()
            .entry((kind, scale.to_bits()))
            .or_insert_with(|| {
                let rig = if (scale - 1.0).abs() < 1e-4 { pu::build(kind) } else { pu::build_scaled(kind, scale) };
                log::info!("Unit {}: {} parts, {} triangles", kind.name(), rig.parts.len(), rig.triangle_count());
                let models = rig
                    .parts
                    .iter()
                    .map(|p| {
                        let geoms = p.set.layers().map(|(l, m)| geometry(l.name(), l.spec(kind), m)).collect();
                        engine.create_model(&format!("{}-{}", kind.name(), p.name), geoms)
                    })
                    .collect();
                let core = rig.parts.iter().enumerate().find_map(|(i, p)| {
                    let m = p.set.get(pu::UL::Core);
                    if m.verts.is_empty() {
                        return None;
                    }
                    let c = m.verts.iter().map(|v| v.pos).sum::<Vec3>() / m.verts.len() as f32;
                    let r = m.verts.iter().map(|v| (v.pos - c).length()).fold(0.0, f32::max);
                    Some((i, c, r))
                });
                std::rc::Rc::new(Cached {
                    core,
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
    scale: f32,
    handles: Vec<blade_engine::ObjectHandle>,
    shape: std::rc::Rc<Cached>,
    world: Vec<Mat4>,
    /// Per-part scratch (extra recoil turn, hidden flag), kept between frames.
    extra: Vec<Quat>,
    hidden: Vec<bool>,
    /// Limbs at 0 HP (hidden past the stub), by limb_index.
    lost: [bool; 5],
    /// Struck-limb recoil envelope 0..1, by limb_index.
    kick: [f32; 5],
}

impl UnitRig {
    pub fn spawn(engine: &mut blade_engine::Engine, kind: UnitKind, name: &str, pos: Vec3, yaw: f32) -> Self {
        Self::spawn_scaled(engine, kind, name, pos, yaw, 1.0)
    }

    pub fn spawn_scaled(engine: &mut blade_engine::Engine, kind: UnitKind, name: &str, pos: Vec3, yaw: f32, scale: f32) -> Self {
        let shape = cached(engine, kind, scale);
        let handles = shape
            .models
            .iter()
            .map(|&model| engine.add_object_with_model(name, model, transform(Mat4::from_translation(pos)), blade_engine::DynamicInput::SetPosition))
            .collect();
        let mut rig = Self { kind, handles, shape, scale, world: Vec::new(), extra: Vec::new(), hidden: Vec::new(), lost: [false; 5], kick: [0.0; 5] };
        rig.update(engine, pos, yaw, &Anim::default());
        rig
    }

    /// Pose the parts: world = root * (offset * rest * anim) down the chain.
    pub fn update(&mut self, engine: &mut blade_engine::Engine, pos: Vec3, yaw: f32, anim: &Anim) {
        let pose = pu::pose(self.kind, anim);
        let root = Mat4::from_translation(pos) * Mat4::from_quat(Quat::from_rotation_y(yaw));
        let n = self.handles.len();
        let (mut extra, mut hidden, mut world) = (std::mem::take(&mut self.extra), std::mem::take(&mut self.hidden), std::mem::take(&mut self.world));
        extra.clear();
        extra.resize(n, Quat::IDENTITY);
        hidden.clear();
        hidden.resize(n, false);
        world.clear();
        for l in 0..5 {
            if self.kick[l] > 0.0 {
                let (p, q) = kick_part(self.kind, l);
                if p < n {
                    extra[p] = Quat::IDENTITY.slerp(q, self.kick[l]) * extra[p];
                }
            }
            if self.lost[l] {
                if let Some(p) = lost_part(self.kind, l).filter(|&p| p < n) {
                    hidden[p] = true;
                }
            }
        }
        for i in 0..n {
            if let Some(p) = self.shape.parents[i] {
                hidden[i] |= hidden[p];
            }
            let local = Mat4::from_translation(self.shape.offsets[i]) * Mat4::from_quat(self.shape.rests[i] * pose.rots[i] * extra[i]);
            let m = match self.shape.parents[i] {
                Some(p) => world[p] * local,
                None => root * Mat4::from_translation(Vec3::Y * pose.dy * self.scale) * Mat4::from_quat(Quat::from_rotation_x(pose.pitch)) * local,
            };
            world.push(m);
            let shown = if hidden[i] { Mat4::from_translation(Vec3::new(0.0, -500.0, 0.0)) } else { m };
            engine.teleport_object(self.handles[i], transform(shown));
        }
        self.world = world;
        self.extra = extra;
        self.hidden = hidden;
    }

    pub fn set_damage(&mut self, lost: [bool; 5], kick: [f32; 5]) {
        self.lost = lost;
        self.kick = kick;
    }

    /// World centre and radius of the core sphere (Angels), last pose.
    pub fn core(&self) -> Option<(Vec3, f32)> {
        let (i, c, r) = self.shape.core?;
        self.world.get(i).map(|m| (m.transform_point3(c), r * m.x_axis.truncate().length()))
    }

    /// Joint where a lost limb was attached (spark drip point).
    pub fn stump(&self, limb: usize) -> Option<Vec3> {
        let p = lost_part(self.kind, limb)?;
        self.world.get(p).map(|m| m.w_axis.truncate())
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
