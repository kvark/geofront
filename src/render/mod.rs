//! Battle stage + city overview: Kenney road tiles, Space Kit underground,
//! Procedural Eva mechs and Angels (src/procgen/units.rs), street/hangar lights.

mod cavern_life;
mod cross_frame;
mod fx;
mod skyline;
mod traffic;
mod units;

use std::collections::HashMap;

use glam::{IVec2, Mat4, Quat, Vec2, Vec3};
use log::info;

use crate::combat::Mission;
use crate::units::{AlienKind, Facing, Mech, Team};

/// World units per tactical grid cell (matches Kenney road tile width).
pub const CELL: f32 = 2.0;

/// Sodium street-lamp grid cells (shared by locals + warm ground pads).
/// Three corners leave two MAX_LOCAL_LIGHTS slots for cyan/magenta neon.
const SODIUM_CELLS: [(i32, i32); 2] = [(1, 2), (6, 5)];

/// Cool anime accent light (cell + RGB). One neon leaves slots for VFX.
/// Local lights are summed in the Tokyo-3 raster overlay (no 1-light grain).
const NEON_LIGHTS: [(i32, i32, [f32; 3]); 1] = [
    (4, 1, [0.3, 0.95, 1.0]), // cyan
];

/// Default player strike length when no profile is supplied.
const DEFAULT_STRIKE_SECS: f32 = 0.55;

/// Brief hit flash / sodium kick (seconds remaining at onset).
const IMPACT_FLASH_SECS: f32 = 0.32;
/// Sharp camera punch when the strike lands.
const IMPACT_PUNCH_SECS: f32 = 0.16;
/// Brief high-sync Angel core / weak-point flash.
const CORE_FLASH_SECS: f32 = 0.48;
/// Sharper core-crack pulse when a high-sync strike lands on an Angel.
const CORE_CRACK_SECS: f32 = 0.72;

/// 1 at onset, quadratic falloff — lights, tints, and camera punch share this.
pub fn impact_envelope(remaining: f32, duration: f32) -> f32 {
    let k = (remaining / duration.max(1e-4)).clamp(0.0, 1.0);
    k * k
}

/// Attack / telegraph color language so Angels read apart from mech sodium.
#[derive(Debug, Clone, Copy)]
struct StrikePalette {
    light: [f32; 3],
    light_i: f32,
    light_r: f32,
    spark_ray: u32,
    spark_a: u32,
    spark_b: u32,
    telegraph: [f32; 3],
    telegraph_i: f32,
    telegraph_r: f32,
    telegraph_height: f32,
    punch: [f32; 3],
    punch_i: f32,
    tint_build: [f32; 3],
    /// Kick warm sodium street lamps on impact (mechs only).
    sodium_kick: bool,
}

fn strike_palette(kind: Option<AlienKind>) -> StrikePalette {
    match kind {
        // Fast harasser: electric magenta / violet.
        Some(AlienKind::Splinter) => StrikePalette {
            light: [0.95, 0.28, 1.0],
            light_i: 980.0,
            light_r: 8.5,
            spark_ray: 0xFF_FF_66_EE,
            spark_a: 0xFF_FF_CC_FF,
            spark_b: 0xFF_AA_22_CC,
            telegraph: [0.75, 0.22, 1.0],
            telegraph_i: 140.0,
            telegraph_r: 4.2,
            telegraph_height: 2.05,
            punch: [0.85, 0.25, 1.0],
            punch_i: 260.0,
            tint_build: [0.35, 0.15, 0.95],
            sodium_kick: false,
        },
        // Slow pressure: bone-pale + crimson core.
        Some(AlienKind::Mass) => StrikePalette {
            light: [1.0, 0.22, 0.18],
            light_i: 1200.0,
            light_r: 11.0,
            spark_ray: 0xFF_44_55_FF,
            spark_a: 0xFF_AA_CC_FF,
            spark_b: 0xFF_22_33_CC,
            telegraph: [1.0, 0.18, 0.12],
            telegraph_i: 160.0,
            telegraph_r: 6.5,
            telegraph_height: 1.55,
            punch: [1.0, 0.28, 0.14],
            punch_i: 300.0,
            tint_build: [0.85, 0.12, 0.08],
            sodium_kick: false,
        },
        // Player / generic mechs: warm sodium strike language.
        None => StrikePalette {
            light: [1.0, 0.78, 0.32],
            light_i: 1100.0,
            light_r: 9.5,
            spark_ray: 0xFF_FF_EE_88,
            spark_a: 0xFF_FF_FF_CC,
            spark_b: 0xFF_FF_AA_44,
            telegraph: [0.45, 0.35, 1.0],
            telegraph_i: 90.0,
            telegraph_r: 5.0,
            telegraph_height: 1.4,
            punch: [1.0, 0.55, 0.18],
            punch_i: 220.0,
            tint_build: [0.55, 0.25, 0.35],
            sodium_kick: true,
        },
    }
}

/// Per-attacker wind-up + strike timing (aliens differ).
#[derive(Debug, Clone, Copy)]
pub struct AttackAnim {
    pub telegraph: f32,
    pub strike: f32,
    pub lunge: f32,
    pub anim_speed: f32,
    pub hit_duration: f32,
}

impl AttackAnim {
    pub fn for_mech(mech: &Mech) -> Self {
        match mech.alien {
            // Snappy poke: short wind-up, fast clip, longer lunge travel.
            Some(AlienKind::Splinter) => Self {
                telegraph: 0.12,
                strike: 0.36,
                lunge: 0.78,
                anim_speed: 1.55,
                hit_duration: 0.32,
            },
            // Heavy slam: long telegraph, slow punch, deep lunge.
            Some(AlienKind::Mass) => Self {
                telegraph: 0.45,
                strike: 0.78,
                lunge: 1.05,
                anim_speed: 0.78,
                hit_duration: 0.7,
            },
            None => Self {
                telegraph: 0.22,
                strike: DEFAULT_STRIKE_SECS,
                lunge: 0.55,
                anim_speed: 1.15,
                hit_duration: 0.48,
            },
        }
    }

    pub fn total(self) -> f32 {
        self.telegraph + self.strike
    }
}

/// Map grid cell → world position (Y-up). Feet on the road / floor surface.
pub fn cell_to_world(pos: IVec2) -> Vec3 {
    Vec3::new(pos.x as f32 * CELL, 0.0, pos.y as f32 * CELL)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    /// Close-up tactical combat in the surface city block.
    Battle,
    /// Elevated overview of the surface city.
    CitySurface,
    /// Elevated overview of the underground Geofront facility.
    CityUnderground,
}

impl ViewMode {
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Battle => "Battle",
            ViewMode::CitySurface => "City — Surface",
            ViewMode::CityUnderground => "City — Underground",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MechClip {
    Idle,
    Walk,
    Punch,
    Death,
    Hit,
}

struct MechVisual {
    rig: units::UnitRig,
    /// Seconds, per-unit phase (idle sway).
    t: f32,
    /// Smoothed 0..1 walking amount for the walk cycle.
    moving: f32,
    /// Cached at spawn so attack lights/tints know Angel vs mech language.
    alien: Option<AlienKind>,
    pos: Vec3,
    yaw: f32,
    /// Yaw angular velocity for the critically damped turn.
    yaw_vel: f32,
    /// Ground speed (units/s) along the eased walk.
    speed: f32,
    /// Smoothed forward lean from acceleration (+ speeding up, - braking).
    lean: f32,
    /// Walk phase in radians, advanced by distance travelled.
    bob: f32,
    /// Wind-up before the Punch clip / forward lunge.
    telegraph: f32,
    telegraph_duration: f32,
    /// Remaining strike time (Punch clip + forward lunge).
    punch: f32,
    punch_duration: f32,
    lunge_amp: f32,
    punch_anim_speed: f32,
    hit: f32,
    hit_duration: f32,
    punch_dir: Vec3,
    /// Incoming strike direction (attacker → target) for knockback / sparks.
    hit_dir: Vec3,
    clip: MechClip,
    /// Once Death plays, never restart or leave it.
    death_locked: bool,
    /// Seconds since death lock; used to freeze the last pose.
    death_age: f32,
    death_frozen: bool,
}

struct PendingHit {
    target_id: u32,
    delay: f32,
    duration: f32,
    dir: Vec3,
    /// Strike lands on AT Field (cyan deflect; no Hit clip).
    at_field: bool,
    shattered: bool,
    /// Attacker language for the deferred impact flash.
    attacker_kind: Option<AlienKind>,
}

struct ImpactFlash {
    pos: Vec3,
    t: f32,
    duration: f32,
    dir: Vec3,
    /// Cool cyan AT Field deflect (vs warm sodium / Angel hit).
    at_field: bool,
    /// Last-charge shatter burst (vs soft absorb deflect).
    shattered: bool,
    /// `Some` = Angel strike palette; `None` = mech sodium (ignored when at_field).
    kind: Option<AlienKind>,
}

pub struct Arena {
    pub kind: ViewMode,
    visuals: HashMap<u32, MechVisual>,
    stage_handles: Vec<blade_engine::ObjectHandle>,
    /// Procedural Tokyo-3 skyline (battle + surface views).
    skyline: Option<skyline::Skyline>,
    pending_hits: Vec<PendingHit>,
    impact_flashes: Vec<ImpactFlash>,
    /// Remaining camera-punch seconds (sharp kick at impact).
    punch_t: f32,
    /// Brief AT Field ring flare (unit_id → seconds remaining).
    at_field_pulse: HashMap<u32, f32>,
    /// Shatter remnant cage (drawn even after charges hit 0).
    at_field_break: HashMap<u32, f32>,
    /// High-sync core / weak-point flash (unit_id → seconds remaining).
    core_pulse: HashMap<u32, f32>,
    /// Persistent local-light handles (Blade tip uses handle-based LocalLight).
    light_handles: Vec<blade_engine::LightHandle>,
    /// Sparks, debris, smoke, blasts, ripples, beacons (render/fx.rs).
    fx: fx::Fx,
    /// Cars crawling the avenues (surface and battle views).
    traffic: Option<traffic::Traffic>,
    /// Causeway vehicles and the launch-shaft Eva (underground view only).
    life: Option<cavern_life::CavernLife>,
}

impl Arena {
    pub fn spawn(
        engine: &mut blade_engine::Engine,
        mode: ViewMode,
        mission: &Mission,
        scars: Option<(u32, f32)>,
    ) -> Self {
        info!("Spawning arena: {:?}", mode);
        let mut stage_handles = Vec::new();
        let mut visuals = HashMap::new();
        let mut sky = None;

        match mode {
            ViewMode::Battle | ViewMode::CitySurface => {
                stage_handles.extend(spawn_surface_roads(engine, 8, 8));
                // Own towers, pop-ups, pylons and ridges (src/procgen): same
                // canyon cells as the old Kenney ring, street left open.
                let surface_scars = if mode == ViewMode::CitySurface { scars } else { None };
                sky = Some(skyline::Skyline::spawn_with_scars(engine, surface_scars));
                if mode == ViewMode::Battle {
                    for mech in &mission.mechs {
                        let vis = spawn_mech(engine, mech);
                        visuals.insert(mech.id, vis);
                    }
                }
            }
            ViewMode::CityUnderground => {
                stage_handles.push(skyline::spawn_cavern(engine));
            }
        }

        let overview = mode == ViewMode::CitySurface;
        let beacons = if sky.is_some() { skyline::Skyline::beacon_points(if overview { 5.0 } else { 9.0 }, if overview { 70 } else { 36 }) } else { Vec::new() };
        Self {
            traffic: sky.is_some().then(|| traffic::Traffic::spawn(engine, overview)),
            fx: fx::Fx::spawn(engine, beacons, overview),
            kind: mode,
            visuals,
            stage_handles,
            skyline: sky,
            pending_hits: Vec::new(),
            impact_flashes: Vec::new(),
            punch_t: 0.0,
            at_field_pulse: HashMap::new(),
            at_field_break: HashMap::new(),
            core_pulse: HashMap::new(),
            light_handles: Vec::new(),
            life: (mode == ViewMode::CityUnderground).then(|| cavern_life::CavernLife::spawn(engine)),
        }
    }

    pub fn clear(&mut self, engine: &mut blade_engine::Engine) {
        for vis in self.visuals.values() {
            vis.rig.remove(engine);
        }
        self.visuals.clear();
        self.pending_hits.clear();
        self.impact_flashes.clear();
        self.punch_t = 0.0;
        self.at_field_pulse.clear();
        self.at_field_break.clear();
        self.core_pulse.clear();
        self.fx.clear(engine);
        if let Some(mut t) = self.traffic.take() {
            t.clear(engine);
        }
        if let Some(mut life) = self.life.take() {
            life.clear(engine);
        }
        for h in self.stage_handles.drain(..) {
            engine.remove_object(h);
        }
        if let Some(mut sky) = self.skyline.take() {
            sky.clear(engine);
        }
        for h in self.light_handles.drain(..) {
            engine.remove_light(h);
        }
    }

    /// Begin an attack with wind-up. Hit reaction is deferred until the strike lands.
    /// Returns total presentation seconds (telegraph + strike) for timers.
    pub fn play_attack(
        &mut self,
        id: u32,
        toward: Vec3,
        profile: AttackAnim,
        hit_target: Option<u32>,
    ) -> f32 {
        self.play_attack_ex(id, toward, profile, hit_target, false, false)
    }

    /// Like [`play_attack`], but when `at_field` the deferred contact is a cyan
    /// deflect (and optional shatter) instead of a Hit reaction + sodium punch.
    pub fn play_attack_ex(
        &mut self,
        id: u32,
        toward: Vec3,
        profile: AttackAnim,
        hit_target: Option<u32>,
        at_field: bool,
        shattered: bool,
    ) -> f32 {
        let mut strike_dir = Vec3::Z;
        let mut attacker_kind = None;
        if let Some(v) = self.visuals.get_mut(&id) {
            if v.death_locked {
                return 0.0;
            }
            attacker_kind = v.alien;
            let dir = Vec3::new(toward.x, 0.0, toward.z);
            v.punch_dir = if dir.length_squared() > 1e-4 {
                dir.normalize()
            } else {
                Vec3::Z
            };
            strike_dir = v.punch_dir;
            v.telegraph_duration = profile.telegraph.max(0.01);
            v.telegraph = profile.telegraph;
            v.punch_duration = profile.strike.max(0.01);
            v.punch = 0.0;
            v.lunge_amp = profile.lunge;
            v.punch_anim_speed = profile.anim_speed;
            v.hit = 0.0;
            // Wind-up holds Idle (lean is positional); Punch starts when telegraph ends.
            set_clip(v, MechClip::Idle);
        }
        if let (Some(tid), Some(kind)) = (hit_target, attacker_kind) {
            let ends = self.visuals.get(&id).map(|v| v.pos).zip(self.visuals.get(&tid).map(|v| v.pos));
            if let Some((from, to)) = ends {
                self.fx.windup(id, from, to, kind, profile.telegraph);
            }
        }
        if let Some(tid) = hit_target {
            self.pending_hits.push(PendingHit {
                target_id: tid,
                delay: profile.telegraph,
                duration: profile.hit_duration,
                dir: strike_dir,
                at_field,
                shattered,
                attacker_kind,
            });
        }
        profile.total()
    }

    pub fn play_hit(
        &mut self,
        id: u32,
        duration: f32,
        dir: Vec3,
    ) {
        if let Some(v) = self.visuals.get_mut(&id) {
            if v.death_locked || v.clip == MechClip::Death {
                return;
            }
            v.hit = duration.max(0.1);
            v.hit_duration = duration.max(0.1);
            if dir.length_squared() > 1e-4 {
                v.hit_dir = dir.normalize();
            }
            set_clip(v, MechClip::Hit);
        }
    }

    /// Flash + camera punch at the contact point. Fires even if the target is already a wreck.
    fn spawn_impact(&mut self, target_id: u32, dir: Vec3, kind: Option<AlienKind>) {
        let pos = self
            .visuals
            .get(&target_id)
            .map(|v| v.pos + Vec3::Y * chest_height(v.alien))
            .unwrap_or(Vec3::Y * 2.2);
        self.impact_flashes.push(ImpactFlash {
            pos,
            t: IMPACT_FLASH_SECS,
            duration: IMPACT_FLASH_SECS,
            dir,
            at_field: false,
            shattered: false,
            kind,
        });
        self.punch_t = self.punch_t.max(IMPACT_PUNCH_SECS);
    }

    /// Cyan AT Field deflect flash + ring pulse (no camera punch).
    /// Shatter is longer/brighter and leaves a broken-cage remnant so absorb vs break reads.
    pub fn spawn_at_field_fx(&mut self, target_id: u32, shattered: bool) {
        let pos = self
            .visuals
            .get(&target_id)
            .map(|v| v.pos + Vec3::Y * chest_height(v.alien))
            .unwrap_or(Vec3::Y * 2.2);
        let dur = if shattered { 0.72 } else { 0.38 };
        self.impact_flashes.push(ImpactFlash {
            pos,
            t: dur,
            duration: dur,
            dir: Vec3::Y,
            at_field: true,
            shattered,
            kind: None,
        });
        let pulse = if shattered { 0.85 } else { 0.45 };
        self.at_field_pulse
            .entry(target_id)
            .and_modify(|t| *t = (*t).max(pulse))
            .or_insert(pulse);
        if shattered {
            self.at_field_break
                .entry(target_id)
                .and_modify(|t| *t = (*t).max(0.85))
                .or_insert(0.85);
        }
    }

    /// Brief weak-point flash on an Angel (high-sync pattern sight).
    pub fn spawn_core_flash(&mut self, target_id: u32) {
        self.core_pulse
            .entry(target_id)
            .and_modify(|t| *t = (*t).max(CORE_FLASH_SECS))
            .or_insert(CORE_FLASH_SECS);
        let kind = self.visuals.get(&target_id).and_then(|v| v.alien);
        let pos = self
            .visuals
            .get(&target_id)
            .map(|v| angel_core_point(v.pos, v.yaw, kind))
            .unwrap_or(Vec3::Y * angel_core_height(kind));
        self.impact_flashes.push(ImpactFlash {
            pos,
            t: CORE_FLASH_SECS,
            duration: CORE_FLASH_SECS,
            dir: Vec3::Y,
            at_field: false,
            shattered: false,
            kind,
        });
    }

    /// Sharper core-crack when a high-sync strike lands on a visible Angel core.
    pub fn spawn_core_crack(&mut self, target_id: u32) {
        self.core_pulse
            .entry(target_id)
            .and_modify(|t| *t = (*t).max(CORE_CRACK_SECS))
            .or_insert(CORE_CRACK_SECS);
        let kind = self.visuals.get(&target_id).and_then(|v| v.alien);
        let pos = self
            .visuals
            .get(&target_id)
            .map(|v| angel_core_point(v.pos, v.yaw, kind))
            .unwrap_or(Vec3::Y * angel_core_height(kind));
        self.impact_flashes.push(ImpactFlash {
            pos,
            t: CORE_CRACK_SECS,
            duration: CORE_CRACK_SECS,
            dir: Vec3::Y,
            at_field: false,
            shattered: false,
            kind,
        });
        // Extra camera kick — crack should feel sharper than a telegraph flash.
        self.punch_t = self.punch_t.max(IMPACT_PUNCH_SECS * 1.35);
    }

    /// Base of the Angel death cross while one is on screen.
    pub fn cross_pos(&self) -> Option<Vec3> {
        self.fx.cross_pos()
    }

    /// Seconds the death cross has been up.
    pub fn cross_age(&self) -> f32 {
        self.fx.cross_age()
    }

    /// Face standing crosses square to a camera looking along 'fwd'.
    pub fn face_crosses(&mut self, fwd: Vec3) {
        self.fx.face_crosses(fwd);
    }

    pub fn needs_debris_camera(&self, mission: &Mission) -> bool {
        self.kind == ViewMode::Battle && self.fx.needs_debris_camera(mission)
    }

    pub fn set_debris_camera(&mut self, cam: &blade_engine::FrameCamera, aspect: f32, hud_frac: f32) {
        self.fx.set_debris_camera(cam, aspect, hud_frac);
    }

    pub fn camera_punch(&self) -> f32 {
        self.punch_t
    }

    /// Street lamps / hangar fixtures + a brief impact flash.
    ///
    /// Blade tip keeps local lights as handle-owned `LocalLight` entries
    /// (color is unit RGB, intensity is radiant peak). We rebuild the set
    /// each frame so punch/telegraph flashes stay in sync with anims.
    pub fn sync_lights(&mut self, engine: &mut blade_engine::Engine, mission: &Mission) {
        let mut lights: Vec<blade_render::LocalLight> = Vec::new();
        let push = |lights: &mut Vec<blade_render::LocalLight>,
                    pos: [f32; 3],
                    color: [f32; 3],
                    intensity: f32,
                    range: f32| {
            if lights.len() >= blade_render::MAX_LOCAL_LIGHTS {
                return;
            }
            lights.push(blade_render::LocalLight {
                position: pos.into(),
                color: color.into(),
                intensity,
                range,
                angular: blade_render::LightAngularProfile::Omnidirectional,
            });
        };

        match self.kind {
            ViewMode::CityUnderground => {
                // Warm sunlight-collector key pouring down from the ceiling vault onto NERV HQ.
                push(&mut lights, [4.0, 42.0, 12.0], [1.0, 0.88, 0.66], 2800.0, 95.0);
                // Cool subterranean cavern fill over the forest shoreline & lake.
                push(&mut lights, [-28.0, 26.0, -20.0], [0.55, 0.80, 1.0], 1400.0, 85.0);
                // Warm amber industrial accents at the NERV Pyramid apex & Eva launch shafts.
                for pos in [
                    [4.0, 21.0, 12.0],
                    [30.0, 18.0, 34.0],
                    [-20.0, 18.0, 36.0],
                    [32.0, 18.0, -4.0],
                ] {
                    push(&mut lights, pos, [1.0, 0.64, 0.28], 750.0, 42.0);
                }
                // Warm flood riding with the launching Eva, on the camera side
                // of the south-east shaft, so the body reads instead of the rim.
                if let Some(life) = self.life.as_ref() {
                    let p = life.flood();
                    push(&mut lights, [p.x, p.y, p.z], [1.0, 0.88, 0.72], 900.0, 16.0);
                }
            }
            ViewMode::CitySurface | ViewMode::Battle => {
                // Warm sodium + cool neon accents. Budget: 2 sodium + 1 neon
                // so punch/telegraph/wreck/AT-Field still fit under MAX=8.
                // Only mech (sodium-language) impacts kick the street lamps —
                // Angel hits keep their own magenta/crimson ground flash.
                let kick = self
                    .impact_flashes
                    .iter()
                    .filter(|f| strike_palette(f.kind).sodium_kick)
                    .map(|f| impact_envelope(f.t, f.duration))
                    .fold(0.0f32, f32::max);
                // Warmer street lamps — more orange, less yellow-white wash.
                // Surface keeps a wide, hot lobe so lavapipe reads pools from
                // the overview. Battle sits inside that lobe, so the same 980
                // flood was bleaching nearby walls and pale armor plates.
                let sodium = [1.0, 0.32, 0.04];
                let battle = self.kind == ViewMode::Battle;
                let sodium_i = if battle { 420.0 } else { 980.0 } * (1.0 + 2.8 * kick);
                let sodium_r = if battle { 10.5 } else { 18.0 } + (if battle { 3.0 } else { 5.0 }) * kick;
                for &(x, z) in &SODIUM_CELLS {
                    let p = cell_to_world(IVec2::new(x, z));
                    push(&mut lights, [p.x, 1.95, p.z], sodium, sodium_i, sodium_r);
                }
                let neon_i = if battle { 70.0 } else { 420.0 } * (1.0 + 1.3 * kick);
                let neon_r = if battle { 6.0 } else { 14.0 } + (if battle { 1.5 } else { 3.0 }) * kick;
                for &(x, z, color) in &NEON_LIGHTS {
                    let p = cell_to_world(IVec2::new(x, z));
                    // Raise neon slightly so façades catch a cool wash.
                    push(&mut lights, [p.x, 2.55, p.z], color, neon_i, neon_r);
                }
            }
        }

        if self.kind == ViewMode::Battle {
            // Impact pulse first so it wins a slot under the 8-light cap;
            // the cross blast comes right after it.

            for flash in &self.impact_flashes {
                let k = impact_envelope(flash.t, flash.duration);
                let p = flash.pos + flash.dir * 0.2;
                // Low, wide — lavapipe reads ground pools better than high points.
                let pal = strike_palette(flash.kind);
                let (color, intensity, range) = if flash.at_field {
                    ([0.35, 0.85, 1.35], 950.0 * k, 10.0)
                } else {
                    (pal.light, pal.light_i * k, pal.light_r)
                };
                push(&mut lights, [p.x, 0.55, p.z], color, intensity, range);
            }
            for (p, c, i, r) in self.fx.lights() {
                push(&mut lights, p, c, i, r);
            }
            // Idle AT Field aura while charges remain (player + Mass).
            for mech in &mission.mechs {
                if mech.destroyed || mech.at_field == 0 {
                    continue;
                }
                let Some(vis) = self.visuals.get(&mech.id) else {
                    continue;
                };
                let pulse = self
                    .at_field_pulse
                    .get(&mech.id)
                    .copied()
                    .unwrap_or(0.0);
                let boost = 1.0 + 2.4 * (pulse / 0.7).clamp(0.0, 1.0);
                // Dim idle cage — a 55-nit cyan point on the torso was
                // bleaching team colors off the plates (then Reinhard
                // crushed them toward white). Flare still pops on a deflect.
                push(
                    &mut lights,
                    [vis.pos.x, 1.85, vis.pos.z],
                    [0.25, 0.75, 1.2],
                    14.0 * boost,
                    4.2,
                );
            }
            // High-sync core flashes / cracks — tight, bright (wins a slot after impact).
            for (&id, &remain) in &self.core_pulse {
                let Some(vis) = self.visuals.get(&id) else {
                    continue;
                };
                let k = (remain / CORE_CRACK_SECS).clamp(0.0, 1.0);
                let pal = strike_palette(vis.alien);
                let core_at = angel_core_point(vis.pos, vis.yaw, vis.alien);
                // Crack (longer remain) reads hotter; telegraph flash is milder.
                let hot = if remain > CORE_FLASH_SECS { 780.0 } else { 420.0 };
                let range = if remain > CORE_FLASH_SECS { 5.6 } else { 4.2 };
                push(
                    &mut lights,
                    [core_at.x, core_at.y, core_at.z],
                    pal.telegraph,
                    hot * k * k,
                    range,
                );
            }
            for vis in self.visuals.values() {
                if vis.punch > 0.0 {
                    let pal = strike_palette(vis.alien);
                    let flash = vis.pos + Vec3::Y * chest_height(vis.alien) + vis.punch_dir * 0.8;
                    let k = (vis.punch / vis.punch_duration.max(0.01)).clamp(0.0, 1.0);
                    push(
                        &mut lights,
                        flash.into(),
                        pal.punch,
                        pal.punch_i * k,
                        6.0,
                    );
                }
            }
            for vis in self.visuals.values() {
                if vis.telegraph > 0.0 {
                    let pal = strike_palette(vis.alien);
                    let k = (vis.telegraph / vis.telegraph_duration.max(0.01)).clamp(0.0, 1.0);
                    // Charge glow builds as wind-up completes (k goes 1→0).
                    let build = 1.0 - k;
                    let glow =
                        vis.pos + Vec3::Y * pal.telegraph_height - vis.punch_dir * 0.35;
                    push(
                        &mut lights,
                        glow.into(),
                        pal.telegraph,
                        pal.telegraph_i * build,
                        pal.telegraph_r,
                    );
                }
            }
            for mech in &mission.mechs {
                if mech.destroyed {
                    let p = cell_to_world(mech.position);
                    push(&mut lights, [p.x, 0.6, p.z], [1.0, 0.28, 0.1], 18.0, 4.0);
                }
            }
        }

        // Clock for the shader's window flicker: a far-away light whose
        // intensity carries the time. It only takes a spare slot after every
        // real light, never one a real light needs; the shader reads it from
        // the last slot.
        if lights.len() < blade_render::MAX_LOCAL_LIGHTS {
            push(&mut lights, [0.0, -4000.0, 0.0], [1.0, 0.0, 0.0], self.fx.clock(), 0.01);
        }

        // Reuse handles when the count is stable; otherwise recreate.
        if self.light_handles.len() == lights.len() {
            for (handle, light) in self.light_handles.iter().zip(lights.iter()) {
                engine.set_light(*handle, *light);
            }
        } else {
            for h in self.light_handles.drain(..) {
                engine.remove_light(h);
            }
            for light in lights {
                self.light_handles.push(engine.add_light(light));
            }
        }
    }

    /// Lerp mechs toward grid cells, bob while walking, telegraph lean + lunge on attack.
    pub fn tick(
        &mut self,
        engine: &mut blade_engine::Engine,
        mission: &Mission,
        selected: u32,
        dt: f32,
    ) {
        if let Some(sky) = self.skyline.as_mut() {
            sky.tick(engine, dt);
        }
        self.fx.tick(engine, mission, &mut self.visuals, self.kind == ViewMode::Battle, dt);
        if let Some(t) = self.traffic.as_mut() {
            let (blockers, hot) = traffic::inputs(mission, &self.visuals, &self.impact_flashes, self.kind == ViewMode::Battle);
            t.tick(engine, dt, &blockers, &hot);
        }
        if let Some(life) = self.life.as_mut() {
            life.tick(engine);
        }
        if self.kind != ViewMode::Battle {
            return;
        }

        // Deferred hit reactions + impact VFX land when the strike starts.
        let mut due = Vec::new();
        self.pending_hits.retain_mut(|ph| {
            ph.delay -= dt;
            if ph.delay <= 0.0 {
                due.push((ph.target_id, ph.duration, ph.dir, ph.at_field, ph.shattered, ph.attacker_kind));
                false
            } else {
                true
            }
        });
        for (tid, dur, dir, at_field, shattered, kind) in due {
            if at_field {
                self.spawn_at_field_fx(tid, shattered);
                self.fx.block(tid, dir, shattered, &self.visuals);
            } else {
                self.play_hit(tid, dur, dir);
                self.spawn_impact(tid, dir, kind);
                self.fx.hit(tid, dir, mission, &self.visuals);
            }
        }

        self.punch_t = (self.punch_t - dt).max(0.0);
        for flash in &mut self.impact_flashes {
            flash.t = (flash.t - dt).max(0.0);
        }
        self.impact_flashes.retain(|f| f.t > 0.0);
        for t in self.at_field_pulse.values_mut() {
            *t = (*t - dt).max(0.0);
        }
        self.at_field_pulse.retain(|_, t| *t > 0.0);
        for t in self.at_field_break.values_mut() {
            *t = (*t - dt).max(0.0);
        }
        self.at_field_break.retain(|_, t| *t > 0.0);
        for t in self.core_pulse.values_mut() {
            *t = (*t - dt).max(0.0);
        }
        self.core_pulse.retain(|_, t| *t > 0.0);
        // A wreck collapses when the killing blow lands, not when it is dealt.
        let incoming: Vec<u32> = self.pending_hits.iter().map(|p| p.target_id).collect();
        let kill_rim = self.fx.cross_pos().is_some();

        for mech in &mission.mechs {
            let Some(vis) = self.visuals.get_mut(&mech.id) else {
                continue;
            };
            // Wrecks stay on the tile — a slight slump, not a fall-through.
            let target = if mech.destroyed {
                cell_to_world(mech.position) + Vec3::Y * -0.18
            } else {
                cell_to_world(mech.position)
            };
            let to_target = target - vis.pos;
            let dist = to_target.length();
            // Eased walk: accelerate, cruise, then brake so the feet arrive
            // as the unit does. Wrecks just sink at a gentler pace.
            let prev_speed = vis.speed;
            if dist > 0.02 {
                let (cruise, accel, brake) = if mech.destroyed { (5.0, 30.0, 30.0) } else { (WALK_SPEED, WALK_ACCEL, WALK_BRAKE) };
                let allowed = (2.0 * brake * dist).sqrt().min(cruise);
                vis.speed = (vis.speed + accel * dt).min(allowed).max(0.6_f32.min(allowed));
                let step = (vis.speed * dt).min(dist);
                vis.pos += to_target / dist * step;
                if !mech.destroyed {
                    vis.bob += step * WALK_PHASE_PER_UNIT;
                }
            } else {
                vis.pos = target;
                vis.speed = 0.0;
            }
            let accel_now = if dt > 1e-4 { (vis.speed - prev_speed) / dt } else { 0.0 };
            vis.lean += ((accel_now / WALK_ACCEL).clamp(-1.0, 1.0) - vis.lean) * (1.0 - (-8.0 * dt).exp());

            // Critically damped turn: eases in and out instead of a snap.
            let want_yaw = mech.facing.yaw();
            let mut dy = want_yaw - vis.yaw;
            while dy > std::f32::consts::PI {
                dy -= std::f32::consts::TAU;
            }
            while dy < -std::f32::consts::PI {
                dy += std::f32::consts::TAU;
            }
            if !vis.death_locked {
                let (rest, vel) = damp_step(-dy, vis.yaw_vel, 0.16, dt);
                vis.yaw += dy + rest;
                vis.yaw_vel = vel;
            }

            // Telegraph → strike transition.
            if vis.telegraph > 0.0 {
                vis.telegraph = (vis.telegraph - dt).max(0.0);
                if vis.telegraph <= 0.0 && !vis.death_locked {
                    vis.punch = vis.punch_duration;
                    set_clip(vis, MechClip::Punch);
                }
            } else if vis.punch > 0.0 {
                vis.punch = (vis.punch - dt).max(0.0);
            }
            if vis.hit > 0.0 {
                vis.hit = (vis.hit - dt).max(0.0);
            }

            // Wind-up eases back; the strike eases out of that pose into the
            // lunge and then recovers, so there is no pop at the hand-over.
            let rear = -vis.lunge_amp * 0.35;
            let lean = if vis.telegraph > 0.0 {
                let t = 1.0 - (vis.telegraph / vis.telegraph_duration.max(0.01));
                rear * smooth01(t)
            } else if vis.punch > 0.0 {
                let t = (1.0 - vis.punch / vis.punch_duration.max(0.01)).clamp(0.0, 1.0);
                if t < 0.4 {
                    rear + (vis.lunge_amp - rear) * smooth01(t / 0.4)
                } else {
                    vis.lunge_amp * (1.0 - smooth01((t - 0.4) / 0.6))
                }
            } else {
                0.0
            };
            let knock = if vis.hit > 0.0 {
                vis.hit_dir * (0.28 * impact_envelope(vis.hit, vis.hit_duration))
            } else {
                Vec3::ZERO
            };
            let pos = vis.pos + vis.punch_dir * lean + knock;
            vis.t += dt;
            let walking = if mech.destroyed { 0.0 } else { (vis.speed / (WALK_SPEED * 0.55)).min(1.0) };
            vis.moving += (walking - vis.moving) * (1.0 - (-14.0 * dt).exp());
            let anim = crate::procgen::units::Anim {
                t: vis.t,
                walk: vis.bob,
                moving: vis.moving,
                lean: vis.lean,
                wind: if vis.telegraph > 0.0 { 1.0 - vis.telegraph / vis.telegraph_duration.max(0.01) } else { 0.0 },
                strike: if vis.punch > 0.0 { 1.0 - vis.punch / vis.punch_duration.max(0.01) } else { -1.0 },
                hit: if vis.hit > 0.0 { impact_envelope(vis.hit, vis.hit_duration) } else { 0.0 },
                dead: if vis.death_locked { (vis.death_age / 1.1).min(1.0) } else { 0.0 },
            };
            vis.rig.update(engine, pos, vis.yaw, &anim);

            let pulse = if mech.id == selected && !mech.destroyed {
                1.0 + 0.08 * (vis.bob * 0.35).sin().abs()
            } else {
                1.0
            };
            let mut tint = mech_tint(mech, pulse);
            if !mech.destroyed {
                let flare = self
                    .at_field_pulse
                    .get(&mech.id)
                    .map(|t| (*t / 0.85).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                let breaking = self
                    .at_field_break
                    .get(&mech.id)
                    .map(|t| (*t / 0.85).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                if mech.at_field > 0 {
                    // Subtle cyan sheen while the cage is up. The previous
                    // additive lift pushed plates toward white under Reinhard,
                    // so team colors only read in the HUD.
                    tint[0] = (tint[0] * 0.98 + 0.01 + 0.18 * flare).min(1.8);
                    tint[1] = (tint[1] * 0.99 + 0.03 + 0.28 * flare).min(2.0);
                    tint[2] = (tint[2] * 1.00 + 0.06 + 0.40 * flare).min(2.2);
                } else if breaking > 0.0 {
                    // White-cyan pop as the cage shatters (charges already spent).
                    tint[0] = (tint[0] + 1.1 * breaking).min(3.2);
                    tint[1] = (tint[1] + 1.6 * breaking).min(3.8);
                    tint[2] = (tint[2] + 2.2 * breaking).min(4.5);
                }
            }
            if vis.telegraph > 0.0 {
                let build = 1.0 - (vis.telegraph / vis.telegraph_duration.max(0.01));
                let tb = strike_palette(vis.alien).tint_build;
                tint[0] = (tint[0] + tb[0] * build).min(2.8);
                tint[1] = (tint[1] + tb[1] * build).min(2.6);
                tint[2] = (tint[2] + tb[2] * build).min(3.2);
            }
            if vis.hit > 0.0 {
                // Hot white-orange pop so the beat reads under lavapipe.
                let flash = impact_envelope(vis.hit, vis.hit_duration);
                tint[0] = (tint[0] + 3.2 * flash).min(5.0);
                tint[1] = (tint[1] + 2.4 * flash).min(4.4);
                tint[2] = (tint[2] + 1.1 * flash).min(3.2);
            }
            // Kill shot: tag the player Evas so their outline turns into a rim.
            if kill_rim && mech.team == Team::Player && mech.alien.is_none() {
                tint[3] = 0.85;
            }
            vis.rig.tint(engine, tint);

            if mech.destroyed && (vis.death_locked || !incoming.contains(&mech.id)) {
                if !vis.death_locked {
                    vis.death_locked = true;
                    vis.death_age = 0.0;
                    vis.death_frozen = false;
                    vis.telegraph = 0.0;
                    vis.punch = 0.0;
                    vis.hit = 0.0;
                    set_clip(vis, MechClip::Death);
                } else {
                    vis.death_age += dt;
                    // Freeze on the fallen pose so the clip cannot restart or idle-pop.
                    if !vis.death_frozen && vis.death_age >= 1.15 {
                        freeze_clip(vis);
                        vis.death_frozen = true;
                    }
                }
                continue;
            }

            let want = if vis.telegraph > 0.0 {
                MechClip::Idle
            } else if vis.punch > 0.0 {
                MechClip::Punch
            } else if vis.hit > 0.0 {
                MechClip::Hit
            } else if dist > 0.08 {
                MechClip::Walk
            } else {
                MechClip::Idle
            };
            if matches!(want, MechClip::Punch) {
                // Punch already started with the right speed at telegraph end.
            } else {
                set_clip(vis, want);
            }
        }

        draw_tactical_overlay(engine, mission, selected);
        draw_at_field_rings(engine, mission, &self.visuals, &self.at_field_pulse, &self.at_field_break);
        let see_cores = mission
            .mech(selected)
            .and_then(|m| m.pilot_id)
            .and_then(|id| mission.pilot(id))
            .map(|p| p.can_see_core())
            .unwrap_or(false);
        draw_angel_silhouettes(engine, mission, &self.visuals, &self.core_pulse, see_cores);
        draw_impact_sparks(engine, &self.impact_flashes);
    }
}

fn draw_tactical_overlay(engine: &mut blade_engine::Engine, mission: &Mission, selected: u32) {
    let Some(mech) = mission.mech(selected) else {
        return;
    };
    if mech.destroyed || !matches!(mission.phase, crate::combat::TurnPhase::Player) {
        return;
    }

    let mut lines = Vec::new();
    let y = 0.04;
    let half = CELL * 0.46;

    let push_quad = |lines: &mut Vec<blade_render::DebugLine>, c: Vec3, color: u32| {
        let pts = [
            [c.x - half, y, c.z - half],
            [c.x + half, y, c.z - half],
            [c.x + half, y, c.z + half],
            [c.x - half, y, c.z + half],
        ];
        for i in 0..4 {
            lines.push(blade_render::DebugLine {
                a: blade_render::DebugPoint {
                    pos: pts[i],
                    color,
                },
                b: blade_render::DebugPoint {
                    pos: pts[(i + 1) % 4],
                    color,
                },
            });
        }
    };

    // Movement tiles
    if mech.can_move() {
        for dir in [Facing::North, Facing::East, Facing::South, Facing::West] {
            let to = mech.position + dir.delta();
            if mission.grid.in_bounds(to) && !mission.occupied(to, Some(mech.id)) {
                push_quad(&mut lines, cell_to_world(to), 0x88_FF_CC_44);
            }
        }
    }

    // Attack range ring on enemies
    let range = mech.attack_range();
    for other in mission.living_mechs(Team::Enemy) {
        let color = if crate::combat::Grid::manhattan(mech.position, other.position) <= range {
            0xFF_66_55_AA
        } else {
            0x88_44_33_55
        };
        push_quad(&mut lines, cell_to_world(other.position), color);
    }

    // Facing arrow
    let origin = cell_to_world(mech.position) + Vec3::Y * 0.15;
    let fwd = Vec3::new(mech.facing.delta().x as f32, 0.0, mech.facing.delta().y as f32);
    let tip = origin + fwd * 1.15;
    lines.push(blade_render::DebugLine {
        a: blade_render::DebugPoint {
            pos: origin.into(),
            color: 0xFF_EE_88_FF,
        },
        b: blade_render::DebugPoint {
            pos: tip.into(),
            color: 0xFF_EE_88_FF,
        },
    });

    engine.add_debug_lines(&lines);
}

fn draw_impact_sparks(engine: &mut blade_engine::Engine, flashes: &[ImpactFlash]) {
    if flashes.is_empty() {
        return;
    }
    let mut lines = Vec::new();
    for flash in flashes {
        let k = impact_envelope(flash.t, flash.duration);
        if k < 0.04 {
            continue;
        }
        let pal = strike_palette(flash.kind);
        let (ray_color, tip_a, tip_b, rays) = if flash.at_field {
            if flash.shattered {
                // Bright white-cyan burst — unmistakable vs soft absorb.
                (0xFF_EE_FF_FFu32, 0xFF_FF_FF_FFu32, 0xFF_55_CC_FFu32, 22)
            } else {
                (0xFF_66_EE_FFu32, 0xFF_AA_FF_FFu32, 0xFF_33_99_FFu32, 14)
            }
        } else {
            (
                pal.spark_ray,
                pal.spark_a,
                pal.spark_b,
                match flash.kind {
                    Some(AlienKind::Mass) => 12,
                    Some(AlienKind::Splinter) => 14,
                    None => 10,
                },
            )
        };
        for i in 0..rays {
            let a = (i as f32) * std::f32::consts::TAU / rays as f32 + flash.t * 11.0;
            let lift = if i % 2 == 0 { 0.55 } else { 0.12 };
            let dir = Vec3::new(a.cos(), lift, a.sin());
            let len = if flash.at_field && flash.shattered {
                0.55 + 1.85 * k
            } else {
                0.35 + 1.15 * k
            };
            lines.push(blade_render::DebugLine {
                a: blade_render::DebugPoint {
                    pos: flash.pos.into(),
                    color: ray_color,
                },
                b: blade_render::DebugPoint {
                    pos: (flash.pos + dir * len).into(),
                    color: ray_color,
                },
            });
        }
        let across = flash.dir.cross(Vec3::Y).normalize_or_zero() * (0.75 * k);
        let along = flash.dir * (0.55 * k);
        for (d0, d1) in [
            (across, -across),
            (along, -along),
            (Vec3::Y * 0.55 * k, Vec3::Y * -0.12),
        ] {
            lines.push(blade_render::DebugLine {
                a: blade_render::DebugPoint {
                    pos: (flash.pos + d0).into(),
                    color: tip_a,
                },
                b: blade_render::DebugPoint {
                    pos: (flash.pos + d1).into(),
                    color: tip_b,
                },
            });
        }
    }
    engine.add_debug_lines(&lines);
}

/// Octagon AT Field cage around charged units; shatter remnant when breaking.
/// Charge count thickens the cage (Mass 2 = double ring); shatter opens gaps + expands.
fn draw_at_field_rings(
    engine: &mut blade_engine::Engine,
    mission: &Mission,
    visuals: &HashMap<u32, MechVisual>,
    pulses: &HashMap<u32, f32>,
    breaks: &HashMap<u32, f32>,
) {
    let mut lines = Vec::new();
    for mech in &mission.mechs {
        if mech.destroyed {
            continue;
        }
        let Some(vis) = visuals.get(&mech.id) else {
            continue;
        };
        let flare = pulses
            .get(&mech.id)
            .map(|t| (*t / 0.85).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let breaking = breaks
            .get(&mech.id)
            .map(|t| (*t / 0.85).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        let charged = mech.at_field > 0;
        if !charged && breaking <= 0.0 {
            continue;
        }

        let charges = mech.at_field.max(1);
        let radius = if breaking > 0.0 {
            1.2 + 0.95 * breaking
        } else {
            1.15 + 0.35 * flare + 0.06 * (charges as f32)
        };
        let y0 = 0.35;
        let y1 = if breaking > 0.0 {
            2.35 + 0.55 * breaking
        } else {
            2.15 + 0.4 * flare
        };
        let color = if breaking > 0.2 {
            0xFF_DD_FF_FF // white-cyan shatter
        } else if flare > 0.15 {
            0xFF_AA_FF_FF
        } else {
            0xFF_44_CC_EE
        };
        let sides = 8;
        // Intact cage: full rings. Shatter: skip every other edge (broken hex).
        let ring_ys: Vec<f32> = if charged && mech.at_field >= 2 {
            // Mass double-charge: denser cage reads as stronger field.
            vec![y0, y0 + (y1 - y0) * 0.33, y0 + (y1 - y0) * 0.66, y1]
        } else {
            vec![y0, (y0 + y1) * 0.5, y1]
        };
        for ring_y in ring_ys {
            for i in 0..sides {
                if breaking > 0.0 && i % 2 == 0 {
                    continue; // gaps = shattered plates
                }
                let a0 = (i as f32) * std::f32::consts::TAU / sides as f32;
                let a1 = ((i + 1) as f32) * std::f32::consts::TAU / sides as f32;
                // Shatter flings plate edges outward slightly.
                let kick = if breaking > 0.0 { 1.0 + 0.35 * breaking } else { 1.0 };
                let p0 = vis.pos + Vec3::new(a0.cos() * radius * kick, ring_y, a0.sin() * radius * kick);
                let p1 = vis.pos + Vec3::new(a1.cos() * radius * kick, ring_y, a1.sin() * radius * kick);
                lines.push(blade_render::DebugLine {
                    a: blade_render::DebugPoint {
                        pos: p0.into(),
                        color,
                    },
                    b: blade_render::DebugPoint {
                        pos: p1.into(),
                        color,
                    },
                });
            }
        }
        // Vertical struts so the cage reads under lavapipe.
        for i in 0..sides {
            if i % 2 != 0 {
                continue;
            }
            if breaking > 0.0 && i % 4 == 0 {
                continue;
            }
            let a = (i as f32) * std::f32::consts::TAU / sides as f32;
            let kick = if breaking > 0.0 { 1.0 + 0.25 * breaking } else { 1.0 };
            let p0 = vis.pos + Vec3::new(a.cos() * radius * kick, y0, a.sin() * radius * kick);
            let p1 = vis.pos + Vec3::new(a.cos() * radius * kick, y1, a.sin() * radius * kick);
            lines.push(blade_render::DebugLine {
                a: blade_render::DebugPoint {
                    pos: p0.into(),
                    color: if breaking > 0.0 {
                        0xFF_88_CC_EE
                    } else {
                        0xFF_33_AA_DD
                    },
                },
                b: blade_render::DebugPoint {
                    pos: p1.into(),
                    color,
                },
            });
        }
        // Charge pips floating above the cage (1 or 2 cyan ticks).
        if charged {
            let pip_y = y1 + 0.22;
            let pip_r = 0.22;
            for c in 0..mech.at_field {
                let ox = (c as f32 - (mech.at_field as f32 - 1.0) * 0.5) * 0.38;
                let c0 = vis.pos + Vec3::new(ox - pip_r, pip_y, 0.0);
                let c1 = vis.pos + Vec3::new(ox + pip_r, pip_y, 0.0);
                lines.push(blade_render::DebugLine {
                    a: blade_render::DebugPoint {
                        pos: c0.into(),
                        color: 0xFF_88_FF_FF,
                    },
                    b: blade_render::DebugPoint {
                        pos: c1.into(),
                        color: 0xFF_88_FF_FF,
                    },
                });
            }
        }
    }
    if !lines.is_empty() {
        engine.add_debug_lines(&lines);
    }
}

/// Chest-height weak point. Splinter sits higher (spindly); Mass is a low core.
pub fn angel_core_height(kind: Option<AlienKind>) -> f32 {
    // Matches the red core spheres in procgen/units.rs (rest pose).
    match kind {
        Some(AlienKind::Splinter) => 1.56,
        Some(AlienKind::Mass) => 2.66,
        None => 2.3,
    }
}

/// Mid-body height for hit sparks and strike flashes.
fn chest_height(kind: Option<AlienKind>) -> f32 {
    match kind {
        Some(AlienKind::Splinter) => 1.5,
        Some(AlienKind::Mass) => 2.4,
        None => 2.3,
    }
}

/// How far in front of the root the core / chest sits (unit-local +Z).
fn angel_core_forward(kind: Option<AlienKind>) -> f32 {
    match kind {
        Some(AlienKind::Splinter) => 2.8,
        Some(AlienKind::Mass) => 0.78,
        None => 0.3,
    }
}

/// World position of a unit's core (Angels) or chest (mechs).
fn angel_core_point(pos: Vec3, yaw: f32, kind: Option<AlienKind>) -> Vec3 {
    pos + Vec3::Y * angel_core_height(kind) + Quat::from_rotation_y(yaw) * Vec3::Z * angel_core_forward(kind)
}

/// Soft Angel silhouette without new art: Mass = wide crimson cage,
/// Splinter = tall magenta spines. Telegraph inflates the ring.
/// High-sync viewers get a faint core; `core_pulse` is the brief flash.
fn draw_angel_silhouettes(
    engine: &mut blade_engine::Engine,
    mission: &Mission,
    visuals: &HashMap<u32, MechVisual>,
    core_pulses: &HashMap<u32, f32>,
    see_cores: bool,
) {
    let mut lines = Vec::new();
    for mech in &mission.mechs {
        if mech.destroyed {
            continue;
        }
        let Some(kind) = mech.alien else {
            continue;
        };
        let Some(vis) = visuals.get(&mech.id) else {
            continue;
        };
        let pulse = core_pulses
            .get(&mech.id)
            .map(|t| (*t / CORE_CRACK_SECS).clamp(0.0, 1.0))
            .unwrap_or(0.0);
        if see_cores || pulse > 0.0 {
            push_angel_core(&mut lines, angel_core_point(vis.pos, vis.yaw, Some(kind)), kind, pulse, see_cores);
        }
    }
    if !lines.is_empty() {
        engine.add_debug_lines(&lines);
    }
}

/// Six-spoke weak-point star. Bright on pulse; faint while high-sync is selected.
fn push_angel_core(
    lines: &mut Vec<blade_render::DebugLine>,
    core: Vec3,
    kind: AlienKind,
    pulse: f32,
    see: bool,
) {
    let k = if pulse > 0.0 {
        0.40 + 0.60 * pulse
    } else if see {
        0.28
    } else {
        return;
    };
    let (color, radius) = match kind {
        AlienKind::Splinter => {
            let c = if pulse > 0.55 {
                0xFF_FF_FF_FF
            } else if pulse > 0.15 {
                0xFF_FF_EE_FF
            } else {
                0xFF_DD_88_FF
            };
            (c, 0.20 + 0.36 * pulse)
        }
        AlienKind::Mass => {
            let c = if pulse > 0.55 {
                0xFF_FF_EE_DD
            } else if pulse > 0.15 {
                0xFF_FF_CC_AA
            } else {
                0xFF_CC_66_44
            };
            (c, 0.26 + 0.40 * pulse)
        }
    };
    let spokes = if pulse > 0.55 { 8 } else { 6 };
    for i in 0..spokes {
        let a = (i as f32) * std::f32::consts::TAU / spokes as f32 + pulse * 2.4;
        let lift = if i % 2 == 0 { 0.22 } else { -0.10 };
        let dir = Vec3::new(a.cos(), lift, a.sin());
        let tip = core + dir * (radius * k);
        lines.push(blade_render::DebugLine {
            a: blade_render::DebugPoint {
                pos: core.into(),
                color,
            },
            b: blade_render::DebugPoint {
                pos: tip.into(),
                color,
            },
        });
    }
}

fn quat_identity() -> mint::Quaternion<f32> {
    mint::Quaternion {
        s: 1.0,
        v: [0.0, 0.0, 0.0].into(),
    }
}

/// G1 cel outline: a second, negatively scaled copy of the visual. The
/// Tokyo-3 raster.wgsl overlay reads the mirrored model matrix as the
/// inverted-hull flag: it un-mirrors the mesh, pushes it out along normals
/// by ~3 px, keeps back faces only and paints them ink. Same object, so
/// transform, tint and skeletal pose stay in lockstep with the base visual.
/// Blade's forward pass has no post hook / sampled depth, hence no
/// screen-space edge pass.
fn with_outline(visual: blade_engine::config::Visual) -> Vec<blade_engine::config::Visual> {
    let hull = blade_engine::config::Visual {
        model: visual.model.clone(),
        scale: -visual.scale,
        pos: visual.pos,
        rot: visual.rot,
        front_face: blade_engine::config::FrontFace::default(),
    };
    vec![visual, hull]
}

/// Flat ground tiles stay un-inked so the street does not become a grid.
fn wants_outline(model: &str) -> bool {
    !(model.contains("/road-") || model.contains("/tile-"))
}

fn add_static(
    engine: &mut blade_engine::Engine,
    name: impl Into<String>,
    model: &str,
    pos: [f32; 3],
    scale: f32,
) -> blade_engine::ObjectHandle {
    let visual = blade_engine::config::Visual {
        model: model.into(),
        scale,
        pos: [0.0; 3].into(),
        rot: [0.0; 3].into(),
        front_face: blade_engine::config::FrontFace::default(),
    };
    let visuals = if wants_outline(model) {
        with_outline(visual)
    } else {
        vec![visual]
    };
    engine.add_object(
        &blade_engine::config::Object {
            name: name.into(),
            visuals,
            colliders: vec![],
            additional_mass: None,
        },
        blade_engine::Transform {
            position: pos.into(),
            orientation: quat_identity(),
        },
        blade_engine::DynamicInput::Empty,
    )
}

fn spawn_surface_roads(
    engine: &mut blade_engine::Engine,
    width: i32,
    height: i32,
) -> Vec<blade_engine::ObjectHandle> {
    let mut handles = Vec::new();
    // Kenney road tiles are authored 1×1; CELL is 2. Scale to CELL so asphalt
    // covers the plaza. Darken + desaturate so sodium/neon/sky pop (less lilac).
    let plaza_tint = [0.09, 0.085, 0.08, 1.0];
    let sodium_pad = [2.4, 1.05, 0.16, 1.0];
    let cyan_pad = [0.55, 1.35, 1.55, 1.0];
    let magenta_pad = [1.55, 0.45, 1.25, 1.0];
    let road_scale = CELL; // 1×1 mesh → 2×2 cell cover
    for z in 0..height {
        for x in 0..width {
            let path = if (x + z) % 5 == 0 {
                "models/roads/road-crossroad.glb"
            } else if x % 2 == 0 {
                "models/roads/road-straight.glb"
            } else {
                "models/roads/road-crossing.glb"
            };
            let pos = cell_to_world(IVec2::new(x, z));
            let h = add_static(
                engine,
                format!("road-{x}-{z}"),
                path,
                [pos.x, -1.0, pos.z],
                road_scale,
            );
            let tint = if SODIUM_CELLS.iter().any(|&(lx, lz)| lx == x && lz == z) {
                sodium_pad
            } else if let Some((_, _, col)) = NEON_LIGHTS
                .iter()
                .find(|&&(lx, lz, _)| lx == x && lz == z)
            {
                if col[2] > col[0] {
                    cyan_pad
                } else {
                    magenta_pad
                }
            } else {
                plaza_tint
            };
            engine.set_color_tint(h, tint);
            handles.push(h);
        }
    }
    // Visual sodium fixtures (Kenney light-square is ~0.6m; scale up to street).
    for (i, &(x, z)) in SODIUM_CELLS.iter().enumerate() {
        let pos = cell_to_world(IVec2::new(x, z));
        let h = add_static(
            engine,
            format!("sodium-lamp-{i}"),
            "models/roads/light-square.glb",
            [pos.x, 0.0, pos.z],
            4.6,
        );
        engine.set_color_tint(h, [3.0, 1.15, 0.18, 1.0]);
        handles.push(h);
    }
    // Neon accent fixtures — same mesh, cool tint for anime night read.
    for (i, &(x, z, color)) in NEON_LIGHTS.iter().enumerate() {
        let pos = cell_to_world(IVec2::new(x, z));
        let h = add_static(
            engine,
            format!("neon-lamp-{i}"),
            "models/roads/light-square.glb",
            [pos.x, 0.05, pos.z],
            3.8,
        );
        engine.set_color_tint(h, [color[0] * 2.8, color[1] * 2.8, color[2] * 2.8, 1.0]);
        handles.push(h);
    }
    handles
}

/// Modular Geofront: pieces abut on edges, never share floor area (avoids Z-fight).
///
/// color_tint alpha marking an Angel for the shader overlay.
const ANGEL_TAG: f32 = 0.5;

fn mech_tint(mech: &Mech, pulse: f32) -> [f32; 4] {
    // Chromatic team colors at moderate gain. Quaternius pale albedo plus
    // a 0.14 gray emissive (untinted by Blade) and a hot dusk key were
    // Reinhard-crushing steel-blue / violet / crimson toward white.
    // Peaks stay under ~1.7; the shader now tints emissive to match.
    match mech.alien {
        // Alpha 0.5 tags Angels for raster.wgsl (light outline, not ink).
        Some(AlienKind::Mass) => [pulse, pulse, pulse, ANGEL_TAG],
        Some(AlienKind::Splinter) => [pulse, pulse, pulse, ANGEL_TAG],
        None => match mech.team {
            // Player Evas carry distinct per-unit Evangelion palettes in their
            // part materials (Coil: purple/lime, Bastion: white/cobalt/orange).
            Team::Player => [pulse, pulse, pulse, 1.0],
            Team::Enemy => [1.42 * pulse, 0.28, 0.16, 1.0],
        },
    }
}

/// Record the visual state-machine clip. The pose itself is computed from
/// the timers every frame; the clip is only bookkeeping (the rigs have no
/// skinned clips).
fn set_clip(vis: &mut MechVisual, clip: MechClip) {
    if vis.death_locked && clip != MechClip::Death {
        return;
    }
    vis.clip = clip;
}

fn freeze_clip(vis: &mut MechVisual) {
    vis.clip = MechClip::Death;
}

fn spawn_mech(engine: &mut blade_engine::Engine, mech: &Mech) -> MechVisual {
    let pos = cell_to_world(mech.position);
    let yaw = mech.facing.yaw();
    let rig = units::UnitRig::spawn(engine, units::kind_for(mech), &mech.name, pos, yaw);
    MechVisual {
        rig,
        t: mech.id as f32 * 1.7,
        moving: 0.0,
        alien: mech.alien,
        pos,
        yaw,
        yaw_vel: 0.0,
        speed: 0.0,
        lean: 0.0,
        bob: 0.0,
        telegraph: 0.0,
        telegraph_duration: 0.22,
        punch: 0.0,
        punch_duration: DEFAULT_STRIKE_SECS,
        lunge_amp: 0.55,
        punch_anim_speed: 1.15,
        hit: 0.0,
        hit_duration: 0.48,
        punch_dir: Vec3::Z,
        hit_dir: Vec3::Z,
        clip: MechClip::Idle,
        death_locked: false,
        death_age: 0.0,
        death_frozen: false,
    }
}

/// Ground speed cap, acceleration and braking of the eased walk (units/s, units/s^2).
const WALK_SPEED: f32 = 7.0;
const WALK_ACCEL: f32 = 26.0;
const WALK_BRAKE: f32 = 20.0;
/// Walk-cycle radians per world unit travelled (one step per grid cell).
const WALK_PHASE_PER_UNIT: f32 = 1.6;

fn smooth01(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// One critically damped spring step. 'change' is current minus target;
/// returns the new current-minus-target and the new velocity. smooth_time is
/// roughly the time to close most of the gap; stable for any dt.
fn damp_step(change: f32, vel: f32, smooth_time: f32, dt: f32) -> (f32, f32) {
    let omega = 2.0 / smooth_time.max(1e-3);
    let x = omega * dt;
    let k = 1.0 / (1.0 + x + 0.48 * x * x + 0.235 * x * x * x);
    let temp = (vel + omega * change) * dt;
    ((change + temp) * k, (vel - omega * temp) * k)
}

fn frame_camera(eye: Vec3, focus: Vec3, fov_y: f32, roll: f32) -> blade_engine::FrameCamera {
    let mut up = Vec3::Y;
    if roll != 0.0 {
        let fwd = (focus - eye).normalize_or_zero();
        let right0 = fwd.cross(Vec3::Y).normalize_or_zero();
        let up0 = right0.cross(fwd);
        let (s, c) = roll.sin_cos();
        up = up0 * c - right0 * s;
    }
    let view = Mat4::look_at_rh(eye, focus, up);
    let world = view.inverse();
    let (_, rot, trans) = world.to_scale_rotation_translation();
    let q: Quat = rot;
    blade_engine::FrameCamera {
        transform: blade_engine::Transform {
            position: trans.into(),
            orientation: mint::Quaternion {
                s: q.w,
                v: [q.x, q.y, q.z].into(),
            },
        },
        fov_y,
    }
}

/// Low hero camera. When `impact_t` is > 0 (seconds remaining),
/// pull into a tighter, more dramatic impact framing. `punch_t` is a
/// short extra kick at the moment the strike lands.
#[cfg(test)]
pub fn combat_camera(
    mission: &Mission,
    selected_player: u32,
    selected_enemy: u32,
    impact_t: f32,
    punch_t: f32,
) -> blade_engine::FrameCamera {
    combat_rig(mission, selected_player, selected_enemy, impact_t, punch_t, CamView::default()).frame()
}

/// The 3D area is the window minus the right-hand HUD panel, which overlays
/// the scene. The camera aims at the middle of the visible part.
#[derive(Clone, Copy, Debug)]
pub struct CamView {
    /// Window width / height.
    pub aspect: f32,
    /// Fraction of the window width covered by the HUD on the right.
    pub hud_frac: f32,
    /// 0..1 extra push toward the action during an attack cut-in.
    pub push_in: f32,
    /// Base of a standing Angel death cross: frame all of it.
    pub cross: Option<Vec3>,
    /// Seconds since that cross appeared.
    #[allow(dead_code)]
    pub cross_age: f32,
}

impl Default for CamView {
    fn default() -> Self {
        Self { aspect: 1100.0 / 720.0, hud_frac: 360.0 / 1100.0, push_in: 0.0, cross: None, cross_age: 0.0 }
    }
}

/// Eye, look-at point and field of view of a camera, before damping.
#[derive(Clone, Copy, Debug)]
pub struct CamRig {
    pub eye: Vec3,
    pub focus: Vec3,
    pub fov: f32,
    /// Turn about the view axis, radians (the kill shot stands the cross upright with it).
    pub roll: f32,
}

impl CamRig {
    pub fn frame(self) -> blade_engine::FrameCamera {
        frame_camera(self.eye, self.focus, self.fov, self.roll)
    }
}

/// World height the battle camera aims at: about mid-body for the tall
/// Evas and Angels (heads and cores stay in frame).
const CAM_FOCUS_Y: f32 = 2.3;

/// Pull a camera eye toward its focus until it sits inside the open street.
/// The fight grid is ringed by towers, so an eye inside the street rectangle
/// is never inside a wall and never has one between it and the units.
pub fn pull_into_street(focus: Vec3, eye: Vec3) -> Vec3 {
    let (lo, hi) = crate::procgen::skyline::street_bounds(STREET_CAM_MARGIN);
    let f = Vec2::new(focus.x.clamp(lo.x, hi.x), focus.z.clamp(lo.y, hi.y));
    let d = Vec2::new(eye.x, eye.z) - f;
    let mut t = 1.0_f32;
    for (dv, fv, l, h) in [(d.x, f.x, lo.x, hi.x), (d.y, f.y, lo.y, hi.y)] {
        if dv > 1e-5 {
            t = t.min((h - fv) / dv);
        } else if dv < -1e-5 {
            t = t.min((l - fv) / dv);
        }
    }
    let p = f + d * t.max(0.0);
    Vec3::new(p.x, eye.y, p.y)
}

const STREET_CAM_MARGIN: f32 = 1.6;

/// Street-lamp posts (sodium and neon fixtures), world xz.
fn lamp_posts() -> Vec<Vec2> {
    SODIUM_CELLS
        .iter()
        .copied()
        .chain(NEON_LIGHTS.iter().map(|&(x, z, _)| (x, z)))
        .map(|(x, z)| {
            let p = cell_to_world(IVec2::new(x, z));
            Vec2::new(p.x, p.z)
        })
        .collect()
}

/// True when a lamp post stands in the middle of the view from eye to focus.
fn lamp_in_the_way(eye: Vec3, focus: Vec3, lamps: &[Vec2]) -> bool {
    let to_f = Vec2::new(focus.x - eye.x, focus.z - eye.z);
    let reach = to_f.length();
    if reach < 1e-3 {
        return false;
    }
    let dir = to_f / reach;
    lamps.iter().any(|&l| {
        let d = l - Vec2::new(eye.x, eye.z);
        let along = d.dot(dir);
        // In front of the lens, nearer than the units, inside the central view cone.
        along > 0.3 && along < reach * 0.8 && d.perp_dot(dir).abs() < 0.42 * along.max(1.0) + 0.5
    })
}

/// Swing the eye around the focus until no lamp post blocks the middle of
/// the frame (small angles first, always back inside the street).
/// Height of the cross's tip.
const CROSS_TIP: f32 = 25.0;

/// Up-pitch cap of the two-shot, radians (22 deg).
const TWO_SHOT_PITCH: f32 = 0.384;
/// Half the horizontal field the two-shot keeps for the cross and both Evas, metres.
const TWO_SHOT_HALF_W: f32 = 7.0;

/// Low two-shot, the fallback when a kill finds no wide vantage at all:
/// from behind the Evas, looking at the cross. The cross is kept on the
/// optical axis horizontally and the up-pitch is capped at 22 degrees, so
/// its pillar stays upright on screen (an off-axis, steeply pitched view
/// splays it). Candidates are scored for both Evas in sight and in frame.
fn two_shot(c: Vec3, evas: &[Vec3], fallback: Vec3, view: &CamView) -> Option<CamRig> {
    let mid = evas.iter().copied().sum::<Vec3>() / evas.len() as f32;
    let mut back = Vec3::new(mid.x - c.x, 0.0, mid.z - c.z).normalize_or_zero();
    if back == Vec3::ZERO {
        back = fallback.normalize_or_zero();
    }
    let (lo, hi) = crate::procgen::skyline::street_bounds(STREET_CAM_MARGIN);
    let vis = (view.aspect * (1.0 - view.hud_frac)).max(0.5);
    let lamps = lamp_posts();
    let mut best: Option<(f32, Vec3, f32, f32)> = None;
    for i in 0..32 {
        let t = std::f32::consts::TAU * i as f32 / 32.0;
        let dir = Vec3::new(t.cos(), 0.0, t.sin());
        for r in [26.0f32, 22.0, 18.0, 15.0, 12.0] {
            // Walk out from the cross along 'dir' until the street edge.
            let mut e;
            let mut k = 1.0f32;
            for (dv, cv, l, h) in [(dir.x, c.x, lo.x, hi.x), (dir.z, c.z, lo.y, hi.y)] {
                if dv > 1e-5 {
                    k = k.min((h - cv) / (dv * r));
                } else if dv < -1e-5 {
                    k = k.min((l - cv) / (dv * r));
                }
            }
            e = c + dir * (r * k.clamp(0.0, 1.0));
            e.y = 2.6;
            let dc = Vec2::new(e.x - c.x, e.z - c.z).length();
            if dc < 9.0 {
                continue;
            }
            // Both Evas in sight (strict, pylons count), and both in front of
            // the lens and inside the horizontal field.
            let seen = skyline::evas_seen(e, evas);
            let fwd = Vec3::new(c.x - e.x, 0.0, c.z - e.z).normalize_or_zero();
            let right = fwd.cross(Vec3::Y);
            let half_w = (TWO_SHOT_HALF_W / dc).atan();
            let mut framed = 0.0f32;
            for u in evas {
                let rel = Vec3::new(u.x - e.x, 0.0, u.z - e.z);
                let depth = rel.dot(fwd);
                if depth > 1.5 && (rel.dot(right) / depth).abs().atan() < half_w {
                    framed += 1.0;
                }
            }
            // A lamp post in the middle of the view hides the cross base and
            // splits the Evas.
            let lamp = if lamp_in_the_way(e, c + Vec3::Y * 10.0, &lamps) { 60.0 } else { 0.0 };
            // The Evas should stand side by side, not one behind the other:
            // reward the smaller of their angular separations, up to 8 deg.
            let az: Vec<f32> = evas
                .iter()
                .map(|u| {
                    let rel = Vec3::new(u.x - e.x, 0.0, u.z - e.z);
                    rel.dot(right).atan2(rel.dot(fwd))
                })
                .collect();
            let mut sep = 1.0f32;
            for i in 0..az.len() {
                for j in i + 1..az.len() {
                    sep = sep.min((az[i] - az[j]).abs());
                }
            }
            let score = seen * 40.0 + framed * 30.0 + dc * 1.2 + dir.dot(back) * 10.0 - lamp + sep.min(0.14) / 0.14 * 45.0;
            if best.map_or(true, |(s, _, _, _)| score > s) {
                best = Some((score, e, seen, framed));
            }
        }
    }
    let Some((score, eye, seen, framed)) = best else {
        log::info!("two_shot: no street eye for cross {c:?}");
        return None;
    };
    let dc = Vec2::new(eye.x - c.x, eye.z - c.z).length().max(1.0);
    // Angles above and below level to the cross tip and to the ground.
    let up = ((CROSS_TIP - eye.y) / dc).atan();
    let down = (eye.y / dc).atan();
    let pitch = ((up - down) * 0.5).clamp(0.0, TWO_SHOT_PITCH);
    let half_v = (up - pitch).max(down + pitch) + 0.05;
    let half_h = (TWO_SHOT_HALF_W / dc).atan();
    // A little wider than the fit, so the tip clears the top edge and the
    // KILL panel.
    let fov = ((2.0 * half_v).max(2.0 * (half_h / vis).atan()) * 1.12).clamp(0.6, 2.1);
    let focus = Vec3::new(c.x, eye.y + dc * pitch.tan(), c.z);
    log::info!(
        "two_shot: cross {c:?} eye {eye:?} dist {dc:.1} pitch {:.1} deg fov {fov:.2} evas seen {seen:.2} framed {framed:.0} score {score:.0}",
        pitch.to_degrees()
    );
    Some(CamRig { eye, focus, fov, roll: 0.0 })
}

fn clear_of_lamps(focus: Vec3, eye: Vec3) -> Vec3 {
    let lamps = lamp_posts();
    if !lamp_in_the_way(eye, focus, &lamps) {
        return eye;
    }
    let off = eye - focus;
    for k in 1..=6 {
        let a = 0.2 * ((k + 1) / 2) as f32 * if k % 2 == 1 { 1.0 } else { -1.0 };
        let (s, c) = a.sin_cos();
        let swung = focus + Vec3::new(off.x * c - off.z * s, off.y, off.x * s + off.z * c);
        let cand = pull_into_street(focus, swung);
        if !lamp_in_the_way(cand, focus, &lamps) {
            return cand;
        }
    }
    eye
}

/// Critically damped follow for the battle camera (eye, look-at, fov), so a
/// new selection, a move or a target change glides instead of cutting. The
/// impact punch is layered on after the smoothing so it stays sharp.
#[derive(Clone, Default)]
pub struct CamSmoother {
    state: Option<(CamRig, Vec3, Vec3, f32)>,
}

fn smooth_damp_vec(cur: Vec3, goal: Vec3, vel: &mut Vec3, smooth_time: f32, dt: f32) -> Vec3 {
    let mut out = cur;
    let mut v = [vel.x, vel.y, vel.z];
    let (c, g) = ([cur.x, cur.y, cur.z], [goal.x, goal.y, goal.z]);
    let mut o = [0.0f32; 3];
    for i in 0..3 {
        let (e, nv) = damp_step(c[i] - g[i], v[i], smooth_time, dt);
        o[i] = g[i] + e;
        v[i] = nv;
    }
    out.x = o[0];
    out.y = o[1];
    out.z = o[2];
    *vel = Vec3::new(v[0], v[1], v[2]);
    out
}

impl CamSmoother {
    pub fn step(
        &mut self,
        mission: &Mission,
        selected_player: u32,
        selected_enemy: u32,
        impact_t: f32,
        punch_t: f32,
        view: CamView,
        dt: f32,
    ) -> blade_engine::FrameCamera {
        let base = combat_rig(mission, selected_player, selected_enemy, impact_t, 0.0, view);
        let full = combat_rig(mission, selected_player, selected_enemy, impact_t, punch_t, view);
        if view.cross.is_some() {
            // Kill: a hard cut to the level cross framing (no damped glide,
            // whose pitch on the way would shear the cross).
            self.state = Some((base, Vec3::ZERO, Vec3::ZERO, 0.0));
            return base.frame();
        }
        let (mut cur, mut v_eye, mut v_focus, mut v_fov) = self.state.unwrap_or((base, Vec3::ZERO, Vec3::ZERO, 0.0));
        let dt = dt.clamp(0.0, 0.25);
        cur.eye = smooth_damp_vec(cur.eye, base.eye, &mut v_eye, 0.5, dt);
        cur.focus = smooth_damp_vec(cur.focus, base.focus, &mut v_focus, 0.38, dt);
        let (e, nv) = damp_step(cur.fov - base.fov, v_fov, 0.4, dt);
        cur.fov = base.fov + e;
        v_fov = nv;
        cur.eye = pull_into_street(cur.focus, cur.eye);
        self.state = Some((cur, v_eye, v_focus, v_fov));
        // Punch kick: the difference between the punched and calm rigs.
        CamRig {
            eye: cur.eye + (full.eye - base.eye),
            focus: cur.focus + (full.focus - base.focus),
            fov: cur.fov + (full.fov - base.fov),
            roll: 0.0,
        }
        .frame()
    }
}

pub fn combat_rig(
    mission: &Mission,
    selected_player: u32,
    selected_enemy: u32,
    impact_t: f32,
    punch_t: f32,
    view: CamView,
) -> CamRig {
    let player = mission
        .mechs
        .iter()
        .find(|m| m.id == selected_player && !m.destroyed)
        .or_else(|| {
            mission
                .mechs
                .iter()
                .find(|m| m.team == Team::Player && !m.destroyed)
        });
    let enemy = mission
        .mechs
        .iter()
        .find(|m| m.id == selected_enemy && !m.destroyed)
        .or_else(|| {
            mission
                .mechs
                .iter()
                .find(|m| m.team == Team::Enemy && !m.destroyed)
        });

    // Frame every living mech (both Angels and both Evas). A two-shot on
    // the selected pair put the camera on Mass's side of the street and
    // left the crimson Angel off the right edge.
    let mut pts: Vec<Vec3> = mission
        .mechs
        .iter()
        .filter(|m| !m.destroyed)
        .map(|m| cell_to_world(m.position))
        .collect();
    if pts.is_empty() {
        pts.push(Vec3::new(6.0, 0.0, 7.0));
    }
    let n = pts.len() as f32;
    let center = pts.iter().copied().sum::<Vec3>() / n;

    let p = player
        .map(|m| cell_to_world(m.position))
        .unwrap_or(center);
    let e = enemy
        .map(|m| cell_to_world(m.position))
        .unwrap_or(center);
    let mut along = (e - p).normalize_or_zero();
    if along.length_squared() < 0.01 {
        along = Vec3::X;
    }
    let side = along.cross(Vec3::Y).normalize_or_zero();

    let focus = center + Vec3::Y * CAM_FOCUS_Y;
    let radius = pts
        .iter()
        .map(|q| Vec3::new(q.x - center.x, 0.0, q.z - center.z).length())
        .fold(0.0f32, f32::max)
        + 1.7;

    let k = (impact_t / 1.15).clamp(0.0, 1.0);
    let k = k * k;
    let punch = impact_envelope(punch_t, IMPACT_PUNCH_SECS);

    // Lower ¾ anime combat frame: stay in the canyon, pull back so the
    // full group fits, and keep the side offset modest so the far Angel
    // stays in front of the camera. Punch is a sharp FOV/dolly jolt.
    // The cut-in push moves the eye toward the focus (staying in the street)
    // and narrows the lens; the camera smoother eases it back.
    let push = view.push_in.clamp(0.0, 1.0);
    let dist = (10.4 + radius * 0.28 - k * 1.6 - punch * 0.7).clamp(9.0, 14.2) - push * 3.4;
    let jolt = (punch_t * 53.0).sin() * punch * 0.24;
    let side_off = 1.6 - k * 0.2 + jolt;
    let height = 3.1 - k * 0.2 + punch * 0.08;
    let fov = 1.1 + k * 0.12 + punch * 0.10 - push * 0.2;

    // Keep the eye in the open street (pulled toward the units when the
    // ideal spot would be inside a tower) and widen the lens to compensate.
    let want = focus - along * dist + side * side_off;
    let mut eye = clear_of_lamps(focus, pull_into_street(focus, want));
    let squeeze = (dist - Vec2::new(eye.x - focus.x, eye.z - focus.z).length()).max(0.0);
    eye.y = focus.y + height + squeeze * 0.08;
    let fov = fov + (squeeze * 0.045).min(0.22);
    // Look slightly above mid-body toward the upper façades and dusk band.
    // Aim past the units so they sit in the visible part of the window
    // (left of the HUD): shift by the HUD's half width, in world units at
    // the focus distance, along the camera's right.
    if let Some(c) = view.cross {
        // Kill: frame the whole cross (24 m pillar) from down the street,
        // level with its centre, keeping the eye in the open street; widen the
        // lens when the street is too short to back off far enough.
        let top = c + Vec3::Y * 12.0;
        // Establishing shot: a cut to a high, far vantage above the rooftops
        // looking across at the whole cross (pitch about 15 deg, normal lens),
        // so the city and the units give it scale.
        let evas: Vec<Vec3> = mission.mechs.iter().filter(|m| m.team == Team::Player && !m.destroyed).map(|m| cell_to_world(m.position)).collect();
        let vantage = skyline::establishing_eye(c, -along, &evas);
        let wide = vantage;
        // The wide shot over the city holds the whole beat whenever a vantage
        // exists: the Evas are marked by chevrons even where the city hides
        // them. The two-shot is only the fallback when no wide vantage exists.
        if wide.is_none() {
            if let Some(rig) = two_shot(c, &evas, -along, &view) {
                return rig;
            }
        }
        if let Some(eye) = wide.map(|v| v.eye) {
            // The lens that fills about half the frame height is the starting
            // point; the fit widens it and aims so the whole cross (tip,
            // crossbar ends, base) sits inside the visible window with a margin,
            // clear of the KILL card, following the cross up when it launches.
            let focus = c + Vec3::Y * 12.0;
            let design: f32 = (2.0 * (skyline::CROSS_FRAME_H / (eye - focus).length()).atan()).clamp(skyline::MIN_FOV, 0.7);
            let fit = cross_frame::fit(eye, c, fx::cross_lift(view.cross_age), view.aspect, view.hud_frac, design);
            cross_frame::report(&fit, view.cross_age, view.aspect, view.hud_frac);
            return CamRig { eye, focus: fit.focus, fov: fit.fov, roll: fit.roll };
        }
        // Back off in whichever direction the open street allows the most
        // room (the battle's own axis first), up to 40 m.
        let mut best = (f32::MIN, c);
        for i in 0..17 {
            let dir = if i == 0 {
                -along
            } else {
                let t = std::f32::consts::TAU * i as f32 / 16.0;
                Vec3::new(t.cos(), 0.0, t.sin())
            };
            let e = clear_of_lamps(c, pull_into_street(c, c + dir * 40.0));
            let d = Vec2::new(e.x - c.x, e.z - c.z).length();
            // Skip lines of sight through a living unit: up close it fills
            // the lens with dithered armour.
            let (e2, c2) = (Vec2::new(e.x, e.z), Vec2::new(c.x, c.z));
            let blocked = pts.iter().any(|u| {
                let u2 = Vec2::new(u.x, u.z);
                let ab = c2 - e2;
                let t = ((u2 - e2).dot(ab) / ab.length_squared().max(1e-4)).clamp(0.0, 1.0);
                t < 0.85 && (e2 + ab * t - u2).length() < 4.5
            });
            let d = if blocked { d - 30.0 } else { d };
            if d > best.0 + 0.5 {
                best = (d, e);
            }
        }
        let mut eye = best.1;
        let dh = Vec2::new(best.1.x - c.x, best.1.z - c.z).length().max(4.0);
        // Eye level with the cross centre: no pitch, so verticals stay
        // vertical on screen (no lean), and no roll.
        eye.y = top.y;
        // Fit the height and the arms (plus margin) in the window left of
        // the HUD, whichever needs the wider lens.
        let fov_h = 2.0 * (17.5 / dh).atan();
        let vis = (view.aspect * (1.0 - view.hud_frac)).max(0.5);
        let fov_w = 2.0 * ((6.5 / dh) / vis).atan();
        if fov_h.max(fov_w) > 1.9 {
            // Street too short to back off: keep the camera level (no
            // pitch, so no keystone and the pillar stays vertical) with a
            // wide lens, and raise the eye so the pillar top and the crossbar
            // fill the frame; the base, hidden behind the units, drops off
            // the bottom edge.
            let fov = fov_w.max(1.9).min(2.1);
            let r = (25.4 - dh * (0.92 * fov * 0.5).tan()).max(12.0);
            eye.y = c.y + r;
            let ctr = Vec3::new(c.x, eye.y, c.z);
            let reach = (fov * 0.5).tan() * view.aspect * dh;
            let shift = side * (view.hud_frac * reach);
            return CamRig { eye: eye + shift * 0.35, focus: ctr + shift, fov, roll: 0.0 };
        }
        let fov = fov_h.max(fov_w).clamp(1.0, 2.0);
        let reach = (fov * 0.5).tan() * view.aspect * (eye - top).length();
        let shift = side * (view.hud_frac * reach);
        return CamRig { eye: eye + shift * 0.35, focus: top + shift, fov, roll: 0.0 };
    }
    let reach = (fov * 0.5).tan() * view.aspect * (eye - focus).length();
    let shift = side * (view.hud_frac * reach);
    CamRig { eye: eye + shift * 0.35, focus: focus + shift + Vec3::Y * (0.2 + k * 0.4), fov, roll: 0.0 }
}

/// Geofront overview: low enough to see the ceiling-hung towers.
const UG_EYE: Vec3 = Vec3::new(-42.0, 17.5, -36.0);
const UG_FOCUS: Vec3 = Vec3::new(4.0, 14.5, 12.0);
/// Launch shot: closer to the south-east shaft, still looking across the lake.
const UG_SHOT_EYE: Vec3 = Vec3::new(2.0, 15.0, -22.0);
const UG_SHOT_FOCUS: Vec3 = Vec3::new(30.0, 18.0, -2.0);

/// Elevated city overview cameras — also used to seed FlyCam.
pub fn city_camera(mode: ViewMode) -> blade_engine::FrameCamera {
    match mode {
        ViewMode::CitySurface => {
            // Hero canyon overview: lower ¾ into the dusk street, sky glow
            // between towers (Eva city establishing beat).
            let eye = Vec3::new(50.0, 20.0, -14.0);
            let focus = Vec3::new(0.0, 4.0, 8.0);
            frame_camera(eye, focus, 0.76, 0.0)
        }
        ViewMode::CityUnderground => {
            frame_camera(UG_EYE, UG_FOCUS, 0.95, 0.0)
        }
        ViewMode::Battle => FlyCam::from_eye_focus(
            Vec3::new(-1.5, 3.2, 11.0),
            Vec3::new(7.0, 1.6, 7.0),
        )
        .camera(),
    }
}

/// Parse GEOFRONT_CAM (six comma-separated floats: eye xyz, focus xyz).
fn cam_override() -> Option<(Vec3, Vec3)> {
    let raw = std::env::var("GEOFRONT_CAM").ok()?;
    let v: Vec<f32> = raw.split(',').filter_map(|t| t.trim().parse().ok()).collect();
    (v.len() == 6).then(|| (Vec3::new(v[0], v[1], v[2]), Vec3::new(v[3], v[4], v[5])))
}

/// Held WASD / look / wheel for one frame. Gameplay reads this, not raw events.
#[derive(Clone, Copy, Default)]
pub struct MoveInput {
    pub w: bool,
    pub a: bool,
    pub s: bool,
    pub d: bool,
    pub q: bool,
    pub e: bool,
    pub shift: bool,
    pub look_dx: f32,
    pub look_dy: f32,
    pub wheel: f32,
}

impl MoveInput {
    pub fn has_look(self) -> bool {
        self.look_dx != 0.0 || self.look_dy != 0.0
    }

    pub fn has_move(self) -> bool {
        self.w || self.a || self.s || self.d || self.q || self.e || self.wheel != 0.0
    }
}

/// FPS fly camera. Yaw 0 looks along −Z; +yaw is CCW about +Y.
/// W/S along forward_xz, D/A along right_xz (A = screen-left, D = screen-right).
pub struct FlyCam {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub speed: f32,
    pub piloted: bool,
}

impl FlyCam {
    pub fn for_mode(mode: ViewMode) -> Self {
        // Screenshot / art-review override: GEOFRONT_CAM="ex,ey,ez,fx,fy,fz".
        if let Some((eye, focus)) = cam_override() {
            let mut cam = Self::from_eye_focus(eye, focus);
            cam.piloted = true;
            return cam;
        }
        let (eye, focus) = match mode {
            ViewMode::CitySurface | ViewMode::CityUnderground => {
                // Keep FlyCam seed in lockstep with city_camera.
                let _ = city_camera(mode);
                match mode {
                    ViewMode::CitySurface => (Vec3::new(50.0, 20.0, -14.0), Vec3::new(0.0, 4.0, 8.0)),
                    _ => (UG_EYE, UG_FOCUS),
                }
            }
            ViewMode::Battle => (Vec3::new(-2.0, 3.4, 9.0), Vec3::new(7.0, 1.5, 7.0)),
        };
        let mut cam = Self::from_eye_focus(eye, focus);
        cam.piloted = mode != ViewMode::Battle;
        cam
    }

    pub fn from_eye_focus(eye: Vec3, focus: Vec3) -> Self {
        let dir = (focus - eye).normalize_or_zero();
        let pitch = dir.y.clamp(-0.99, 0.99).asin();
        let yaw = (-dir.x).atan2(-dir.z);
        Self {
            pos: eye,
            yaw,
            pitch,
            speed: 0.0,
            piloted: false,
        }
    }

    /// Ground-plane forward. yaw=0 → −Z.
    pub fn forward_xz(&self) -> Vec3 {
        Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos())
    }

    /// Ground-plane right. yaw=0 → +X.
    pub fn right_xz(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin())
    }

    pub fn look_dir(&self) -> Vec3 {
        let cp = self.pitch.cos();
        Vec3::new(
            -self.yaw.sin() * cp,
            self.pitch.sin(),
            -self.yaw.cos() * cp,
        )
    }

    pub fn apply(&mut self, dt: f32, input: MoveInput) {
        if input.has_look() || input.has_move() {
            self.piloted = true;
        }
        self.yaw -= input.look_dx * 0.005;
        self.pitch = (self.pitch - input.look_dy * 0.004).clamp(-1.2, 1.2);

        let sprint = if input.shift { 2.4 } else { 1.0 };
        let speed = 14.0 * sprint;
        let f = self.forward_xz();
        let r = self.right_xz();
        let mut wish = Vec3::ZERO;
        if input.w {
            wish += f;
        }
        if input.s {
            wish -= f;
        }
        if input.d {
            wish += r;
        }
        if input.a {
            wish -= r;
        }
        if input.q {
            wish += Vec3::Y;
        }
        if input.e {
            wish -= Vec3::Y;
        }
        if wish.length_squared() > 1e-6 {
            wish = wish.normalize();
        }
        self.pos += wish * speed * dt;
        self.pos += self.look_dir() * (-input.wheel * 0.025);
        self.speed = wish.length() * speed;
    }

    pub fn camera(&self) -> blade_engine::FrameCamera {
        frame_camera(self.pos, self.pos + self.look_dir(), 0.85, 0.0)
    }

    /// True while the underground fly camera is still the default overview.
    /// A look, move, or GEOFRONT_CAM override leaves this pose, and the
    /// launch push-in then stays out of the way.
    pub fn at_underground_rest(&self) -> bool {
        let seed = Self::from_eye_focus(UG_EYE, UG_FOCUS);
        self.pos.distance_squared(seed.pos) < 1e-4
            && (self.yaw - seed.yaw).abs() < 1e-3
            && (self.pitch - seed.pitch).abs() < 1e-3
    }
}

impl Arena {
    /// Underground launch shot, blended from the overview. `None` outside
    /// that view, and `None` once the weight is back at rest.
    pub fn launch_camera(&self) -> Option<blade_engine::FrameCamera> {
        let life = self.life.as_ref()?;
        let w = life.shot_weight();
        if w <= 0.001 {
            return None;
        }
        let eye = UG_EYE.lerp(UG_SHOT_EYE, w);
        let focus = UG_FOCUS.lerp(UG_SHOT_FOCUS, w);
        Some(frame_camera(eye, focus, 0.85, 0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impact_envelope_hot_at_onset() {
        assert!((impact_envelope(0.22, 0.22) - 1.0).abs() < 1e-5);
        assert!(impact_envelope(0.0, 0.22) < 0.01);
        let mid = impact_envelope(0.11, 0.22);
        assert!(mid > 0.20 && mid < 0.30, "mid={mid}");
    }

    #[test]
    fn angel_strike_palette_differs_from_mech() {
        let mech = strike_palette(None);
        let splinter = strike_palette(Some(AlienKind::Splinter));
        let mass = strike_palette(Some(AlienKind::Mass));
        assert!(mech.sodium_kick);
        assert!(!splinter.sodium_kick);
        assert!(!mass.sodium_kick);
        assert!(splinter.light[2] > splinter.light[1]);
        assert!(mass.light[0] > mass.light[2]);
        assert!(mech.light[1] > 0.5);
        assert!(splinter.telegraph_height > mass.telegraph_height);
    }

    #[test]
    fn units_pick_the_right_rig() {
        use crate::procgen::units::UnitKind;
        let splinter = Mech::new_alien(1, AlienKind::Splinter, IVec2::ZERO);
        let mass = Mech::new_alien(2, AlienKind::Mass, IVec2::ZERO);
        let coil = Mech::new_player(0, "Coil", IVec2::ZERO);
        let bastion = Mech::new_player(1, "Bastion", IVec2::ZERO);
        assert_eq!(units::kind_for(&splinter), UnitKind::Splinter);
        assert_eq!(units::kind_for(&mass), UnitKind::Mass);
        assert_eq!(units::kind_for(&coil), UnitKind::Coil);
        assert_eq!(units::kind_for(&bastion), UnitKind::Bastion);
    }

    #[test]
    fn angel_core_heights_read_as_weak_points() {
        // Mass stands tall; Splinter is a low crawler with its core in the mouth.
        assert!(angel_core_height(Some(AlienKind::Mass)) > angel_core_height(Some(AlienKind::Splinter)));
        assert!(angel_core_height(Some(AlienKind::Splinter)) > 0.8);
        assert!(angel_core_height(Some(AlienKind::Mass)) > 0.8);
        assert!(angel_core_height(None) > 1.0);
    }

    #[test]
    fn team_tints_stay_saturated_not_grey() {
        let player = mech_tint(&Mech::new_player(3, "Coil", IVec2::ZERO), 1.0);
        let splinter = mech_tint(&Mech::new_alien(1, AlienKind::Splinter, IVec2::ZERO), 1.0);
        let mass = mech_tint(&Mech::new_alien(2, AlienKind::Mass, IVec2::ZERO), 1.0);
        // Player Evas carry per-unit colour schemes in their part materials
        // (neutral tint = 1.0); Angels also carry their colour in materials
        // and use ANGEL_TAG in alpha for the light outline.
        assert!((player[0] - 1.0).abs() < 1e-6 && (player[2] - 1.0).abs() < 1e-6);
        assert!((splinter[3] - ANGEL_TAG).abs() < 1e-6 && (mass[3] - ANGEL_TAG).abs() < 1e-6);
        assert!(splinter[0] >= 0.99 && mass[0] >= 0.99);
    }

    #[test]
    fn cel_outline_skips_ground_tiles_only() {
        assert!(!wants_outline("models/roads/road-straight.glb"));
        assert!(!wants_outline("models/roads/road-crossing.glb"));
        assert!(wants_outline("models/roads/light-square.glb"));
        assert!(wants_outline("models/space/room-large.glb"));
        let v = with_outline(blade_engine::config::Visual {
            model: "m.glb".into(),
            scale: 0.4,
            ..Default::default()
        });
        assert_eq!(v.len(), 2);
        assert!(v[1].scale < 0.0 && (v[1].scale + v[0].scale).abs() < 1e-6);
    }

    #[test]
    fn combat_camera_frames_both_angels_on_the_opening() {
        let mission = Mission::new_skirmish();
        let cam = combat_camera(&mission, 0, 10, 0.0, 0.0);
        let eye = Vec3::from(cam.transform.position);
        let q = Quat::from_xyzw(
            cam.transform.orientation.v.x,
            cam.transform.orientation.v.y,
            cam.transform.orientation.v.z,
            cam.transform.orientation.s,
        );
        let look = q * -Vec3::Z;
        for id in [0_u32, 1, 10, 11] {
            let p = cell_to_world(mission.mech(id).unwrap().position);
            let dir = (p - eye).normalize_or_zero();
            let d = look.dot(dir);
            assert!(
                d > 0.50,
                "mech {id} is not in the default battle frame (dot={d:.3})"
            );
        }
    }

    #[test]
    fn damped_step_converges_without_overshoot() {
        let (mut change, mut vel) = (-3.0_f32, 0.0_f32);
        let mut prev = change.abs();
        for _ in 0..240 {
            let (c, v) = damp_step(change, vel, 0.4, 1.0 / 60.0);
            change = c;
            vel = v;
            assert!(change <= 1e-4, "overshot the target: {change}");
            assert!(change.abs() <= prev + 1e-5);
            prev = change.abs();
        }
        assert!(change.abs() < 0.01, "did not settle: {change}");
        // A huge frame must not blow up either.
        let (c, v) = damp_step(5.0, 0.0, 0.3, 10.0);
        assert!(c.is_finite() && v.is_finite() && c.abs() < 5.0);
    }

    #[test]
    fn camera_eye_never_leaves_the_open_street() {
        let (lo, hi) = crate::procgen::skyline::street_bounds(0.3);
        let focus = Vec3::new(7.0, 2.4, 8.0);
        for k in 0..64 {
            let a = k as f32 / 64.0 * std::f32::consts::TAU;
            let want = focus + Vec3::new(a.cos(), 0.0, a.sin()) * 30.0;
            let eye = pull_into_street(focus, want);
            assert!(eye.x >= lo.x && eye.x <= hi.x && eye.z >= lo.y && eye.z <= hi.y, "eye {eye:?} outside the street");
            // Still on the same ray from the focus.
            let (d0, d1) = (want - focus, eye - focus);
            assert!(d0.x * d1.z - d0.z * d1.x < 0.01 * d0.length() * d1.length().max(1.0));
        }
    }

    #[test]
    fn smoothed_camera_stays_in_the_street_through_a_target_change() {
        let mission = Mission::new_skirmish();
        let (lo, hi) = crate::procgen::skyline::street_bounds(0.3);
        let mut sm = CamSmoother::default();
        for i in 0..400 {
            // Flip selections halfway: the camera must glide, not jump.
            let (p, e) = if i < 200 { (0, 10) } else { (1, 11) };
            let cam = sm.step(&mission, p, e, 0.0, 0.0, CamView::default(), 1.0 / 30.0);
            let eye = Vec3::from(cam.transform.position);
            assert!(eye.x >= lo.x && eye.x <= hi.x && eye.z >= lo.y && eye.z <= hi.y, "eye {eye:?}");
            assert!(eye.y > 1.0 && eye.y < 8.0);
        }
    }

    #[test]
    fn camera_frames_heads_and_cores_of_the_tall_units() {
        let mission = Mission::new_skirmish();
        let cam = combat_camera(&mission, 0, 10, 0.0, 0.0);
        let eye = Vec3::from(cam.transform.position);
        let q = Quat::from_xyzw(
            cam.transform.orientation.v.x,
            cam.transform.orientation.v.y,
            cam.transform.orientation.v.z,
            cam.transform.orientation.s,
        );
        let (fwd, up) = (q * -Vec3::Z, q * Vec3::Y);
        let half_v = (cam.fov_y * 0.5).tan();
        for id in [0_u32, 1, 10, 11] {
            let m = mission.mech(id).unwrap();
            let top = if m.team == Team::Player { 4.6 } else { 5.6 };
            for y in [0.6, top] {
                let p = cell_to_world(m.position) + Vec3::Y * y;
                let d = p - eye;
                let depth = d.dot(fwd);
                assert!(depth > 0.5);
                let v = d.dot(up) / depth / half_v;
                assert!(v.abs() < 0.92, "mech {id} at y={y} leaves the frame vertically ({v:.2})");
                // Horizontally inside the part of the window left of the HUD.
                let right = fwd.cross(up);
                let x = d.dot(right) / depth / (half_v * CamView::default().aspect);
                let edge = 1.0 - 2.0 * CamView::default().hud_frac;
                assert!(x > -0.97 && x < edge - 0.04, "mech {id} at y={y} is outside the visible frame ({x:.2} vs {edge:.2})");
            }
        }
    }

    #[test]
    fn camera_keeps_lamp_posts_out_of_the_middle_of_the_frame() {
        // Sweep the whole battle: for every pair of selections and some
        // unit positions the swung eye must not have a lamp dead ahead.
        let lamps = lamp_posts();
        let focus = Vec3::new(8.0, 2.3, 8.0);
        let mut clear = 0;
        for k in 0..48 {
            let a = k as f32 / 48.0 * std::f32::consts::TAU;
            let want = focus + Vec3::new(a.cos(), 0.0, a.sin()) * 10.0;
            let eye = clear_of_lamps(focus, pull_into_street(focus, want));
            let (lo, hi) = crate::procgen::skyline::street_bounds(0.3);
            assert!(eye.x >= lo.x && eye.x <= hi.x && eye.z >= lo.y && eye.z <= hi.y);
            clear += usize::from(!lamp_in_the_way(eye, focus, &lamps));
        }
        assert!(clear >= 46, "lamp posts still block the frame for {} of 48 angles", 48 - clear);
    }
}
