//! SRW-style phase wipes (PLAYER PHASE / ENEMY PHASE) with a turn counter
//! flourish, and the mission result screen (rank, damage dealt, sync peaks,
//! city damage, turns, pilot busts). Display-only: driven by the mission's
//! phase and turn, its won/lost state and the strike results; never blocks
//! input (painted on the overlay layer only).

use super::art::Art;
use super::cutin::slanted;
use super::draw::*;
use crate::combat::{Mission, TurnPhase};
use crate::units::Team;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Vec2};
use std::collections::HashMap;

const WIPE_SECS: f32 = 0.8;
const WIPE_IN: f32 = 0.12;
/// The result screen waits for the kill cross, then fades in (autoplay
/// quits 3.2 s after the verdict, so it is on screen before that).
const RESULT_DELAY: f32 = 1.2;
const RESULT_FADE: f32 = 0.35;

const BLUE: Color32 = Color32::from_rgb(40, 110, 255);

pub struct Phases {
    last: Option<(bool, u32)>,
    /// Age of the current wipe: (player phase?, turn, age).
    wipe: Option<(bool, u32, f32)>,
    /// Seconds since the verdict, and whether it was a win.
    end: Option<(bool, f32)>,
    dealt: u32,
    sync_peak: HashMap<u32, f32>,
    evas_at_start: usize,
    /// A cut-in is on screen: the wipe waits (held and hidden).
    busy: bool,
}

impl Phases {
    pub fn new() -> Self {
        Self { last: None, wipe: None, end: None, dealt: 0, sync_peak: HashMap::new(), evas_at_start: 0, busy: false }
    }

    /// Damage from a strike; counted when a player unit dealt it.
    pub fn strike(&mut self, mission: &Mission, attacker_id: u32, dmg: u32) {
        if mission.mech(attacker_id).is_some_and(|m| m.team == Team::Player) {
            self.dealt += dmg;
        }
    }

    /// 'busy': a cut-in is on screen, so a pending wipe waits for it.
    pub fn observe(&mut self, mission: &Mission, dt: f32, busy: bool) {
        self.busy = busy;
        if self.evas_at_start == 0 {
            self.evas_at_start = mission.mechs.iter().filter(|m| m.team == Team::Player).count();
        }
        for p in &mission.pilots {
            let e = self.sync_peak.entry(p.id).or_insert(0.0);
            *e = e.max(p.sync);
        }
        if let Some((_, age)) = &mut self.end {
            // The result waits for a cut-in or a death cross, so the last
            // kill's DESTROYED plate gets its moment first.
            if !busy {
                *age += dt;
            }
        } else if mission.is_won() || mission.is_lost() {
            self.end = Some((mission.is_won(), 0.0));
            self.wipe = None;
        }
        if let Some((_, _, age)) = &mut self.wipe {
            if !busy {
                *age += dt;
            }
            if *age > WIPE_SECS {
                self.wipe = None;
            }
        }
        let now = (mission.phase == TurnPhase::Player, mission.turn);
        if self.end.is_none() && self.last != Some(now) {
            self.wipe = Some((now.0, now.1, 0.0));
        }
        self.last = Some(now);
    }

    /// The phase wipe and turn flourish.
    pub fn show_wipe(&self, p: &Painter, view: Rect, s: f32) {
        let Some((player, turn, age)) = self.wipe.filter(|_| !self.busy) else {
            return;
        };
        let ease = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
        let u_in = ease(age / WIPE_IN);
        let u_out = ease((age - (WIPE_SECS - WIPE_IN)) / WIPE_IN);
        let col = if player { BLUE } else { RED };
        let dir = if player { 1.0 } else { -1.0 };
        let cy = view.min.y + view.height() * 0.34;
        let h = 74.0 * s;
        let slope = 14.0 * s;
        // The band sweeps in from one side and leaves by the other.
        let wv = view.width() + 2.0 * slope;
        let (a, b) = if dir > 0.0 {
            (view.min.x - slope + wv * u_out, view.min.x - slope + wv * u_in)
        } else {
            (view.max.x + slope - wv * u_in, view.max.x + slope - wv * u_out)
        };
        if b - a < 1.0 {
            return;
        }
        let band = vec![Pos2::new(a + slope, cy - h * 0.5), Pos2::new(b + slope, cy - h * 0.5), Pos2::new(b - slope, cy + h * 0.5), Pos2::new(a - slope, cy + h * 0.5)];
        p.add(Shape::convex_polygon(band, with_alpha(Color32::from_rgb(col.r() / 4, col.g() / 4, col.b() / 4), 0.82), st(0.0, col)));
        for (y, w) in [(cy - h * 0.5, 3.0), (cy + h * 0.5, 3.0), (cy - h * 0.5 - 6.0 * s, 1.0), (cy + h * 0.5 + 6.0 * s, 1.0)] {
            p.line_segment([Pos2::new(a, y), Pos2::new(b, y)], st(w * s, col));
        }
        // Speed streaks inside the band.
        for i in 0..14 {
            let fy = cy - h * 0.4 + (i as f32 * 0.37).fract() * h * 0.8;
            let fx = a + ((i as f32 * 0.618 + age * 3.0 * dir).rem_euclid(1.0)) * (b - a);
            p.line_segment([Pos2::new(fx, fy), Pos2::new(fx - dir * 60.0 * s, fy)], st(1.0, with_alpha(Color32::WHITE, 0.25)));
        }
        let label = if player { "PLAYER PHASE" } else { "ANGEL PHASE" };
        let tx = view.center().x - 40.0 * s + dir * 50.0 * s * (1.0 - u_in);
        let size = 52.0 * s;
        let painter = p.with_clip_rect(Rect::from_x_y_ranges(a.max(view.min.x)..=b.min(view.max.x), view.y_range()));
        slanted(&painter, Pos2::new(tx + 3.0 * s, cy + 3.0 * s), label, size, Color32::BLACK, Align2::CENTER_CENTER);
        slanted(&painter, Pos2::new(tx, cy), label, size, Color32::WHITE, Align2::CENTER_CENTER);
        // Turn flourish: a hex badge that pops in with an expanding ring.
        let k = ease(age / 0.25);
        let c = Pos2::new((tx + 175.0 * s).min(view.max.x - 50.0 * s), cy);
        let fade = 1.0 - u_out;
        let ring = 26.0 * s + age * 120.0 * s;
        p.circle_stroke(c, ring, st(2.0 * s, with_alpha(col, (1.0 - age / WIPE_SECS).max(0.0) * 0.9)));
        let r = 30.0 * s * (1.6 - 0.6 * k);
        let hex: Vec<Pos2> = (0..6).map(|i| {
            let t = std::f32::consts::TAU * (i as f32 + 0.5) / 6.0;
            c + Vec2::new(t.cos(), t.sin()) * r
        }).collect();
        p.add(Shape::convex_polygon(hex, with_alpha(INK, fade), st(2.0 * s, with_alpha(AMBER, fade))));
        p.text(c + Vec2::new(0.0, -r * 0.55), Align2::CENTER_CENTER, "TURN", FontId::monospace(8.0 * s * (r / (30.0 * s))), with_alpha(AMBER, fade));
        slanted(p, c + Vec2::new(0.0, r * 0.12), &turn.to_string(), 26.0 * s * (r / (30.0 * s)), with_alpha(Color32::WHITE, fade), Align2::CENTER_CENTER);
    }

    /// The turn's wipe has not finished (or not yet started): the enemy
    /// phase waits for it, so the banner lands before the first Angel acts.
    pub fn wipe_pending(&self, mission: &Mission) -> bool {
        self.end.is_none() && (self.wipe.is_some() || self.last != Some((mission.phase == TurnPhase::Player, mission.turn)))
    }

    /// A phase wipe is on screen.
    pub fn wipe_visible(&self) -> bool {
        !self.busy && self.wipe.is_some_and(|(_, _, age)| age > 0.0)
    }

    /// The displayed result, available from the moment the result screen appears.
    pub fn completed_result(&self, mission: &Mission) -> Option<crate::base::MissionResult> {
        if !self.result_visible() {
            return None;
        }
        let (won, _) = self.end?;
        Some(crate::base::MissionResult {
            won,
            rank: self.rank(mission, won).0.chars().next().unwrap_or('C'),
            turns: mission.turn,
            city_damage: (100.0 - mission.city_hp).clamp(0.0, 100.0),
            evas_lost: self
                .evas_at_start
                .saturating_sub(mission.living_mechs(Team::Player).count()) as u32,
        })
    }

    /// The result screen is up (or fading in).
    pub fn result_visible(&self) -> bool {
        self.end.is_some_and(|(_, age)| age > RESULT_DELAY)
    }

    /// Rank from turns, city damage and Evas lost; defeat is always C.
    fn rank(&self, mission: &Mission, won: bool) -> (&'static str, Color32) {
        if !won {
            return ("C", AMBER_DIM);
        }
        let lost = self.evas_at_start.saturating_sub(mission.living_mechs(Team::Player).count());
        let city = (100.0 - mission.city_hp).max(0.0);
        let score = 100.0 - (mission.turn.saturating_sub(3) as f32) * 6.0 - city * 0.6 - lost as f32 * 25.0;
        match score {
            x if x >= 85.0 => ("S", Color32::from_rgb(255, 214, 80)),
            x if x >= 70.0 => ("A", AMBER),
            x if x >= 50.0 => ("B", CYAN),
            _ => ("C", AMBER_DIM),
        }
    }

    /// The mission result screen.
    pub fn show_result(&self, p: &Painter, view: Rect, s: f32, mission: &Mission, art: Option<&Art>) {
        let Some((won, age)) = self.end else {
            return;
        };
        let a = ((age - RESULT_DELAY) / RESULT_FADE).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        p.rect_filled(view, 0.0, Color32::from_black_alpha((150.0 * a) as u8));
        let w = (view.width() - 30.0 * s).min(560.0 * s);
        let h = 320.0 * s;
        let slide = (1.0 - a) * 30.0 * s;
        let r = Rect::from_center_size(view.center() + Vec2::new(0.0, slide), Vec2::new(w, h));
        let accent = if won { AMBER } else { RED };
        frame(p, octagon(r, 16.0 * s), with_alpha(INK, a), st(1.6 * s, with_alpha(accent, a)));
        let head = if won { "MISSION COMPLETE" } else { "MISSION FAILED" };
        condensed(p, Pos2::new(r.center().x, r.min.y + 10.0 * s), Align2::CENTER_TOP, head, 30.0 * s, 0.76, 2, with_alpha(accent, a));
        p.line_segment([Pos2::new(r.min.x + 20.0 * s, r.min.y + 50.0 * s), Pos2::new(r.max.x - 20.0 * s, r.min.y + 50.0 * s)], st(1.0, with_alpha(AMBER_DIM, a)));

        // Rank badge.
        let (rank, rcol) = self.rank(mission, won);
        let rc = Pos2::new(r.min.x + 70.0 * s, r.min.y + 112.0 * s);
        let pop = 1.0 + (1.0 - ((age - RESULT_DELAY - 0.2) / 0.25).clamp(0.0, 1.0)) * 0.5;
        let rr = 44.0 * s * pop;
        let hex: Vec<Pos2> = (0..6).map(|i| {
            let t = std::f32::consts::TAU * (i as f32) / 6.0;
            rc + Vec2::new(t.cos(), t.sin()) * rr
        }).collect();
        p.add(Shape::convex_polygon(hex, with_alpha(Color32::from_rgb(20, 12, 4), a), st(2.5 * s, with_alpha(rcol, a))));
        slanted(p, rc + Vec2::new(0.0, 2.0 * s), rank, 64.0 * s * pop, with_alpha(rcol, a), Align2::CENTER_CENTER);
        p.text(rc + Vec2::new(0.0, rr + 10.0 * s), Align2::CENTER_CENTER, "RANK", FontId::monospace(10.0 * s), with_alpha(AMBER_DIM, a));

        // Stats.
        let lost = self.evas_at_start.saturating_sub(mission.living_mechs(Team::Player).count());
        let rows = [
            ("TURNS", mission.turn.to_string()),
            ("DAMAGE DEALT", self.dealt.to_string()),
            ("CITY DAMAGE", format!("{:.0}%", (100.0 - mission.city_hp).clamp(0.0, 100.0))),
            ("EVAS LOST", lost.to_string()),
        ];
        let sx = r.min.x + 140.0 * s;
        for (i, (k, v)) in rows.iter().enumerate() {
            let y = r.min.y + 66.0 * s + i as f32 * 22.0 * s;
            p.text(Pos2::new(sx, y), Align2::LEFT_TOP, *k, FontId::monospace(12.0 * s), with_alpha(AMBER_DIM, a));
            p.text(Pos2::new(r.max.x - 24.0 * s, y), Align2::RIGHT_TOP, v, FontId::monospace(14.0 * s), with_alpha(Color32::WHITE, a));
            p.line_segment([Pos2::new(sx, y + 18.0 * s), Pos2::new(r.max.x - 24.0 * s, y + 18.0 * s)], st(0.5, with_alpha(AMBER_DIM, a * 0.6)));
        }

        // Pilot busts with sync peaks.
        let n = mission.pilots.len().max(1) as f32;
        let slot = (w - 40.0 * s) / n;
        let bh = 112.0 * s;
        for (i, pl) in mission.pilots.iter().enumerate() {
            let x0 = r.min.x + 20.0 * s + slot * i as f32;
            let br = Rect::from_min_size(Pos2::new(x0, r.max.y - bh - 12.0 * s), Vec2::new(bh * 200.0 / 240.0, bh));
            if let Some(t) = art.and_then(|art| art.pilot(pl.id)) {
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                p.image(t.id(), br, uv, Color32::from_white_alpha((255.0 * a) as u8));
            }
            // The pilot's Eva bust, ghosted at the slot's right end.
            if let (Some(art), Some(m)) = (art, mission.mechs.iter().find(|m| m.pilot_id == Some(pl.id))) {
                // Right of the name / sync column (about 110 pt wide), never under it.
                // When the slot is narrow, keep a 72 pt minimum and slide it
                // left behind the column, dimmer so the text stays legible.
                let ex = br.max.x + 122.0 * s;
                let right = x0 + slot - 10.0 * s;
                let room = (right - ex).max(0.0);
                let eh = (bh * 0.8).min(room * 230.0 / 260.0).max(72.0 * s);
                let ew = eh * 260.0 / 230.0;
                let squeezed = ex + ew > right;
                let ex = if squeezed { (right - ew).max(br.max.x) } else { ex };
                let er = Rect::from_min_size(Pos2::new(ex, br.max.y - eh), Vec2::new(ew, eh));
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                let alpha = if squeezed { 90.0 } else { 150.0 };
                p.image(art.eva(m.id).id(), er, uv, Color32::from_white_alpha((alpha * a) as u8));
            }
            p.line_segment([br.left_bottom(), Pos2::new(x0 + slot - 10.0 * s, br.max.y)], st(1.5 * s, with_alpha(accent, a)));
            let peak = self.sync_peak.get(&pl.id).copied().unwrap_or(pl.sync);
            condensed(p, Pos2::new(br.max.x + 8.0 * s, br.min.y + 34.0 * s), Align2::LEFT_TOP, &pl.name.to_uppercase(), 18.0 * s, 0.78, 1, with_alpha(Color32::WHITE, a));
            p.text(Pos2::new(br.max.x + 8.0 * s, br.min.y + 60.0 * s), Align2::LEFT_TOP, "SYNC PEAK", FontId::monospace(9.0 * s), with_alpha(AMBER_DIM, a));
            p.text(Pos2::new(br.max.x + 8.0 * s, br.min.y + 72.0 * s), Align2::LEFT_TOP, format!("{:.1}%", peak * 100.0), FontId::monospace(16.0 * s), with_alpha(CYAN, a));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::Base;

    #[test]
    fn result_becomes_recordable_when_the_result_screen_appears() {
        let mut mission = Mission::new_skirmish();
        let mut phases = Phases::new();
        let mut base = Base::new();
        phases.observe(&mission, 0.1, false);
        assert!(phases.completed_result(&mission).is_none());

        for m in &mut mission.mechs {
            if m.team == Team::Enemy || m.id == 1 {
                m.destroyed = true;
            }
        }
        mission.turn = 6;
        mission.city_hp = 89.0;
        phases.observe(&mission, 0.1, false);
        phases.observe(&mission, 5.0, true);
        assert!(phases.completed_result(&mission).is_none());
        phases.observe(&mission, RESULT_DELAY, false);
        assert!(phases.completed_result(&mission).is_none());
        phases.observe(&mission, 0.01, false);
        assert!(phases.result_visible());
        let result = phases.completed_result(&mission).unwrap();
        assert_eq!(result.turns, 6);
        assert_eq!(result.city_damage, 11.0);
        assert_eq!(result.evas_lost, 1);
        assert_eq!(result.rank, 'B');
        assert!(result.won);
        assert!(base.record(&mission, result.clone()));
        assert!(!base.record(&mission, result));
    }
}
