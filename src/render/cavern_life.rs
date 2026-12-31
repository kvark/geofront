//! Ambient motion for the Geofront underground: NERV utility vehicles
//! looping the four lake causeways, and a Coil Eva rising on the south-east
//! launch shaft. Spawned only in the City — Underground view. Cosmetic
//! and driven by its own wall clock, so it does not touch combat.

use std::cell::RefCell;

#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use glam::{Quat, Vec2, Vec3};

use super::skyline::{geometry, ModelHandle};
use super::units::UnitRig;
use crate::procgen::skyline::MatSpec;
use crate::procgen::units::{Anim, UnitKind};
use crate::procgen::{Mesh, Surf};

const CENTRE: Vec2 = Vec2::new(4.0, 12.0);
/// Causeway deck runs from the island edge out past the lake shore.
const CAUSEWAY_IN: f32 = 15.0;
const CAUSEWAY_OUT: f32 = 43.5;
const DECK_Y: f32 = 0.65;
/// Vehicle models are authored at causeway scale, then enlarged so they read
/// from the overview. Lanes sit farther apart so the wider bodies stay on the deck.
const VEHICLE_SCALE: f32 = 1.7;
/// South-east launch shaft, the one in the left foreground of the default view.
const SHAFT: Vec2 = Vec2::new(4.0 + 28.0, 12.0 - 16.0);
const EVA_LOW: f32 = 1.7;
const EVA_HIGH: f32 = 24.5;

const RISE: f32 = 8.0;
const HOLD: f32 = 2.4;
const RESET: f32 = 3.2;
const PAUSE: f32 = 3.4;

/// Tint alpha for flat-emissive lamp draws (see raster.wgsl).
const LAMP_TAG: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Launch {
    /// 0 at the dock, 1 at the top of the shaft.
    pub height: f32,
    /// True while the Eva is held at the top: status lights go green.
    pub green: bool,
}

fn smooth(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// Launch cycle: ease up, hold at the ceiling, ease back down, pause at the dock.
pub fn launch_at(t: f32) -> Launch {
    let cycle = RISE + HOLD + RESET + PAUSE;
    let p = t.rem_euclid(cycle);
    if p < RISE {
        Launch { height: smooth(p / RISE), green: false }
    } else if p < RISE + HOLD {
        Launch { height: 1.0, green: true }
    } else if p < RISE + HOLD + RESET {
        Launch { height: 1.0 - smooth((p - RISE - HOLD) / RESET), green: false }
    } else {
        Launch { height: 0.0, green: false }
    }
}

/// Position along a causeway, 0 at the island and 1 at the shore, eased at both ends.
fn causeway_s(t: f32, period: f32, phase: f32) -> (f32, f32) {
    let theta = (t + phase) / period * std::f32::consts::TAU;
    let s = 0.5 - 0.5 * theta.cos();
    (s, theta.sin())
}


/// Camera push-in: ease toward the shaft as the launch starts, stay close
/// through the rise, the hold and the reset, then ease back during the dock pause.
fn shot_weight(t: f32) -> f32 {
    let cycle = RISE + HOLD + RESET + PAUSE;
    let p = t.rem_euclid(cycle);
    let into = 1.8;
    let back = 2.2;
    if p < into {
        smooth(p / into)
    } else if p < RISE + HOLD + RESET {
        1.0
    } else if p < RISE + HOLD + RESET + back {
        1.0 - smooth((p - RISE - HOLD - RESET) / back)
    } else {
        0.0
    }
}

struct Models {
    truck: ModelHandle,
    transport: ModelHandle,
    lamp: ModelHandle,
}

thread_local! {
    static MODELS: RefCell<Option<Models>> = const { RefCell::new(None) };
}

fn matte(c: [f32; 3]) -> MatSpec {
    MatSpec { color: [c[0], c[1], c[2], 1.0], metalness: 0.05, roughness: 0.62, emissive: [0.0; 3] }
}

fn lamp(e: [f32; 3]) -> MatSpec {
    MatSpec { color: [1.0; 4], metalness: 0.0, roughness: 1.0, emissive: e }
}

fn mark_unlit(g: &mut blade_render::ProceduralGeometry) {
    for v in g.vertices.iter_mut() {
        v.bitangent_sign = 2.0;
    }
}

fn vehicle(engine: &mut blade_engine::Engine, name: &str, long: f32, paint: [f32; 3]) -> ModelHandle {
    let mut body = Mesh::default();
    body.cuboid(Vec3::new(-0.55, 0.18, -long), Vec3::new(0.55, 0.72, long * 0.55), Surf::Plain, 0.4);
    body.cuboid(Vec3::new(-0.48, 0.72, long * 0.05), Vec3::new(0.48, 1.15, long * 0.62), Surf::Plain, 0.4);
    let mut dark = Mesh::default();
    for sx in [-1.0f32, 1.0] {
        for z in [-long * 0.55, long * 0.35] {
            dark.cuboid(Vec3::new(sx * 0.58 - 0.08, 0.0, z - 0.16), Vec3::new(sx * 0.58 + 0.08, 0.32, z + 0.16), Surf::Plain, 0.3);
        }
    }
    let mut head = Mesh::default();
    for sx in [-0.32f32, 0.32] {
        head.cuboid(Vec3::new(sx - 0.16, 0.32, long * 0.55), Vec3::new(sx + 0.16, 0.62, long * 0.55 + 0.14), Surf::Lamp, 0.5);
    }
    let mut tail = Mesh::default();
    for sx in [-0.34f32, 0.34] {
        tail.cuboid(Vec3::new(sx - 0.14, 0.34, -long - 0.12), Vec3::new(sx + 0.14, 0.58, -long), Surf::Lamp, 0.5);
    }
    body.scale(VEHICLE_SCALE);
    dark.scale(VEHICLE_SCALE);
    head.scale(VEHICLE_SCALE);
    tail.scale(VEHICLE_SCALE);
    let hull = {
        let mut h = Mesh::default();
        h.append(&body);
        h.append(&dark);
        h.to_hull_surf(Surf::Plain)
    };
    let mut geos = vec![
        geometry(&format!("{name}-paint"), matte(paint), &body),
        geometry(&format!("{name}-dark"), matte([0.08, 0.08, 0.09]), &dark),
        geometry(&format!("{name}-ink"), MatSpec { color: [0.0, 0.0, 0.0, 1.0], metalness: 0.0, roughness: 1.0, emissive: [0.0; 3] }, &hull),
        geometry(&format!("{name}-head"), lamp([9.0, 7.6, 4.2]), &head),
        geometry(&format!("{name}-tail"), lamp([7.5, 0.35, 0.18]), &tail),
    ];
    geos[3..].iter_mut().for_each(mark_unlit);
    engine.create_model(name, geos)
}

fn build(engine: &mut blade_engine::Engine) -> Models {
    let mut beacon = Mesh::default();
    beacon.cuboid(Vec3::new(-0.22, -0.22, -0.22), Vec3::new(0.22, 0.22, 0.22), Surf::Lamp, 0.5);
    let mut g = geometry("ug-lamp", lamp([2.4, 2.4, 2.4]), &beacon);
    mark_unlit(&mut g);
    Models {
        truck: vehicle(engine, "ug-truck", 1.15, [0.86, 0.62, 0.16]),
        transport: vehicle(engine, "ug-transport", 1.7, [0.55, 0.58, 0.62]),
        lamp: engine.create_model("ug-lamp", vec![g]),
    }
}

fn xf(pos: Vec3, q: Quat) -> blade_engine::Transform {
    blade_engine::Transform {
        position: pos.into(),
        orientation: mint::Quaternion { s: q.w, v: [q.x, q.y, q.z].into() },
    }
}

struct Vehicle {
    handle: blade_engine::ObjectHandle,
    dir: Vec2,
    perp: Vec2,
    lane: f32,
    period: f32,
    phase: f32,
}

pub struct CavernLife {
    vehicles: Vec<Vehicle>,
    lamps: Vec<blade_engine::ObjectHandle>,
    eva: UnitRig,
    t: f32,
    last: Instant,
    /// World position of the shaft flood that tracks the launching Eva.
    flood: Vec3,
}

impl CavernLife {
    pub fn spawn(engine: &mut blade_engine::Engine) -> Self {
        let models = MODELS.with(|c| {
            let mut slot = c.borrow_mut();
            if slot.is_none() {
                *slot = Some(build(engine));
            }
            let m = slot.as_ref().unwrap();
            (m.truck, m.transport, m.lamp)
        });
        let mut vehicles = Vec::new();
        // Two vehicles per causeway, on opposite sides of the deck, staggered.
        for (i, dir) in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y].into_iter().enumerate() {
            let perp = Vec2::new(-dir.y, dir.x);
            for (k, lane) in [-0.95f32, 0.95].into_iter().enumerate() {
                let model = if (i + k) % 2 == 0 { models.0 } else { models.1 };
                let handle = engine.add_object_with_model(
                    "ug-vehicle",
                    model,
                    xf(Vec3::ZERO, Quat::IDENTITY),
                    blade_engine::DynamicInput::SetPosition,
                );
                vehicles.push(Vehicle {
                    handle,
                    dir,
                    perp,
                    lane,
                    period: 11.0 + i as f32 * 1.7 + k as f32 * 2.3,
                    phase: i as f32 * 2.4 + k as f32 * 5.1,
                });
            }
        }
        let mut lamps = Vec::new();
        // Status lights up the south-east shaft, plus a beacon on the pyramid apex
        // and one on each shaft collar.
        for n in 0..6 {
            let y = 5.0 + n as f32 * 6.2;
            let h = engine.add_object_with_model(
                "ug-status",
                models.2,
                xf(Vec3::new(SHAFT.x - 2.1, y, SHAFT.y - 2.1), Quat::IDENTITY),
                blade_engine::DynamicInput::SetPosition,
            );
            lamps.push(h);
        }
        for p in [
            Vec3::new(CENTRE.x, 1.15 + 16.2 + 4.7, CENTRE.y),
            Vec3::new(SHAFT.x, 47.2, SHAFT.y),
            Vec3::new(4.0 - 24.0, 47.2, 12.0 + 24.0),
            Vec3::new(4.0 + 26.0, 47.2, 12.0 + 22.0),
        ] {
            lamps.push(engine.add_object_with_model(
                "ug-beacon",
                models.2,
                xf(p, Quat::IDENTITY),
                blade_engine::DynamicInput::SetPosition,
            ));
        }
        let eva = UnitRig::spawn_scaled(engine, UnitKind::Coil, "ug-launch-eva", Vec3::new(SHAFT.x - 0.85, EVA_LOW, SHAFT.y - 0.55), 0.6, 2.3);
        let mut life = Self {
            vehicles,
            lamps,
            eva,
            t: 0.0,
            last: Instant::now(),
            flood: Vec3::new(SHAFT.x, EVA_LOW + 2.0, SHAFT.y),
        };
        life.advance(engine, 0.0);
        life
    }

    /// Wall-clock seconds since the previous tick, capped so a hitch or a
    /// background tab cannot skip the cycle. Independent of the gameplay dt clamp.
    pub fn tick(&mut self, engine: &mut blade_engine::Engine) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().clamp(0.0, 0.25);
        self.last = now;
        self.advance(engine, dt);
    }

    fn advance(&mut self, engine: &mut blade_engine::Engine, dt: f32) {
        self.t += dt;
        for v in &self.vehicles {
            let (s, deriv) = causeway_s(self.t, v.period, v.phase);
            let r = CAUSEWAY_IN + (CAUSEWAY_OUT - CAUSEWAY_IN) * s;
            let p = CENTRE + v.dir * r + v.perp * v.lane;
            let outward = if deriv >= 0.0 { v.dir } else { -v.dir };
            let yaw = outward.x.atan2(outward.y);
            engine.teleport_object(v.handle, xf(Vec3::new(p.x, DECK_Y, p.y), Quat::from_rotation_y(yaw)));
        }

        let launch = launch_at(self.t);
        let y = EVA_LOW + (EVA_HIGH - EVA_LOW) * launch.height;
        self.eva.update(engine, Vec3::new(SHAFT.x - 0.85, y, SHAFT.y - 0.55), 0.6, &Anim::default());
        // Flood sits on the camera side of the shaft and rides with the Eva,
        // so the purple plates and lime accents stay lit through the rise.
        self.flood = Vec3::new(SHAFT.x - 3.4, y + 2.4, SHAFT.y - 2.6);

        let blink = (self.t * 3.2).sin() > 0.0;
        for (i, &h) in self.lamps.iter().enumerate() {
            let tint = if i < 6 {
                if launch.green {
                    [0.25, 1.6, 0.35, LAMP_TAG]
                } else if blink {
                    [1.7, 0.85, 0.12, LAMP_TAG]
                } else {
                    [0.35, 0.16, 0.04, LAMP_TAG]
                }
            } else if ((self.t * 1.6) + i as f32).sin() > 0.15 {
                [1.8, 0.2, 0.12, LAMP_TAG]
            } else {
                [0.25, 0.04, 0.03, LAMP_TAG]
            };
            engine.set_color_tint(h, tint);
        }
    }

    /// Warm flood tracking the Eva, for the underground light set.
    pub fn flood(&self) -> Vec3 {
        self.flood
    }

    /// 0 at the overview, 1 when the launch shot is fully pushed in.
    pub fn shot_weight(&self) -> f32 {
        shot_weight(self.t)
    }

    pub fn clear(&mut self, engine: &mut blade_engine::Engine) {
        for v in self.vehicles.drain(..) {
            engine.remove_object(v.handle);
        }
        for h in self.lamps.drain(..) {
            engine.remove_object(h);
        }
        self.eva.remove(engine);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_cycle_rises_holds_and_resets() {
        let dock = launch_at(0.0);
        assert_eq!(dock.height, 0.0);
        assert!(!dock.green);

        let mid = launch_at(RISE * 0.5);
        assert!(mid.height > 0.4 && mid.height < 0.6, "mid rise {}", mid.height);
        assert!(!mid.green);

        let top = launch_at(RISE + HOLD * 0.5);
        assert_eq!(top.height, 1.0);
        assert!(top.green);

        let down = launch_at(RISE + HOLD + RESET * 0.5);
        assert!(down.height > 0.4 && down.height < 0.6, "mid reset {}", down.height);
        assert!(!down.green);

        let pause = launch_at(RISE + HOLD + RESET + PAUSE * 0.5);
        assert_eq!(pause.height, 0.0);
        assert!(!pause.green);

        let again = launch_at(RISE + HOLD + RESET + PAUSE + RISE * 0.5);
        assert!((again.height - mid.height).abs() < 1e-5);
    }

    #[test]
    fn causeway_eases_at_the_ends_and_reverses() {
        let period = 12.0;
        let (s0, d0) = causeway_s(0.0, period, 0.0);
        let (s_end, _) = causeway_s(period * 0.5, period, 0.0);
        assert!(s0 < 0.02, "starts at the island: {s0}");
        assert!(s_end > 0.98, "reaches the shore: {s_end}");
        assert!(d0.abs() < 1e-4, "speed is zero at the turn: {d0}");
        let (_, d_mid) = causeway_s(period * 0.25, period, 0.0);
        assert!(d_mid > 0.5);
        let (_, d_back) = causeway_s(period * 0.75, period, 0.0);
        assert!(d_back < -0.5);
    }

    #[test]
    fn launch_shot_pushes_in_and_returns() {
        assert_eq!(shot_weight(0.0), 0.0);
        assert!(shot_weight(0.9) > 0.3 && shot_weight(0.9) < 0.7);
        assert_eq!(shot_weight(RISE * 0.5), 1.0);
        assert_eq!(shot_weight(RISE + HOLD * 0.5), 1.0);
        assert_eq!(shot_weight(RISE + HOLD + RESET * 0.5), 1.0);
        let pause = RISE + HOLD + RESET;
        assert!(shot_weight(pause + 1.1) > 0.2 && shot_weight(pause + 1.1) < 0.8);
        assert_eq!(shot_weight(pause + PAUSE - 0.05), 0.0);
    }
}
