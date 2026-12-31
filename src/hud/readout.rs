//! G6-style damage readouts: world-space damage numbers that pop and fall
//! (with CRITICAL / AT FIELD BREAK / CORE CRACK / DESTROYED stamps), a NERV
//! limb-damage diagram beside the sync gauge, and an end-of-strike result
//! card. Display-only; fed by CombatFx::Result.

use super::cutin::slanted;
use super::draw::*;
use crate::combat::{CombatFx, Mission};
use crate::units::{LimbKind, Mech};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Vec2};
use glam::Vec3;

const POP_SECS: f32 = 1.25;
/// Pop age at which the fade begins; a held kill plate waits here.
const POP_HOLD_AT: f32 = 0.8;
const CARD_SECS: f32 = 2.4;
const SLIDE: f32 = 0.2;

struct Pop {
    world: Vec3,
    text: String,
    stamps: Vec<(&'static str, Color32)>,
    col: Color32,
    big: bool,
    /// Identical results merged into this one ('BLOCKED x3').
    count: u32,
    delay: f32,
    age: f32,
    /// AT Field absorb or shatter: park the stamp off the octagon.
    clear_field: bool,
}

struct Card {
    head: &'static str,
    head_col: Color32,
    who: String,
    dmg: u32,
    limb: LimbKind,
    limb_before: u8,
    limb_after: u8,
    sync: Option<(u8, u8)>,
    tag: Option<&'static str>,
    target: u32,
    delay: f32,
    age: f32,
}

#[derive(Default)]
pub struct Readouts {
    pops: Vec<Pop>,
    /// Pause between one queued number and the next.
    gap: f32,
    card: Option<Card>,
    /// A death cross is up: the DESTROYED plate holds.
    hold_kill: bool,
}

fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

pub fn limb_label(l: LimbKind) -> &'static str {
    match l {
        LimbKind::Torso => "TORSO",
        LimbKind::LeftArm => "L.ARM",
        LimbKind::RightArm => "R.ARM",
        LimbKind::LeftLeg => "L.LEG",
        LimbKind::RightLeg => "R.LEG",
    }
}

fn hp_col(ratio: f32) -> Color32 {
    if ratio <= 0.0 {
        Color32::from_rgb(70, 18, 14)
    } else if ratio < 0.34 {
        RED
    } else if ratio < 0.67 {
        AMBER
    } else {
        GREEN
    }
}

impl Readouts {
    /// A strike resolved. 'card_delay' keeps the card behind the cut-in.
    pub fn result(&mut self, mission: &Mission, fx: CombatFx, card_delay: f32, world: Vec3) {
        let CombatFx::Result {
            attacker_id, target_id, limb, dmg, absorbed, field_broke, crit, core, destroyed,
            limb_before, limb_after, sync_before, sync_after,
        } = fx
        else {
            return;
        };
        let (Some(a), Some(t)) = (mission.mech(attacker_id), mission.mech(target_id)) else {
            return;
        };
        let mut stamps = Vec::new();
        if field_broke {
            stamps.push(("AT FIELD BREAK", CYAN));
        }
        if core {
            stamps.push(("CORE CRACK", RED));
        }
        if crit {
            stamps.push(("CRITICAL", Color32::from_rgb(255, 224, 60)));
        }
        if destroyed {
            stamps.push(("DESTROYED", RED));
        }
        let (text, col) = if absorbed {
            ("BLOCKED".to_string(), CYAN)
        } else if crit || core {
            (format!("{dmg}"), Color32::from_rgb(255, 224, 60))
        } else {
            (format!("{dmg}"), Color32::WHITE)
        };
        // A kill shows the DESTROYED plate alone: whatever was queued (a
        // BLOCKED stamp, an earlier number) is dropped, and so is the number.
        if destroyed {
            self.pops.clear();
            self.gap = 0.0;
        }
        let text = if destroyed { String::new() } else { text };
        self.push_pop(world, text, stamps, col, crit || core || destroyed, destroyed);
        if !destroyed && (absorbed || field_broke) {
            if let Some(pop) = self.pops.last_mut() {
                pop.clear_field = true;
            }
        }
        let (head, head_col) = if destroyed {
            // The bold world stamp says DESTROYED; the card stays terse.
            ("KILL", RED)
        } else if absorbed {
            ("BLOCKED", CYAN)
        } else {
            ("HIT", AMBER)
        };
        let tag = if field_broke {
            Some("AT FIELD BREAK")
        } else if core {
            Some("CORE CRACK")
        } else if crit {
            Some("CRITICAL")
        } else {
            None
        };
        self.card = Some(Card {
            head,
            head_col,
            who: format!("{} > {}", a.name.to_uppercase(), t.name.to_uppercase()),
            dmg,
            limb,
            limb_before,
            limb_after,
            sync: (sync_before != sync_after || sync_before > 0).then_some((sync_before, sync_after)),
            tag,
            target: target_id,
            delay: card_delay.max(0.3),
            age: 0.0,
        });
    }

    /// Queue one number or stamp. A run of the same result (BLOCKED, BLOCKED,
    /// ...) is one stamp with a count, not a queue to sit through.
    fn push_pop(&mut self, world: Vec3, text: String, stamps: Vec<(&'static str, Color32)>, col: Color32, big: bool, destroyed: bool) {
        let merged = match self.pops.last_mut() {
            Some(last) if !destroyed && last.text == text && last.stamps.len() == stamps.len() && last.stamps.iter().zip(&stamps).all(|(x, y)| x.0 == y.0) && last.age < POP_SECS * 0.5 => {
                last.count += 1;
                last.age = last.age.min(0.2);
                true
            }
            _ => false,
        };
        if !merged {
            self.pops.push(Pop { world, text, stamps, col, big, count: 1, delay: 0.38, age: 0.0, clear_field: false });
        }
    }

    /// Review hook (GEOFRONT_STAMP_DEMO): three blocked hits in a row, which
    /// merge into one 'BLOCKED x3' stamp.
    pub fn demo_chain(&mut self, world: Vec3) {
        for _ in 0..3 {
            self.push_pop(world, "BLOCKED".to_string(), Vec::new(), CYAN, false, false);
        }
    }

    /// Keep the DESTROYED plate up while a death cross is on screen.
    pub fn set_hold_kill(&mut self, hold: bool) {
        // The beat is over: the DESTROYED plate goes with the cross, no fade.
        if self.hold_kill && !hold {
            self.pops.retain(|p| !p.stamps.iter().any(|(t, _)| *t == "DESTROYED"));
        }
        self.hold_kill = hold;
    }

    pub fn tick(&mut self, dt: f32) {
        // Numbers come out one at a time with a short gap; the queue runs
        // faster the longer it is.
        let pops_len = self.pops.len();
        if self.gap > 0.0 {
            self.gap -= dt;
        } else if let Some(p) = self.pops.first_mut() {
            let queued = pops_len > 1;
            if p.delay > 0.0 {
                p.delay -= dt;
            } else {
                // Long queues run faster still: 1x alone, 1.8x for two, then up to 3.4x.
                p.age += dt * if queued { 1.8 + 0.8 * (pops_len as f32 - 2.0).clamp(0.0, 2.0) } else { 1.0 };
                // The kill plate sits in the corner at full strength for as long
                // as the death cross is up, and fades once it is gone.
                if self.hold_kill && p.stamps.iter().any(|(t, _)| *t == "DESTROYED") {
                    p.age = p.age.min(POP_HOLD_AT);
                }
            }
            if self.pops[0].age >= POP_SECS {
                self.pops.remove(0);
                self.gap = if self.pops.len() > 2 { 0.05 } else { 0.14 };
            }
        }
        if let Some(c) = &mut self.card {
            if c.delay > 0.0 {
                c.delay -= dt;
            } else {
                c.age += dt;
            }
            if c.age >= CARD_SECS {
                self.card = None;
            }
        }
    }

    /// Limb that was just hit on 'unit' (blinks in the diagram).
    fn flash(&self, unit: u32) -> Option<(LimbKind, f32)> {
        let c = self.card.as_ref()?;
        (c.target == unit && c.delay <= 0.0 && c.limb_after < c.limb_before).then_some((c.limb, c.age))
    }

    pub fn show(&self, p: &Painter, view: Rect, s: f32, project: &dyn Fn(Vec3) -> Option<Pos2>, unit: Option<&Mech>, clock: f32, away: bool) {
        if let Some(m) = unit {
            self.diagram(p, view, m, s, clock);
        }
        for pop in self.pops.iter().take(1).filter(|q| q.delay <= 0.0 && self.gap <= 0.0) {
            self.pop(p, pop, s, project, view, away);
        }
        if let Some(c) = self.card.as_ref().filter(|c| c.delay <= 0.0) {
            self.card(p, view, c, s);
        }
    }

    fn pop(&self, p: &Painter, pop: &Pop, s: f32, project: &dyn Fn(Vec3) -> Option<Pos2>, view: Rect, away: bool) {
        // A kill under the establishing shot: the plate leaves the cross and
        // its base, to the top-left corner, a little smaller.
        let corner = away && pop.stamps.iter().any(|(t, _)| *t == "DESTROYED");
        let s = if corner { s * 0.8 } else { s };
        let parked = !corner && (pop.clear_field || pop.text == "BLOCKED"
            || (!pop.stamps.iter().any(|(t, _)| *t == "DESTROYED")
                && pop.stamps.iter().any(|(t, _)| *t == "AT FIELD BREAK")));
        let Some(base) = project(pop.world).or((corner || parked).then(|| view.center())) else {
            return;
        };
        let label = if pop.count > 1 { format!("{} x{}", pop.text, pop.count) } else { pop.text.clone() };
        let t = pop.age;
        // Pop (overshoot), then rise and fall under gravity; fade at the end.
        // Parked field stamps start at their final size and position.
        let scale = if parked {
            1.0
        } else {
            1.0 + 0.9 * (1.0 - t / 0.14).max(0.0) + 0.06 * (t * 30.0).sin() * (1.0 - t / 0.5).max(0.0)
        };
        let rise = 190.0 * t - 330.0 * t * t;
        let fade = (1.0 - (t - 0.8) / (POP_SECS - 0.8)).clamp(0.0, 1.0);
        let size = (if pop.big { 58.0 } else { 46.0 }) * s * scale;
        // Left of the target (callout tags go up and right), but flipped to
        // the right near the left edge or under the MAGI panel. Then clamped
        // by the measured width of the widest label, below the MAGI panel and
        // above the bottom HUD strip (sync gauge / unit status).
        let stamp_sz = |txt: &str| if *txt == *"DESTROYED" { 26.0 * s } else { 19.0 * s };
        let half = pop
            .stamps
            .iter()
            .map(|(txt, _)| {
                let g = p.layout_no_wrap(txt.to_string(), FontId::proportional(stamp_sz(txt)), Color32::WHITE);
                g.size().x * 0.5 + 24.0 * s
            })
            .fold(p.layout_no_wrap(label.clone(), FontId::proportional(size), Color32::WHITE).size().x * 0.5, f32::max)
            + 8.0 * s;
        let num_h = if label.is_empty() { size * 0.25 } else { size * 1.15 };
        let above = num_h + pop.stamps.len() as f32 * 34.0 * s + 12.0 * s;
        let magi = Rect::from_min_size(view.min, Vec2::new(330.0 * s, 170.0 * s));
        let left = base + Vec2::new(-90.0 * s, -rise * s);
        let flip = left.x - half < view.min.x || magi.expand(half).contains(left);
        let mut pos = if flip { base + Vec2::new(90.0 * s, -rise * s) } else { left };
        pos.x = pos.x.clamp(view.min.x + half, (view.max.x - half).max(view.min.x + half));
        let bottom = view.max.y - 104.0 * s;
        pos.y = pos.y.clamp(view.min.y + above, bottom.max(view.min.y + above));
        if pos.x - half < magi.max.x && pos.y - above < magi.max.y {
            pos.y = (magi.max.y + above).min(bottom.max(magi.max.y + above));
        }
        if corner {
            pos = Pos2::new(view.min.x + half + 18.0 * s, view.min.y + above + 18.0 * s);
        } else if parked {
            // The shatter octagon sits on the target. Park BLOCKED / AT FIELD
            // BREAK at the upper right of the battle view, clear of it.
            pos = Pos2::new(
                (view.max.x - half - 16.0 * s).max(view.min.x + half),
                (view.min.y + above + 28.0 * s).min(bottom.max(view.min.y + above)),
            );
        }
        let col = with_alpha(pop.col, fade);
        // Hard drop shadow, then the number.
        if !label.is_empty() {
            slanted(p, pos + Vec2::new(3.0 * s, 3.0 * s), &label, size, with_alpha(Color32::BLACK, fade * 0.9), Align2::CENTER_BOTTOM);
            slanted(p, pos, &label, size, col, Align2::CENTER_BOTTOM);
        }
        // Stamps stack above the number and slam in with a little shake.
        for (i, (txt, c)) in pop.stamps.iter().enumerate() {
            let k = if parked { 1.0 } else { ease_out((t - 0.05 * i as f32) / 0.12) };
            if k <= 0.0 {
                continue;
            }
            let shake = if parked { 0.0 } else { (t * 70.0).sin() * 3.0 * s * (1.0 - t / 0.35).max(0.0) };
            let sz = stamp_sz(txt) * (1.6 - 0.6 * k);
            let y = pos.y - num_h - i as f32 * 34.0 * s;
            // DESTROYED is the lethal beat: solid red plate, white text, full
            // opacity (the result card shows only a small tag for it).
            let kill = *txt == "DESTROYED";
            let c = if kill { Color32::WHITE } else { with_alpha(*c, fade) };
            let w = p.layout_no_wrap(txt.to_string(), FontId::proportional(sz), Color32::WHITE).size().x + 22.0 * s;
            let r = Rect::from_center_size(Pos2::new(pos.x + shake, y), Vec2::new(w, sz * 1.3));
            let skew = 6.0 * s;
            p.add(Shape::convex_polygon(
                vec![
                    Pos2::new(r.min.x + skew, r.min.y),
                    Pos2::new(r.max.x + skew, r.min.y),
                    Pos2::new(r.max.x - skew, r.max.y),
                    Pos2::new(r.min.x - skew, r.max.y),
                ],
                if kill { RED } else { with_alpha(Color32::BLACK, fade * 0.88) },
                st(if kill { 2.4 } else { 1.6 }, c),
            ));
            slanted(p, r.center(), txt, sz, c, Align2::CENTER_CENTER);
        }
    }

    /// NERV-style limb diagram of 'm', coloured per part HP.
    fn diagram(&self, p: &Painter, view: Rect, m: &Mech, s: f32, clock: f32) {
        let r = Rect::from_min_size(
            Pos2::new(view.min.x + 212.0 * s, view.max.y - 92.0 * s),
            Vec2::new(112.0 * s, 82.0 * s),
        );
        frame(p, octagon(r, 9.0 * s), INK, st(1.2, AMBER_DIM));
        condensed(p, r.min + Vec2::new(9.0 * s, 4.0 * s), Align2::LEFT_TOP, "UNIT STATUS", 10.0 * s, 0.78, 1, AMBER);
        let flash = self.flash(m.id).filter(|(_, age)| (age * 9.0).fract() < 0.6);
        let col_of = |k: LimbKind| -> Color32 {
            if flash.is_some_and(|(l, _)| l == k) {
                Color32::WHITE
            } else {
                hp_col(m.limb_ratio(k))
            }
        };
        let c = Pos2::new(r.min.x + 33.0 * s, r.min.y + 49.0 * s);
        let u = s;
        let part = |p: &Painter, k: LimbKind, pts: Vec<Pos2>| {
            let col = col_of(k);
            p.add(Shape::convex_polygon(pts, with_alpha(col, 0.78), st(1.0, with_alpha(col, 1.0))));
        };
        let o = |x: f32, y: f32| c + Vec2::new(x, y) * u;
        // Head (decorative: follows the torso).
        part(p, LimbKind::Torso, vec![o(-4.0, -30.0), o(4.0, -30.0), o(6.0, -23.0), o(-6.0, -23.0)]);
        // Torso: tapered chest.
        part(p, LimbKind::Torso, vec![o(-13.0, -21.0), o(13.0, -21.0), o(10.0, -2.0), o(-10.0, -2.0)]);
        // Arms (screen-left is the mech's left, for readability).
        part(p, LimbKind::LeftArm, vec![o(-15.0, -21.0), o(-24.0, -17.0), o(-26.0, 0.0), o(-20.0, 0.0), o(-18.0, -14.0)]);
        part(p, LimbKind::RightArm, vec![o(15.0, -21.0), o(24.0, -17.0), o(26.0, 0.0), o(20.0, 0.0), o(18.0, -14.0)]);
        // Legs.
        part(p, LimbKind::LeftLeg, vec![o(-9.0, 1.0), o(-1.5, 1.0), o(-2.0, 22.0), o(-10.0, 22.0)]);
        part(p, LimbKind::RightLeg, vec![o(9.0, 1.0), o(1.5, 1.0), o(2.0, 22.0), o(10.0, 22.0)]);
        // Right column: per-part percent.
        let rows = [
            (LimbKind::Torso, "TOR"),
            (LimbKind::LeftArm, "L.A"),
            (LimbKind::RightArm, "R.A"),
            (LimbKind::LeftLeg, "L.L"),
            (LimbKind::RightLeg, "R.L"),
        ];
        for (i, (k, lab)) in rows.iter().enumerate() {
            let y = r.min.y + 19.0 * s + i as f32 * 11.5 * s;
            let ratio = m.limb_ratio(*k);
            let col = hp_col(ratio);
            p.text(Pos2::new(r.min.x + 64.0 * s, y), Align2::LEFT_TOP, *lab, FontId::monospace(8.0 * s), AMBER_DIM);
            let txt = if ratio <= 0.0 { "LOST".to_string() } else { format!("{:3.0}", ratio * 100.0) };
            let blink = ratio <= 0.0 && (clock * 2.0).fract() < 0.5;
            p.text(
                Pos2::new(r.max.x - 8.0 * s, y),
                Align2::RIGHT_TOP,
                txt,
                FontId::monospace(8.0 * s),
                if blink { with_alpha(col, 0.55) } else { col },
            );
        }
    }

    fn card(&self, p: &Painter, view: Rect, c: &Card, s: f32) {
        let w = 214.0 * s;
        let h = 94.0 * s;
        let slide = (1.0 - ease_out(c.age / SLIDE)) + ease_out((c.age - (CARD_SECS - SLIDE)) / SLIDE);
        let r = Rect::from_min_size(
            // Top right: clear of the bottom HUD strip, the MAGI panel (top
            // left) and the callout tags around the units.
            Pos2::new(view.max.x - 10.0 * s - w + slide * (w + 20.0 * s), view.min.y + 10.0 * s),
            Vec2::new(w, h),
        );
        frame(p, octagon(r, 9.0 * s), INK, st(1.4, c.head_col));
        let strip = Rect::from_min_size(r.min + Vec2::new(5.0 * s, 5.0 * s), Vec2::new(r.width() * 0.4, 18.0 * s));
        frame(p, octagon(strip, 5.0 * s), with_alpha(c.head_col, 0.9), st(1.0, c.head_col));
        condensed(p, strip.center(), Align2::CENTER_CENTER, c.head, 13.0 * s, 0.8, 1, Color32::from_rgb(6, 6, 6));
        if let Some(t) = c.tag {
            condensed(p, Pos2::new(r.max.x - 10.0 * s, r.min.y + 6.0 * s), Align2::RIGHT_TOP, t, 11.0 * s, 0.8, 1, c.head_col);
        }
        p.text(Pos2::new(r.min.x + 10.0 * s, r.min.y + 31.0 * s), Align2::LEFT_TOP, &c.who, FontId::monospace(8.5 * s), AMBER_DIM);
        let dmg = if c.head == "BLOCKED" { "0".to_string() } else { format!("-{}", c.dmg) };
        condensed(p, Pos2::new(r.min.x + 10.0 * s, r.min.y + 45.0 * s), Align2::LEFT_TOP, &dmg, 28.0 * s, 0.75, 2, Color32::WHITE);
        // Limb bar: before (dim) and after.
        let bx = r.min.x + 84.0 * s;
        let bar = Rect::from_min_size(Pos2::new(bx, r.min.y + 59.0 * s), Vec2::new(r.max.x - bx - 10.0 * s, 8.0 * s));
        p.text(Pos2::new(bx, r.min.y + 47.0 * s), Align2::LEFT_TOP, format!("{}  {}% > {}%", limb_label(c.limb), c.limb_before, c.limb_after), FontId::monospace(8.5 * s), AMBER);
        p.rect_filled(bar, 0.0, Color32::from_rgb(20, 14, 6));
        let fill = |pct: u8| Rect::from_min_size(bar.min, Vec2::new(bar.width() * pct as f32 / 100.0, bar.height()));
        p.rect_filled(fill(c.limb_before), 0.0, with_alpha(RED, 0.55));
        p.rect_filled(fill(c.limb_after), 0.0, hp_col(c.limb_after as f32 / 100.0));
        p.rect_stroke(bar, 0.0, st(0.8, AMBER_DIM), egui::StrokeKind::Inside);
        if let Some((a, b)) = c.sync {
            let d = b as i32 - a as i32;
            let col = if d < 0 { RED } else if d > 0 { CYAN } else { AMBER_DIM };
            p.text(
                Pos2::new(bx, r.min.y + 72.0 * s),
                Align2::LEFT_TOP,
                format!("SYNC {a}% > {b}%  ({d:+})"),
                FontId::monospace(8.5 * s),
                col,
            );
        }
    }
}
