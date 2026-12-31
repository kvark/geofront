//! G3 MAGI / NERV overlay. Purely presentational: it paints over the 3D
//! view (left of the side HUD) and never takes input, so the existing
//! controls keep working. Elements:
//! - MAGI three-panel verdict for the selected attack,
//! - condensed warning banners (PATTERN BLUE, EMERGENCY),
//! - a NERV-style sync-ratio gauge,
//! - world-space callout tags over units and Angels.

mod art;
mod cutin;
mod phase;
mod draw;
mod readout;
mod feel;
mod command;

use crate::combat::{CombatFx, Grid, Mission, TurnPhase};
use crate::render::{cell_to_world, ViewMode};
use crate::units::{LimbKind, Mech, Team};
use draw::*;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Vec2};
use glam::{Quat, Vec3};

/// Width of the side HUD panel in lib.rs.
const HUD_WIDTH: f32 = 360.0;
const PATTERN_SECS: f32 = 4.5;
const EMERGENCY_SECS: f32 = 3.5;
/// City protection (percent) below which EMERGENCY is raised.
const CITY_EMERGENCY: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Banner {
    PatternBlue,
    Emergency,
    /// Harness only: no banners (steady-state screenshots).
    Off,
}

pub struct Magi {
    clock: f32,
    angels: usize,
    was_battle: bool,
    pattern_t: f32,
    emergency_t: f32,
    emergency_on: bool,
    camera: Option<(Vec3, Quat, f32)>,
    /// An Angel death cross is standing (or fading) in the 3D view.
    cross_up: bool,
    /// Frames the camera has been set while a cross is up: the HUD paints before
    /// the frame's camera is known, so the first of them is the previous shot.
    cross_cams: u32,
    /// Harness only (screenshots): GEOFRONT_MAGI_BANNER=pattern|emergency
    /// keeps that banner up, =off hides them.
    forced: Option<Banner>,
    cutin: cutin::CutIn,
    /// Cut-in illustrations, baked on the first battle frame.
    art: Option<art::Art>,
    phases: phase::Phases,
    readouts: readout::Readouts,
    /// Harness only: GEOFRONT_STAMP_DEMO=1 queues three blocked hits once.
    demo_chain: bool,
    /// Cursor in egui points, if it is over the window.
    pointer: Option<Pos2>,
    limb_label: &'static str,
    plan: feel::PlannedMove,
    magi_hover: Option<glam::IVec2>,
    plan_selected: Option<u32>,
}

struct Vote {
    name: &'static str,
    num: u8,
    ok: Option<bool>,
    line: String,
}

impl Magi {
    pub fn new() -> Self {
        let forced = std::env::var("GEOFRONT_MAGI_BANNER").ok().and_then(|v| match v.as_str() {
            "pattern" => Some(Banner::PatternBlue),
            "emergency" => Some(Banner::Emergency),
            "off" => Some(Banner::Off),
            _ => None,
        });
        Self {
            clock: 0.0,
            angels: 0,
            was_battle: false,
            pattern_t: 0.0,
            emergency_t: 0.0,
            emergency_on: false,
            camera: None,
            cross_up: false,
            cross_cams: 0,
            forced,
            cutin: cutin::CutIn::new(),
            art: None,
            phases: phase::Phases::new(),
            readouts: readout::Readouts::default(),
            demo_chain: std::env::var_os("GEOFRONT_STAMP_DEMO").is_some(),
            pointer: None,
            limb_label: "TORSO",
            plan: feel::PlannedMove::default(),
            magi_hover: None,
            plan_selected: None,
        }
    }

    /// Global egui theme matching the HUD: amber-on-black, square frames.
    pub fn theme() -> egui::Visuals {
        let mut v = egui::Visuals::dark();
        let ink = Color32::from_rgb(10, 7, 4);
        v.panel_fill = ink;
        v.window_fill = ink;
        v.extreme_bg_color = Color32::from_rgb(4, 3, 2);
        v.faint_bg_color = Color32::from_rgb(22, 14, 6);
        v.window_stroke = st(1.2, AMBER_DIM);
        v.window_corner_radius = egui::CornerRadius::ZERO;
        v.menu_corner_radius = egui::CornerRadius::ZERO;
        v.selection.bg_fill = with_alpha(AMBER, 0.45);
        v.selection.stroke = st(1.0, AMBER);
        v.hyperlink_color = AMBER;
        let w = &mut v.widgets;
        w.noninteractive.bg_stroke = st(1.0, AMBER_DIM);
        w.noninteractive.fg_stroke = st(1.0, Color32::from_rgb(222, 200, 170));
        for (ws, fill, stroke) in [
            (&mut w.inactive, Color32::from_rgb(34, 20, 6), AMBER_DIM),
            (&mut w.hovered, Color32::from_rgb(60, 34, 8), AMBER),
            (&mut w.active, Color32::from_rgb(90, 48, 8), AMBER),
            (&mut w.open, Color32::from_rgb(60, 34, 8), AMBER),
        ] {
            ws.bg_fill = fill;
            ws.weak_bg_fill = fill;
            ws.bg_stroke = st(1.0, stroke);
            ws.corner_radius = egui::CornerRadius::same(1);
        }
        w.noninteractive.corner_radius = egui::CornerRadius::ZERO;
        v
    }

    /// A strike landed (CombatFx::Strike): start its cut-in.
    pub fn strike(&mut self, mission: &Mission, attacker: u32, target: u32, limb: LimbKind) {
        self.cutin.strike(mission, attacker, target, limb);
    }

    /// A strike resolved (CombatFx::Result): damage number and result card.
    pub fn result(&mut self, mission: &Mission, fx: CombatFx) {
        let CombatFx::Result { target_id, attacker_id, dmg, .. } = fx else {
            return;
        };
        self.phases.strike(mission, attacker_id, dmg);
        let Some(t) = mission.mech(target_id) else {
            return;
        };
        if let CombatFx::Result { dmg, absorbed, field_broke, crit, core, destroyed, .. } = fx {
            log::info!(
                "READOUT at {:.2}s: dmg {dmg} absorbed={absorbed} break={field_broke} crit={crit} core={core} destroyed={destroyed}",
                self.clock
            );
        }
        let h = if t.alien.is_some() { 3.6 } else { 3.2 };
        let world = cell_to_world(t.position) + Vec3::Y * h;
        self.readouts.result(mission, fx, self.cutin.remaining() - 0.1, world);
    }

    /// A full-frame cut-in covers the view (its art is baked).
    fn full_frame(&self) -> bool {
        self.cutin.full_frame_on() && self.art.as_ref().is_some_and(|a| a.ready())
    }

    /// 0..1 camera push-in while a cut-in runs.
    pub fn push_in(&self) -> f32 {
        self.cutin.push_in()
    }

    /// Remember the camera of the frame so world tags line up next frame.
    /// The phase wipe is still to play: display-side hold on the enemy turn.
    pub fn wipe_pending(&self, mission: &Mission) -> bool {
        self.phases.wipe_pending(mission)
    }

    /// Whether a death cross is on screen: the phase wipe waits for it.
    pub fn set_cross(&mut self, up: bool) {
        self.cross_up = up;
        if !up {
            self.cross_cams = 0;
        }
    }

    /// Cursor position in egui points, and the limb the attack preview names.
    pub fn set_pointer(&mut self, pointer: Option<Pos2>, limb: LimbKind) {
        self.pointer = pointer;
        self.limb_label = readout::limb_label(limb);
    }

    /// Copy the result into Base on the frame the result screen appears.
    pub fn record_result(&self, base: &mut crate::base::Base, mission: &Mission) {
        if let Some(result) = self.phases.completed_result(mission) {
            if base.record(mission, result) {
                log::info!(
                    "BASE: recorded mission {} (funds {})",
                    base.missions_completed,
                    base.funds
                );
            }
        }
    }

    /// Start the phase display over for a reset mission.
    pub fn reset_phases(&mut self) {
        self.phases = phase::Phases::new();
    }

    pub fn show_command(ctx: &egui::Context, view: ViewMode, base: &crate::base::Base) {
        command::show(ctx, view, base);
    }

    pub fn clear_plan(&mut self) {
        self.plan.clear();
    }

    pub fn set_camera(&mut self, cam: &blade_engine::FrameCamera) {
        let o = cam.transform.orientation;
        let q = Quat::from_xyzw(o.v.x, o.v.y, o.v.z, o.s);
        self.camera = Some((Vec3::from(cam.transform.position), q, cam.fov_y));
        if self.cross_up {
            self.cross_cams += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        mission: &Mission,
        view: ViewMode,
        player: u32,
        enemy: u32,
        limb: LimbKind,
        dt: f32,
    ) {
        self.clock = (self.clock + dt) % 600.0;
        self.cutin.tick(dt);
        // Hold damage numbers and the result card while a full-frame beat
        // covers the view; hold the phase wipe until any cut-in is done.
        // One overlay at a time: a cut-in holds the banners and the phase
        // wipe; a banner holds the wipe; numbers, stamps and the card wait
        // while a full-frame beat or a wipe is up.
        let cut = self.cutin.remaining() > 0.0;
        let mut banner_up = self.pattern_t > 0.0 || self.emergency_t > 0.0;
        if self.demo_chain && view == ViewMode::Battle && !cut && self.clock > 1.0 {
            // Harness: skip the banner so the stamps show on a clean frame.
            self.demo_chain = false;
            self.pattern_t = 0.0;
            self.emergency_t = 0.0;
            banner_up = false;
            if let Some(m) = mission.mech(player) {
                self.readouts.demo_chain(cell_to_world(m.position) + Vec3::Y * 3.0);
            }
        }
        self.readouts.set_hold_kill(self.cross_up);
        self.readouts.tick(if cut || banner_up || self.phases.wipe_visible() { 0.0 } else { dt });
        self.phases.observe(mission, dt, cut || banner_up || self.cross_up);
        let battle = view == ViewMode::Battle;
        if self.plan_selected.is_some_and(|old| old != player) {
            self.plan.clear();
        }
        self.plan_selected = Some(player);
        let angels = mission.living_mechs(Team::Enemy).filter(|m| m.alien.is_some()).count();
        if battle && (!self.was_battle || angels > self.angels) && angels > 0 {
            self.pattern_t = PATTERN_SECS;
        }
        self.was_battle = battle;
        self.angels = angels;
        let danger = mission.city_hp < CITY_EMERGENCY
            || mission.living_mechs(Team::Player).any(|m| m.is_near_death());
        if danger && !self.emergency_on {
            self.emergency_t = EMERGENCY_SECS;
        }
        self.emergency_on = danger;
        if !cut {
            self.pattern_t = (self.pattern_t - dt).max(0.0);
            self.emergency_t = (self.emergency_t - dt).max(0.0);
        }
        // Start the illustration bake as soon as the mission is up (the
        // intro and menus), not on the first battle frame.
        if self.art.is_none() {
            self.art = Some(art::Art::bake(ctx, mission.pilots.iter().map(|p| p.id)));
        }
        if let Some(art) = &mut self.art {
            art.step(ctx);
        }
        if !battle {
            self.plan.clear();
            return;
        }

        let screen = ctx.content_rect();
        // The side HUD is a fixed 360-point panel on the right.
        let view_rect = Rect::from_min_max(screen.min, Pos2::new(screen.max.x - HUD_WIDTH, screen.max.y));
        if view_rect.width() < 120.0 || view_rect.height() < 120.0 {
            return;
        }
        let painter = ctx
            .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("magi-overlay")))
            .with_clip_rect(view_rect);
        let s = (view_rect.height() / 540.0).clamp(0.75, 1.6);

        // Egui's glyph atlas can grow while text is laid out, and the condensed
        // text is tessellated here (not by egui) with the atlas size at that
        // moment. Paint once clipped away to lay out every glyph, then for real,
        // so no mesh is built with a stale atlas size (garbled labels).
        let hidden = self.phases.result_visible()
            || self.full_frame()
            || self.cross_up
            || self.cutin.remaining() > 0.0;
        let hover = if hidden {
            feel::PlanHover::Ignore
        } else {
            match (self.pointer, self.camera) {
                (Some(cursor), Some((eye, q, fov))) if view_rect.contains(cursor) => {
                    let project = |w: Vec3| self.project(screen, w);
                    feel::PlanHover::Tile(feel::pick_hover(eye, q, fov, screen, cursor, mission, &project))
                }
                _ => feel::PlanHover::Ignore,
            }
        };
        self.magi_hover = match &hover {
            feel::PlanHover::Tile(cell) => *cell,
            feel::PlanHover::Ignore => None,
        };
        self.plan.update(mission, player, self.pointer, hover, dt);

        let args = (mission, screen, view_rect, player, enemy, limb, angels, s);
        self.paint(&painter.with_clip_rect(Rect::NOTHING), args);
        self.paint(&painter, args);
    }

    #[allow(clippy::type_complexity)]
    fn paint(&self, painter: &Painter, (mission, screen, view_rect, player, enemy, limb, angels, s): (&Mission, Rect, Rect, u32, u32, LimbKind, usize, f32)) {
        // The result screen and the split close-up stand alone: no callout
        // tags or MAGI panel over them.
        let result = self.phases.result_visible();
        if !result && !self.full_frame() {
            // The establishing shot of a kill shows the cross and the city,
            // not callout tags.
            if !self.cross_up {
                self.tags(painter, mission, screen, player, enemy, s);
            } else if self.cross_cams > 0 {
                self.eva_markers(painter, mission, screen, view_rect, s);
            }
            // The panel has nothing to say during a kill (it would sit on
            // RESOLUTION PENDING): hide it until the cross is gone.
            if !self.cross_up {
                let target = magi_target(mission, enemy, self.magi_hover);
                let votes = votes(mission, player, target, limb, &self.plan);
                self.magi_panel(painter, view_rect, &votes, mission, target, s);
            }
        }
        if let Some(m) = mission.mech(player) {
            if let Some(pilot) = m.pilot_id.and_then(|id| mission.pilot(id)) {
                {
                    self.sync_gauge(painter, view_rect, &m.name, &pilot.name, pilot.sync, pilot.stress, s);
                }
            }
        }
        if self.emergency_on {
            self.emergency_strip(painter, view_rect, s);
        }
        self.cutin.show(painter, view_rect, s, self.art.as_ref());
        // Angel wind-up starts with the cut-in, which covers the top of the
        // view. Echo the warning on top of that art and in the live strip.
        if let Some((attacker, target, age)) = self.cutin.angel_strike() {
            self.telegraph_echo(painter, mission, screen, view_rect, attacker, target, age, s);
        }
        let unit = mission.mech(player);
        let project = |w: Vec3| self.project(screen, w);
        // Numbers, stamps and the card wait until the full-frame beat ends.
        // Held through any cut-in (band or full frame) and any banner, so a
        // number never lands on the title or on PATTERN BLUE.
        let banner_up = self.pattern_t > 0.0 || self.emergency_t > 0.0;
        if self.cutin.remaining() <= 0.0 && !banner_up && !self.phases.wipe_visible() && !result {
            self.readouts.show(painter, view_rect, s, &project, unit, self.clock, self.cross_up);
        }
        if !result && !self.full_frame() && !self.cross_up && self.cutin.remaining() <= 0.0 {
            let hover = self.pointer.and_then(|cursor| {
                let (eye, q, fov) = self.camera?;
                feel::pick_hover(eye, q, fov, screen, cursor, mission, &project)
            });
            feel::draw_field(
                painter,
                view_rect,
                s,
                &project,
                &feel::FeelView {
                    mission,
                    selected: player,
                    hover,
                    plan: &self.plan,
                    limb_label: self.limb_label,
                },
            );
        }
        // Banners last, so damage numbers never sit on top of them.
        let banner = match self.forced {
            Some(b) => Some((b, 1.0, 2.0)),
            None if self.emergency_t > 0.0 => {
                Some((Banner::Emergency, self.emergency_t, EMERGENCY_SECS - self.emergency_t))
            }
            None if self.pattern_t > 0.0 => {
                Some((Banner::PatternBlue, self.pattern_t, PATTERN_SECS - self.pattern_t))
            }
            None => None,
        };
        if let Some((b, left, age)) = banner.filter(|(b, _, _)| *b != Banner::Off && self.cutin.remaining() <= 0.0) {
            self.banner(painter, view_rect, b, left, age, angels, s);
        }
        self.phases.show_wipe(painter, view_rect, s);
        self.phases.show_result(painter, view_rect, s, mission, self.art.as_ref());
    }


    /// Warning marker drawn over an Angel cut-in, so the wind-up reads while
    /// the close-up covers the ground chevrons.
    fn telegraph_echo(&self, p: &Painter, mission: &Mission, screen: Rect, view: Rect, attacker: u32, target: u32, age: f32, s: f32) {
        let pulse = 0.65 + 0.35 * (age * 14.0).sin().abs();
        let col = Color32::from_rgba_unmultiplied(255, 92, 48, (230.0 * pulse) as u8);
        let ink = Color32::from_rgba_unmultiplied(20, 4, 2, (200.0 * pulse) as u8);
        // A steady, high-contrast badge on the split close-up. It stays above
        // the ANGEL ATTACK title and clears most of the Angel's face.
        let bright = Color32::from_rgb(255, 164, 38);
        let font_size = 30.0 * s;
        let text_w = p.layout_no_wrap("WIND-UP".to_owned(), FontId::proportional(font_size), bright).size().x;
        let badge_w = text_w + 112.0 * s;
        let badge = Rect::from_min_size(
            Pos2::new(
                (view.max.x - badge_w - 16.0 * s).max(view.min.x + 8.0 * s),
                view.min.y + view.height() * 0.33,
            ),
            Vec2::new(badge_w, 48.0 * s),
        );
        p.rect_filled(badge, 4.0 * s, Color32::from_rgb(18, 10, 6));
        p.rect_stroke(badge, 4.0 * s, st(2.0 * s, bright), egui::StrokeKind::Inside);
        for i in 0..3 {
            let x = badge.min.x + (12.0 + i as f32 * 24.0) * s;
            let y = badge.center().y;
            let pts = vec![
                Pos2::new(x + 16.0 * s, y),
                Pos2::new(x, y - 11.0 * s),
                Pos2::new(x + 7.0 * s, y),
                Pos2::new(x, y + 11.0 * s),
            ];
            p.add(egui::Shape::convex_polygon(pts, bright, st(1.4 * s, Color32::from_rgb(18, 10, 6))));
        }
        condensed(p, Pos2::new(badge.min.x + 94.0 * s, badge.center().y), Align2::LEFT_CENTER,
            "WIND-UP", font_size, 1.0, 2, bright);

        // Live strip under the split: chevrons from the Angel toward the target.
        let (Some(a), Some(t)) = (mission.mech(attacker), mission.mech(target)) else {
            return;
        };
        let from = cell_to_world(a.position) + Vec3::Y * 0.2;
        let to = cell_to_world(t.position) + Vec3::Y * 0.2;
        let strip_top = view.min.y + view.height() * 0.64;
        let strip_bot = view.max.y - 120.0 * s;
        let Some(mut a2) = self.project(screen, from) else { return };
        let Some(mut b2) = self.project(screen, to) else { return };
        a2.y = a2.y.clamp(strip_top, strip_bot.max(strip_top));
        b2.y = b2.y.clamp(strip_top, strip_bot.max(strip_top));
        a2.x = a2.x.clamp(view.min.x + 24.0 * s, view.max.x - 24.0 * s);
        b2.x = b2.x.clamp(view.min.x + 24.0 * s, view.max.x - 24.0 * s);
        let d = b2 - a2;
        let len = d.length();
        if len < 8.0 {
            return;
        }
        let dir = d / len;
        let side = Vec2::new(-dir.y, dir.x);
        let n = ((len / (36.0 * s)).floor() as usize).clamp(2, 6);
        for i in 0..n {
            let u = (i as f32 + 0.6) / (n as f32 + 0.2);
            let c = a2 + dir * (len * u);
            let tip = c + dir * 14.0 * s;
            let pts = vec![
                tip,
                c - dir * 8.0 * s + side * 11.0 * s,
                c - dir * 2.0 * s,
                c - dir * 8.0 * s - side * 11.0 * s,
            ];
            p.add(egui::Shape::convex_polygon(pts, col, st(1.6 * s, ink)));
        }
    }

    /// Project a world point to screen points (full window, since the 3D
    /// view spans the whole window under the side HUD).
    fn project(&self, screen: Rect, p: Vec3) -> Option<Pos2> {
        let (eye, q, fov) = self.camera?;
        let fwd = q * -Vec3::Z;
        let up = q * Vec3::Y;
        let right = fwd.cross(up);
        let d = p - eye;
        let depth = d.dot(fwd);
        if depth < 0.5 {
            return None;
        }
        let half = (fov * 0.5).tan();
        let aspect = screen.width() / screen.height().max(1.0);
        let x = d.dot(right) / depth / (half * aspect);
        let y = d.dot(up) / depth / half;
        Some(Pos2::new(
            screen.min.x + (x + 1.0) * 0.5 * screen.width(),
            screen.min.y + (1.0 - y) * 0.5 * screen.height(),
        ))
    }

    /// During a kill's establishing shot the Evas are small: a chevron and the
    /// name over each, nothing else (the full tags would sit on the cross).
    fn eva_markers(&self, p: &Painter, mission: &Mission, screen: Rect, view: Rect, s: f32) {
        let mut placed: Vec<Rect> = Vec::new();
        for m in mission.mechs.iter().filter(|m| !m.destroyed && m.team == Team::Player) {
            let Some(at) = self.project(screen, cell_to_world(m.position) + Vec3::Y * 5.4) else {
                continue;
            };
            if !view.shrink(12.0 * s).contains(at) {
                continue;
            }
            let (title, _) = tag_text(mission, m);
            let w = 6.0 * s;
            let galley = p.layout_no_wrap(title, FontId::proportional(11.0 * s), AMBER);
            let size = galley.size() + Vec2::new(8.0, 3.0) * s;
            // Name plates that would overlap climb until they are clear.
            let mut tr = Rect::from_center_size(at + Vec2::new(0.0, -w * 1.5 - 9.0 * s), size);
            while placed.iter().any(|r| r.intersects(tr)) && tr.min.y > view.min.y {
                tr = tr.translate(Vec2::new(0.0, -(size.y + 2.0 * s)));
            }
            placed.push(tr);
            let tri = vec![at + Vec2::new(-w, -w * 1.5), at + Vec2::new(w, -w * 1.5), at];
            p.add(egui::Shape::convex_polygon(tri, with_alpha(AMBER, 0.9), st(1.2, INK)));
            p.line_segment([tr.center_bottom(), at + Vec2::new(0.0, -w * 1.5)], st(1.0, with_alpha(AMBER, 0.8)));
            p.rect_filled(tr, 2.0 * s, with_alpha(INK, 0.7));
            p.galley(tr.center() - galley.size() * 0.5, galley, AMBER);
        }
    }

    fn tags(&self, p: &Painter, mission: &Mission, screen: Rect, player: u32, enemy: u32, s: f32) {
        // Tags go up and to the right of the head on a leader line; a tag
        // that would overlap one already placed climbs until it is clear.
        let mut placed: Vec<Rect> = Vec::new();
        let mut order: Vec<_> = mission.mechs.iter().filter(|m| !m.destroyed).collect();
        order.sort_by_key(|m| (m.team != Team::Player, m.id));
        for m in order {
            let angel = m.alien.is_some();
            let top = if m.team == Team::Player { 4.2 } else { 4.6 };
            let Some(anchor) = self.project(screen, cell_to_world(m.position) + Vec3::Y * top) else {
                continue;
            };
            let selected = m.id == player || m.id == enemy;
            let col = if angel {
                RED
            } else if m.team == Team::Player {
                AMBER
            } else {
                ORANGE
            };
            let col = if selected { col } else { with_alpha(col, 0.7) };
            let (title, sub) = tag_text(mission, m);
            let size = 13.0 * s;
            let tg = p.layout_no_wrap(title.clone(), FontId::proportional(size), col);
            let w = tg.size().x * 0.8 + 26.0 * s;
            let h = 17.0 * s;
            let mut elbow = anchor + Vec2::new(18.0, -38.0) * s;
            for _ in 0..6 {
                let probe = Rect::from_min_size(Pos2::new(elbow.x + 10.0 * s, elbow.y - h * 0.5), Vec2::new(w, h + 12.0 * s)).expand(3.0 * s);
                if !placed.iter().any(|r| r.intersects(probe)) {
                    break;
                }
                elbow.y -= h + 16.0 * s;
            }
            let tip = elbow + Vec2::new(10.0 * s, 0.0);
            p.line_segment([anchor, elbow], st(1.2, col));
            p.line_segment([elbow, tip], st(1.2, col));
            p.circle_filled(anchor, 2.2 * s, col);
            let r = Rect::from_min_size(Pos2::new(tip.x, tip.y - h * 0.5), Vec2::new(w, h));
            placed.push(Rect::from_min_size(r.min, Vec2::new(w, h + 12.0 * s)));
            frame(p, hex_tag(r), INK, st(if selected { 1.6 } else { 1.0 }, col));
            condensed(p, r.center(), Align2::CENTER_CENTER, &title, size, 0.8, 1, col);
            p.text(
                Pos2::new(r.min.x + h * 0.5, r.max.y + 1.0),
                Align2::LEFT_TOP,
                sub,
                FontId::monospace(9.0 * s),
                with_alpha(col, 0.9),
            );
            if selected {
                // Lock-on brackets around the tag.
                let b = r.expand(3.0 * s);
                let k = 5.0 * s;
                for (c, dx, dy) in [
                    (b.left_top(), 1.0, 1.0),
                    (b.right_top(), -1.0, 1.0),
                    (b.left_bottom(), 1.0, -1.0),
                    (b.right_bottom(), -1.0, -1.0),
                ] {
                    p.line_segment([c, c + Vec2::new(k * dx, 0.0)], st(1.0, col));
                    p.line_segment([c, c + Vec2::new(0.0, k * dy)], st(1.0, col));
                }
            }
        }
    }

    fn magi_panel(&self, p: &Painter, view: Rect, votes: &[Vote; 3], mission: &Mission, target: u32, s: f32) {
        let bw = 82.0 * s;
        let bh = 40.0 * s;
        let gap = 4.0 * s;
        let origin = view.min + Vec2::new(10.0, 10.0) * s;
        let outer = Rect::from_min_size(origin, Vec2::new(bw * 2.0 + gap * 3.0 + 26.0 * s, bh * 2.0 + 71.0 * s));
        frame(p, octagon(outer, 10.0 * s), INK, st(1.2, AMBER_DIM));
        condensed(p, outer.min + Vec2::new(10.0 * s, 4.0 * s), Align2::LEFT_TOP, "MAGI  SYSTEM", 13.0 * s, 0.78, 1, AMBER);
        p.text(
            Pos2::new(outer.max.x - 10.0 * s, outer.min.y + 6.0 * s),
            Align2::RIGHT_TOP,
            format!("CODE {:03}", 100 + mission.turn * 7 % 900),
            FontId::monospace(8.5 * s),
            AMBER_DIM,
        );
        let cx = outer.center().x;
        let top = outer.min.y + 22.0 * s;
        // MELCHIOR-1 lower right, BALTHASAR-2 top centre, CASPER-3 lower left.
        let rects = [
            Rect::from_min_size(Pos2::new(cx + gap * 0.5, top + bh + gap), Vec2::new(bw, bh)),
            Rect::from_min_size(Pos2::new(cx - bw * 0.5, top), Vec2::new(bw, bh)),
            Rect::from_min_size(Pos2::new(cx - gap * 0.5 - bw, top + bh + gap), Vec2::new(bw, bh)),
        ];
        for (v, r) in votes.iter().zip(rects) {
            let (fill, ink) = match v.ok {
                Some(true) => (with_alpha(GREEN, 0.85), Color32::from_rgb(4, 20, 8)),
                Some(false) => (with_alpha(RED, 0.88), Color32::from_rgb(28, 3, 2)),
                None => (Color32::from_rgba_premultiplied(40, 22, 4, 220), AMBER),
            };
            let pulse = if v.ok == Some(false) && (self.clock * 2.5).fract() < 0.25 { 0.6 } else { 1.0 };
            frame(p, octagon(r, 6.0 * s), with_alpha(fill, pulse), st(1.4, AMBER));
            let label = format!("{}-{}", v.name, v.num);
            condensed(p, r.center_top() + Vec2::new(0.0, 2.0 * s), Align2::CENTER_TOP, &label, 10.0 * s, 0.82, 1, ink);
            let verdict = match v.ok {
                Some(true) => "APPROVE",
                Some(false) => "DENY",
                None => "STANDBY",
            };
            if r.height() > bh * 0.8 {
                condensed(p, r.center() + Vec2::new(0.0, 2.0 * s), Align2::CENTER_CENTER, verdict, 15.0 * s, 0.72, 2, ink);
                let pos = r.center_bottom() - Vec2::new(0.0, 2.0 * s);
                let font = FontId::monospace(8.0 * s);
                let width = p.layout_no_wrap(v.line.clone(), font.clone(), ink).size().x;
                let available = r.width() - 12.0 * s;
                if width > available {
                    // Keep the blocked-target hint readable by condensing it horizontally.
                    let size = 10.0 * s;
                    let natural = p
                        .layout_no_wrap(v.line.clone(), FontId::proportional(size), ink)
                        .size()
                        .x;
                    let sx = ((available - size * 0.018) / natural.max(1.0)).min(0.9);
                    condensed(p, pos, Align2::CENTER_BOTTOM, &v.line, size, sx, 1, ink);
                } else {
                    p.text(pos, Align2::CENTER_BOTTOM, &v.line, font, ink);
                }
            } else {
                condensed(p, r.center_bottom() - Vec2::new(0.0, 1.0 * s), Align2::CENTER_BOTTOM, verdict, 12.0 * s, 0.72, 1, ink);
            }
        }
        let yes = votes.iter().filter(|v| v.ok == Some(true)).count();
        let voting = votes.iter().any(|v| v.ok.is_some());
        let res_y = top + bh * 2.0 + gap + 1.0 * s;
        let (txt, col) = if !voting {
            ("RESOLUTION  PENDING".to_string(), AMBER)
        } else if yes >= 2 {
            (format!("ATTACK APPROVED  {yes}/3"), GREEN)
        } else {
            (format!("ATTACK DENIED  {yes}/3"), RED)
        };
        condensed(p, Pos2::new(cx, res_y), Align2::CENTER_TOP, &txt, 14.0 * s, 0.76, 1, col);
        p.text(
            Pos2::new(cx, res_y + 19.0 * s),
            Align2::CENTER_TOP,
            magi_target_name(mission, target),
            FontId::monospace(10.0 * s),
            AMBER,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn sync_gauge(&self, p: &Painter, view: Rect, unit: &str, pilot: &str, sync: f32, stress: f32, s: f32) {
        let r = Rect::from_min_size(
            Pos2::new(view.min.x + 10.0 * s, view.max.y - 92.0 * s),
            Vec2::new(196.0 * s, 82.0 * s),
        );
        frame(p, octagon(r, 9.0 * s), INK, st(1.2, AMBER_DIM));
        condensed(p, r.min + Vec2::new(10.0 * s, 4.0 * s), Align2::LEFT_TOP, "SYNCHRO RATIO", 11.0 * s, 0.78, 1, AMBER);
        p.text(
            Pos2::new(r.max.x - 10.0 * s, r.min.y + 6.0 * s),
            Align2::RIGHT_TOP,
            format!("EVA {}  /  {}", unit.to_uppercase(), pilot.to_uppercase()),
            FontId::monospace(8.0 * s),
            AMBER_DIM,
        );
        let col = if sync >= 0.85 {
            CYAN
        } else if sync <= 0.45 {
            RED
        } else {
            AMBER
        };
        let flick = 0.05 * (self.clock * 13.0).sin() * (0.3 + stress);
        condensed(
            p,
            Pos2::new(r.min.x + 10.0 * s, r.min.y + 20.0 * s),
            Align2::LEFT_TOP,
            &format!("{:5.1}%", (sync * 100.0 + flick * 10.0).clamp(0.0, 100.0)),
            30.0 * s,
            0.72,
            2,
            col,
        );
        // Live trace: calmer when the pilot is steady.
        let tr = Rect::from_min_max(
            Pos2::new(r.min.x + 98.0 * s, r.min.y + 22.0 * s),
            Pos2::new(r.max.x - 10.0 * s, r.min.y + 50.0 * s),
        );
        p.rect_stroke(tr, 0.0, st(0.8, AMBER_DIM), egui::StrokeKind::Inside);
        let n = 40;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let ph = self.clock * 4.0 + t * 14.0;
                let a = (ph.sin() * 0.6 + (ph * 2.7).sin() * 0.25 * (0.4 + 2.0 * stress)) * (1.1 - sync);
                Pos2::new(tr.min.x + t * tr.width(), tr.center().y - a * tr.height() * 0.6)
            })
            .collect();
        p.add(egui::Shape::line(pts, st(1.2, col)));
        // Segmented bar with ticks at the low / high sync bands.
        let bar = Rect::from_min_max(
            Pos2::new(r.min.x + 10.0 * s, r.max.y - 24.0 * s),
            Pos2::new(r.max.x - 10.0 * s, r.max.y - 14.0 * s),
        );
        let segs = 25;
        let sw = bar.width() / segs as f32;
        for i in 0..segs {
            let on = (i as f32 + 0.5) / segs as f32 <= sync;
            let sr = Rect::from_min_size(
                Pos2::new(bar.min.x + i as f32 * sw, bar.min.y),
                Vec2::new(sw - 1.5 * s, bar.height()),
            );
            p.rect_filled(sr, 0.0, if on { col } else { Color32::from_rgb(40, 20, 6) });
        }
        for (f, l) in [(0.0, "0"), (0.45, "45"), (0.85, "85"), (1.0, "100")] {
            let x = bar.min.x + f * bar.width();
            p.line_segment([Pos2::new(x, bar.max.y + 1.0), Pos2::new(x, bar.max.y + 4.0 * s)], st(1.0, AMBER_DIM));
            p.text(Pos2::new(x, bar.max.y + 3.0 * s), Align2::CENTER_TOP, l, FontId::monospace(7.0 * s), AMBER_DIM);
        }
    }

    fn emergency_strip(&self, p: &Painter, view: Rect, s: f32) {
        if (self.clock * 1.6).fract() > 0.7 {
            return;
        }
        let c = Pos2::new(view.center().x + 60.0 * s, view.min.y + 22.0 * s);
        let r = Rect::from_center_size(c, Vec2::new(120.0 * s, 20.0 * s));
        frame(p, octagon(r, 5.0 * s), with_alpha(RED, 0.9), st(1.0, AMBER));
        condensed(p, r.center(), Align2::CENTER_CENTER, "EMERGENCY", 15.0 * s, 0.72, 2, Color32::from_rgb(20, 2, 0));
    }

    #[allow(clippy::too_many_arguments)]
    fn banner(&self, p: &Painter, view: Rect, b: Banner, left: f32, age: f32, angels: usize, s: f32) {
        // Blink hard while it lands, then hold and fade.
        if age < 1.2 && (age * 6.0).fract() > 0.62 {
            return;
        }
        let a = (left / 0.5).min(1.0);
        let (title, sub, col) = match b {
            Banner::PatternBlue => (
                "PATTERN BLUE",
                format!(
                    "ANGEL CONFIRMED  -  {angels} TARGET{}  -  CODE 601",
                    if angels == 1 { "" } else { "S" }
                ),
                ORANGE,
            ),
            Banner::Off => return,
            Banner::Emergency => ("EMERGENCY", "CITY DEFENCE CRITICAL  -  ALL UNITS STAND BY".to_string(), RED),
        };
        let h = 84.0 * s;
        let band = Rect::from_center_size(
            Pos2::new(view.center().x, view.min.y + view.height() * 0.36),
            Vec2::new(view.width(), h),
        );
        p.rect_filled(band, 0.0, with_alpha(Color32::from_rgba_premultiplied(6, 2, 0, 225), a));
        let stripe = 7.0 * s;
        hazard(p, Rect::from_min_size(band.min, Vec2::new(band.width(), stripe)), with_alpha(col, a));
        hazard(
            p,
            Rect::from_min_size(Pos2::new(band.min.x, band.max.y - stripe), Vec2::new(band.width(), stripe)),
            with_alpha(col, a),
        );
        let tr = condensed(p, band.center() - Vec2::new(0.0, 8.0 * s), Align2::CENTER_CENTER, title, 50.0 * s, 0.66, 3, with_alpha(col, a));
        p.rect_stroke(
            tr.expand2(Vec2::new(10.0 * s, 0.0)),
            0.0,
            st(1.5, with_alpha(col, a)),
            egui::StrokeKind::Outside,
        );
        p.text(
            Pos2::new(band.center().x, tr.max.y + 4.0 * s),
            Align2::CENTER_TOP,
            sub,
            FontId::monospace(10.0 * s),
            with_alpha(AMBER, a),
        );
    }
}

fn tag_text(mission: &Mission, m: &Mech) -> (String, String) {
    let (hp, max) = m.total_hp();
    let pct = (100.0 * hp / max.max(1.0)).round();
    match m.alien {
        Some(kind) => (
            format!("ANGEL  {}", kind.label().to_uppercase()),
            format!("PATTERN BLUE  {pct:.0}%{}", if m.at_field > 0 { "  AT" } else { "" }),
        ),
        None => {
            let sync = m.pilot_id.and_then(|id| mission.pilot(id)).map_or(0, |p| p.sync_percent());
            (format!("EVA  {}", m.name.to_uppercase()), format!("SYNC {sync}%  HP {pct:.0}%"))
        }
    }
}

/// Display target for MAGI: a hovered living Angel, otherwise the selected target.
fn magi_target(mission: &Mission, selected: u32, hover: Option<glam::IVec2>) -> u32 {
    hover
        .and_then(|cell| {
            mission
                .living_mechs(Team::Enemy)
                .find(|m| m.alien.is_some() && m.position == cell)
                .map(|m| m.id)
        })
        .unwrap_or(selected)
}

fn magi_target_name(mission: &Mission, target: u32) -> String {
    mission
        .mech(target)
        .filter(|m| !m.destroyed)
        .map(|m| format!("TARGET  {}", m.name.to_uppercase()))
        .unwrap_or_else(|| "TARGET  --".to_string())
}

/// MAGI verdict on the selected unit attacking the displayed target at limb.
/// MELCHIOR weighs reach, BALTHASAR the pilot, CASPER the expected effect.
/// Read-only: uses the same strike outcome and stand as the attack card.
fn votes(mission: &Mission, player: u32, enemy: u32, limb: LimbKind, plan: &feel::PlannedMove) -> [Vote; 3] {
    let mut v = [
        Vote { name: "MELCHIOR", num: 1, ok: None, line: "--".into() },
        Vote { name: "BALTHASAR", num: 2, ok: None, line: "--".into() },
        Vote { name: "CASPER", num: 3, ok: None, line: "--".into() },
    ];
    let (Some(a), Some(t)) = (mission.mech(player), mission.mech(enemy)) else {
        return v;
    };
    if mission.phase != TurnPhase::Player || a.destroyed || t.destroyed || a.team != Team::Player {
        let why = if mission.phase != TurnPhase::Player { "ENEMY PHASE" } else { "NO TARGET" };
        for x in &mut v {
            x.line = why.into();
        }
        return v;
    }
    let (from, facing) = plan.stand(mission, a);
    let dist = Grid::manhattan(from, t.position);
    let range = a.attack_range();
    v[0].ok = Some(dist <= range && a.can_act());
    v[0].line = if a.can_act() { format!("RANGE {dist}/{range}") } else { "ACTED".into() };
    let pilot = a.pilot_id.and_then(|id| mission.pilot(id));
    let (refuse, stress) = pilot.map_or((0.0, 0.0), |p| (p.refuse_chance(), p.stress));
    v[1].ok = Some(refuse < 0.15 && stress < 0.75);
    v[1].line = if refuse > 0.0 {
        format!("REFUSE RISK {:.0}%", refuse * 100.0)
    } else {
        format!("STRESS {:.0}%", stress * 100.0)
    };
    let outcome = mission.strike_outcome(player, enemy, from, facing);
    if t.at_field > 0 {
        v[2].ok = Some(false);
        v[2].line = if outcome.as_ref().is_some_and(|o| o.blocked && o.hit_chance == 0.0) {
            format!("AT {}/{} · NEUTRALIZE", t.at_field, t.at_field_max())
        } else {
            format!("AT FIELD {}/{}", t.at_field, t.at_field_max())
        };
    } else {
        v[2].ok = Some(true);
        v[2].line = match outcome {
            Some(o) => format!("DMG {} · {}", o.damage.round() as u32, limb.to_string().to_uppercase()),
            None => "--".into(),
        };
    }
    v
}
