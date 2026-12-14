//! Street traffic: a handful of small procedural cars crawling along the
//! avenues, with emissive headlights and taillights. They wait for units
//! standing in their lane, U-turn at the ends of the street (dipping out
//! of sight like garage ramps) and stop or flee when combat is near.
//! Cosmetic only: nothing here touches combat state.

use std::cell::RefCell;

use glam::{Quat, Vec2, Vec3};

use super::skyline::{geometry, ModelHandle};
use crate::procgen::skyline::MatSpec;
use crate::procgen::{Mesh, Rng, Surf};

/// Tint alpha for flat-emissive FX draws (see raster.wgsl).
const TAG: f32 = 0.2;
/// Body object tint: scales the headlights; the paint is authored brighter
/// by the inverse so it stays put.
const BODY_GAIN: f32 = 0.45;
const HIDE: Vec3 = Vec3::new(0.0, -500.0, 0.0);

/// (axis is X, lane coordinate on the other axis, direction).
const LANES: [(bool, f32, f32); 9] = [
    (true, 0.5, 1.0),
    (true, 5.5, -1.0),
    (true, 9.5, 1.0),
    (true, 13.5, -1.0),
    (false, -1.5, 1.0),
    (false, 4.5, -1.0),
    (false, 8.5, 1.0),
    (false, 12.5, -1.0),
    (true, 2.5, 1.0),
];

struct Models {
    body: Vec<ModelHandle>,
    tail: ModelHandle,
    /// Big soft light streak for the far surface overview, where the real
    /// lamps are a pixel or two.
    glow: ModelHandle,
}

thread_local! {
    static MODELS: RefCell<Option<std::rc::Rc<Models>>> = const { RefCell::new(None) };
}

const PAINTS: [[f32; 3]; 4] = [[0.95, 0.62, 0.12], [0.2, 0.62, 0.66], [0.82, 0.8, 0.74], [0.62, 0.16, 0.2]];

fn flat(e: [f32; 3]) -> MatSpec {
    MatSpec { color: [1.0; 4], metalness: 0.0, roughness: 1.0, emissive: e }
}

fn matte(c: [f32; 3]) -> MatSpec {
    MatSpec { color: [c[0], c[1], c[2], 1.0], metalness: 0.0, roughness: 0.7, emissive: [0.0; 3] }
}

fn mark_unlit(g: &mut blade_render::ProceduralGeometry) {
    // Flat emissives cast no shadow.
    for v in g.vertices.iter_mut() {
        v.bitangent_sign = 2.0;
    }
}

fn build(engine: &mut blade_engine::Engine) -> Models {
    let g = 1.0 / BODY_GAIN;
    let mut body = Vec::new();
    for (i, p) in PAINTS.iter().enumerate() {
        let mut paint = Mesh::default();
        paint.chamfered(Vec3::new(-0.25, 0.1, -0.52), Vec3::new(0.25, 0.3, 0.52), 0.05, Surf::Plain, 0.4);
        paint.convex(
            &[
                Vec3::new(-0.22, 0.3, -0.34), Vec3::new(0.22, 0.3, -0.34), Vec3::new(-0.22, 0.3, 0.2), Vec3::new(0.22, 0.3, 0.2),
                Vec3::new(-0.17, 0.5, -0.22), Vec3::new(0.17, 0.5, -0.22), Vec3::new(-0.17, 0.5, 0.06), Vec3::new(0.17, 0.5, 0.06),
            ],
            Surf::Plain,
            0.4,
        );
        let mut dark = Mesh::default();
        for sx in [-1.0f32, 1.0] {
            for z in [-0.34f32, 0.34] {
                dark.cuboid(Vec3::new(sx * 0.26 - 0.035, 0.0, z - 0.1), Vec3::new(sx * 0.26 + 0.035, 0.17, z + 0.1), Surf::Plain, 0.3);
            }
        }
        dark.cuboid(Vec3::new(-0.2, 0.07, -0.54), Vec3::new(0.2, 0.14, 0.54), Surf::Plain, 0.3);
        let mut hull = Mesh::default();
        hull.append(&paint);
        hull.append(&dark);
        let hull = hull.to_hull_surf(Surf::Plain);
        let mut head = Mesh::default();
        let mut beam = Mesh::default();
        for sx in [-1.0f32, 1.0] {
            head.cuboid(Vec3::new(sx * 0.15 - 0.055, 0.17, 0.5), Vec3::new(sx * 0.15 + 0.055, 0.25, 0.56), Surf::Lamp, 0.5);
            // Light pool on the asphalt in front of each lamp.
            beam.quad(
                [
                    Vec3::new(sx * 0.1, 0.03, 0.58), Vec3::new(sx * 0.2, 0.03, 0.58),
                    Vec3::new(sx * 0.34, 0.03, 1.5), Vec3::new(sx * 0.02, 0.03, 1.5),
                ],
                Vec3::new(sx * 0.18, -0.5, 1.0),
                Surf::Lamp,
                0.5,
            );
        }
        let mut geos = vec![
            geometry("car-paint", matte([p[0] * g, p[1] * g, p[2] * g]), &paint),
            geometry("car-dark", matte([0.07 * g, 0.07 * g, 0.09 * g]), &dark),
            geometry("car-ink", MatSpec { color: [0.0, 0.0, 0.0, 1.0], metalness: 0.0, roughness: 1.0, emissive: [0.0; 3] }, &hull),
            geometry("car-head", flat([4.0, 3.3, 1.8]), &head),
            geometry("car-beam", flat([2.3, 1.6, 0.7]), &beam),
        ];
        geos[3..].iter_mut().for_each(mark_unlit);
        body.push(engine.create_model(&format!("car-{i}"), geos));
    }
    let mut tail = Mesh::default();
    for sx in [-1.0f32, 1.0] {
        tail.cuboid(Vec3::new(sx * 0.16 - 0.06, 0.18, -0.57), Vec3::new(sx * 0.16 + 0.06, 0.25, -0.52), Surf::Lamp, 0.5);
    }
    let mut tg = geometry("car-tail", flat([3.4, 0.22, 0.14]), &tail);
    mark_unlit(&mut tg);
    // Overview glow: a thin warm headlight streak tapering ahead and a short
    // red tail streak, flat on the road and screen-door translucent (tint
    // alpha in tick), so they read as light on asphalt, not slabs.
    let mut ahead = Mesh::default();
    ahead.quad(
        [Vec3::new(-0.55, 0.05, 0.3), Vec3::new(0.55, 0.05, 0.3), Vec3::new(0.12, 0.05, 9.0), Vec3::new(-0.12, 0.05, 9.0)],
        Vec3::Y,
        Surf::Lamp,
        0.5,
    );
    let mut behind = Mesh::default();
    behind.quad(
        [Vec3::new(-0.15, 0.05, -3.5), Vec3::new(0.15, 0.05, -3.5), Vec3::new(0.6, 0.05, -0.3), Vec3::new(-0.6, 0.05, -0.3)],
        Vec3::Y,
        Surf::Lamp,
        0.5,
    );
    let mut glow = vec![
        geometry("car-glow-head", flat([12.0, 6.6, 2.2]), &ahead),
        geometry("car-glow-tail", flat([9.0, 0.6, 0.3]), &behind),
    ];
    glow.iter_mut().for_each(mark_unlit);
    Models {
        body,
        tail: engine.create_model("car-tail", vec![tg]),
        glow: engine.create_model("car-glow", glow),
    }
}

#[derive(Clone, Copy)]
struct Car {
    /// Moves along X (true) or Z.
    along_x: bool,
    /// Fixed coordinate on the other axis.
    lane: f32,
    dir: f32,
    s: f32,
    speed: f32,
    cruise: f32,
    paint: usize,
    /// Seconds spent blocked, and seconds of garage turn still to play.
    waited: f32,
    brake: f32,
    dip: f32,
}

pub struct Traffic {
    cars: Vec<Car>,
    handles: Vec<(blade_engine::ObjectHandle, blade_engine::ObjectHandle)>,
    /// Overview streaks, one per car (surface overview only).
    glows: Vec<blade_engine::ObjectHandle>,
    /// Keeps the shared car models alive while the traffic exists.
    _models: std::rc::Rc<Models>,
    lo: Vec2,
    hi: Vec2,
}

impl Traffic {
    /// 'far' adds the light streaks for the distant surface overview.
    pub fn spawn(engine: &mut blade_engine::Engine, far: bool) -> Self {
        let models = MODELS.with(|c| c.borrow_mut().get_or_insert_with(|| std::rc::Rc::new(build(engine))).clone());
        let (lo, hi) = crate::procgen::skyline::street_bounds(0.5);
        let mut rng = Rng::new(0xca75);
        let mut cars = Vec::new();
        let mut handles = Vec::new();
        let mut glows = Vec::new();
        for (i, &(along_x, lane, dir)) in LANES.iter().enumerate() {
            let (a, b) = if along_x { (lo.x, hi.x) } else { (lo.y, hi.y) };
            let car = Car {
                along_x,
                lane,
                dir,
                s: a + (b - a) * rng.range(0.1, 0.9),
                speed: 0.0,
                cruise: rng.range(0.7, 1.4),
                paint: i % PAINTS.len(),
                waited: 0.0,
                brake: 0.0,
                dip: 0.0,
            };
            let body = engine.add_object_with_model("car", models.body[car.paint], xf(HIDE, Quat::IDENTITY), blade_engine::DynamicInput::SetPosition);
            let tail = engine.add_object_with_model("car-tail", models.tail, xf(HIDE, Quat::IDENTITY), blade_engine::DynamicInput::SetPosition);
            cars.push(car);
            handles.push((body, tail));
            if far {
                glows.push(engine.add_object_with_model("car-glow", models.glow, xf(HIDE, Quat::IDENTITY), blade_engine::DynamicInput::SetPosition));
            }
        }
        Self { cars, handles, glows, _models: models, lo, hi }
    }

    pub fn clear(&mut self, engine: &mut blade_engine::Engine) {
        for (a, b) in self.handles.drain(..) {
            engine.remove_object(a);
            engine.remove_object(b);
        }
        for g in self.glows.drain(..) {
            engine.remove_object(g);
        }
        self.cars.clear();
    }

    fn world(car: &Car) -> Vec3 {
        if car.along_x { Vec3::new(car.s, 0.0, car.lane) } else { Vec3::new(car.lane, 0.0, car.s) }
    }

    /// 'blockers' are unit positions; 'hot' are places where combat is going on.
    pub fn tick(&mut self, engine: &mut blade_engine::Engine, dt: f32, blockers: &[Vec3], hot: &[Vec3]) {
        for (i, (car, &(hb, ht))) in self.cars.iter_mut().zip(&self.handles).enumerate() {
            let here = Self::world(car);
            let fwd = if car.along_x { Vec3::new(car.dir, 0.0, 0.0) } else { Vec3::new(0.0, 0.0, car.dir) };
            let (a, b) = if car.along_x { (self.lo.x, self.hi.x) } else { (self.lo.y, self.hi.y) };

            let mut want = car.cruise;
            let mut flee = false;
            for h in hot {
                let d = *h - here;
                let d = Vec2::new(d.x, d.z);
                if d.length() < 9.0 {
                    want = 0.0;
                    if d.length() < 4.5 && d.dot(Vec2::new(fwd.x, fwd.z)) > 0.0 {
                        flee = true;
                    }
                }
            }
            if flee && car.dip <= 0.0 {
                car.dir = -car.dir;
                car.speed = 0.0;
            }
            let mut blocked = false;
            for u in blockers {
                let r = *u - here;
                let along = r.dot(fwd);
                let side = (r - fwd * along).length();
                if along > -0.4 && along < 1.9 && side < 1.15 {
                    blocked = true;
                }
            }
            if blocked {
                want = 0.0;
                car.waited += dt;
                if car.waited > 2.2 && car.dip <= 0.0 {
                    car.dir = -car.dir;
                    car.waited = 0.0;
                    car.speed = 0.0;
                }
            } else {
                car.waited = (car.waited - dt).max(0.0);
            }
            // Garage ends: ease down out of sight, flip, ease back up.
            let to_end = if car.dir > 0.0 { b - car.s } else { car.s - a };
            if to_end < 0.0 && car.dip <= 0.0 && car.speed > -1.0 {
                car.dip = 1.0;
            }
            if car.dip > 0.0 {
                let before = car.dip;
                car.dip = (car.dip - dt / 1.6).max(0.0);
                want = 0.0;
                if before > 0.5 && car.dip <= 0.5 {
                    // Fully below the street: turn around.
                    car.dir = -car.dir;
                    car.s = car.s.clamp(a + 0.05, b - 0.05);
                }
            }
            let accel = if want > car.speed { 1.2 } else { 3.0 };
            let new_speed = car.speed + (want - car.speed).clamp(-accel * dt, accel * dt);
            car.brake += ((if want < car.speed - 0.01 || (want == 0.0 && new_speed < 0.2) { 1.0 } else { 0.0 }) - car.brake) * (1.0 - (-10.0 * dt).exp());
            car.speed = new_speed;
            car.s += car.dir * car.speed * dt;

            let yaw = fwd.x.atan2(fwd.z);
            let sink = if car.dip > 0.5 { -0.9 * (1.0 - car.dip) * 2.0 } else { -0.9 * car.dip * 2.0 };
            let pos = Self::world(car) + Vec3::Y * (0.0 + sink + 0.02 * (car.s * 3.1).sin().abs() * (car.speed / 1.4));
            let rot = Quat::from_rotation_y(yaw);
            engine.teleport_object(hb, xf(pos, rot));
            engine.set_color_tint(hb, [BODY_GAIN, BODY_GAIN, BODY_GAIN, TAG]);
            engine.teleport_object(ht, xf(pos, rot));
            if let Some(&gh) = self.glows.get(i) {
                engine.teleport_object(gh, xf(pos, rot));
                // Warm, ~60% screen-door.
                engine.set_color_tint(gh, [1.0, 0.9, 0.75, 2.6]);
            }
            let g = 0.55 + 1.5 * car.brake;
            engine.set_color_tint(ht, [g, g, g, TAG]);
        }
    }
}

/// Unit positions that block lanes, and the places combat is happening.
pub(super) fn inputs(
    mission: &crate::combat::Mission,
    visuals: &std::collections::HashMap<u32, super::MechVisual>,
    flashes: &[super::ImpactFlash],
    battle: bool,
) -> (Vec<Vec3>, Vec<Vec3>) {
    if !battle {
        return (Vec::new(), Vec::new());
    }
    let blockers = mission.mechs.iter().map(|m| super::cell_to_world(m.position)).collect();
    let mut hot: Vec<Vec3> = visuals.values().filter(|v| v.punch > 0.0 || v.telegraph > 0.0 || v.hit > 0.0).map(|v| v.pos).collect();
    hot.extend(flashes.iter().map(|f| f.pos));
    (blockers, hot)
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
    fn lanes_sit_inside_the_open_street() {
        let (lo, hi) = crate::procgen::skyline::street_bounds(0.3);
        for &(along_x, lane, _) in &LANES {
            let (l, h) = if along_x { (lo.y, hi.y) } else { (lo.x, hi.x) };
            assert!(lane > l && lane < h, "lane {lane} outside {l}..{h}");
        }
    }
}
