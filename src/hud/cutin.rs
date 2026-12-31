//! SRW-style attack cut-ins (G5). A diagonal panel slides in over speed
//! lines with the pilot (or an Angel silhouette) and a big condensed attack
//! name, then slides out. Triggered by the CombatFx::Strike hook and timed
//! inside the strike window; purely presentational.

use super::draw::*;
use crate::characters::{portrait_initials, portrait_rgb};
use crate::combat::{Grid, Mission};
use crate::units::{AlienKind, LimbKind};
use egui::{epaint, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Vec2};

/// Length of a cut-in; the attack window is never shorter than ~1 s.
/// Two beats: the head close-up, then the raised-rifle body shot.
const PLAYER_SECS: f32 = 1.1;
/// When the player cut-in cuts from the head to the body shot.
const SPLIT: f32 = 0.5;
const ANGEL_SECS: f32 = 0.8;
/// Cut-in on a killing blow (before the cross rises).
const LETHAL_SECS: f32 = 0.5;
/// Slide in / out time.
const SLIDE: f32 = 0.1;
/// Pilot banner slide, long enough to read the motion.
const BANNER_SLIDE: f32 = 0.62;
const BANNER_SLIDE_OUT: f32 = 0.24;

struct Card {
    angel: Option<AlienKind>,
    title: String,
    sub: String,
    line: String,
    pilot: String,
    pilot_id: u32,
    mech_id: u32,
    attacker: u32,
    target: u32,
    /// Pilot stress when the strike landed, 0..1.
    stress: f32,
}

pub struct CutIn {
    clock: f32,
    t: f32,
    dur: f32,
    card: Option<Card>,
    /// The strike kills its target: a short cut-in and no camera push, so
    /// the light cross reads cleanly.
    lethal: bool,
}

impl CutIn {
    pub fn new() -> Self {
        Self { clock: 0.0, t: 0.0, dur: 0.0, card: None, lethal: false }
    }

    /// Start a cut-in for "attacker strikes target at limb".
    pub fn strike(&mut self, mission: &Mission, attacker: u32, target: u32, limb: LimbKind) {
        let (Some(a), Some(t)) = (mission.mech(attacker), mission.mech(target)) else {
            return;
        };
        let card = match a.alien {
            Some(kind) => Card {
                angel: Some(kind),
                title: "ANGEL ATTACK".into(),
                sub: format!("PATTERN BLUE  -  {}  >  {}", kind.label().to_uppercase(), t.name.to_uppercase()),
                line: match kind {
                    AlienKind::Splinter => "Long-range lance incoming!".into(),
                    AlienKind::Mass => "It's closing in, brace!".into(),
                },
                pilot: String::new(),
                pilot_id: 0,
                mech_id: a.id,
                attacker: a.id,
                target: t.id,
                stress: 0.0,
            },
            None => {
                let dist = Grid::manhattan(a.position, t.position);
                let title = if dist <= 1 {
                    "PROG KNIFE"
                } else if dist <= 2 {
                    "SONIC GLAIVE"
                } else if a.id % 2 == 0 {
                    "PALLET RIFLE"
                } else {
                    "POSITRON RIFLE"
                };
                let pilot = a.pilot_id.and_then(|id| mission.pilot(id));
                let name = pilot.map_or("PILOT".to_string(), |p| p.name.clone());
                let core = t.alien.is_some() && pilot.is_some_and(|p| p.can_see_core());
                Card {
                    angel: None,
                    title: title.into(),
                    sub: format!(
                        "EVA {}  >  {}  {}{}",
                        a.name.to_uppercase(),
                        t.name.to_uppercase(),
                        limb.to_string().to_uppercase(),
                        if core { "  -  CORE SIGHTED" } else { "" }
                    ),
                    line: format!("{name}: \"{}!\"", title_case(title)),
                    pilot: name,
                    pilot_id: a.pilot_id.unwrap_or(0),
                    mech_id: a.id,
                    attacker: a.id,
                    target: t.id,
                    stress: pilot.map_or(0.0, |p| p.stress),
                }
            }
        };
        self.lethal = t.destroyed;
        self.dur = if self.lethal {
            LETHAL_SECS
        } else if card.angel.is_some() {
            ANGEL_SECS
        } else {
            PLAYER_SECS
        };
        self.t = 0.0;
        self.card = Some(card);
    }

    /// 0..1 envelope for the 3D camera push-in while a cut-in runs.
    pub fn push_in(&self) -> f32 {
        if self.card.is_none() || self.lethal {
            return 0.0;
        }
        let u = self.t / self.dur;
        let k = (u / 0.22).min(1.0).min((1.0 - u) / 0.2).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        if self.card.as_ref().is_some_and(|c| c.angel.is_some()) { 0.6 * k } else { k }
    }


    /// Angel cut-in on screen, with the attacker and target ids.
    pub fn angel_strike(&self) -> Option<(u32, u32, f32)> {
        let card = self.card.as_ref()?;
        card.angel?;
        if self.t >= self.dur {
            return None;
        }
        Some((card.attacker, card.target, self.t))
    }

    /// Seconds until the running cut-in is gone.
    pub fn remaining(&self) -> f32 {
        if self.card.is_some() { (self.dur - self.t).max(0.0) } else { 0.0 }
    }

    pub fn tick(&mut self, dt: f32) {
        self.clock = (self.clock + dt) % 600.0;
        if self.card.is_some() {
            self.t += dt;
            if self.t >= self.dur {
                self.card = None;
            }
        }
    }

    /// A full-frame cut-in (player or Angel) is on screen.
    pub fn full_frame_on(&self) -> bool {
        self.card.is_some() && !self.lethal && self.t < self.dur
    }

    /// Full-frame painted cut-in. Player: two SRW beats, the Eva head
    /// close-up then a hard cut (white flash) to the raised-rifle body shot.
    /// Angel: its close-up (Splinter's whips animate through baked frames)
    /// on a red backdrop. Speed lines behind; the name in a bottom strip
    /// beside a bust, fitted so art and title never overlap. Returns false
    /// (use the band) until the illustrations are baked.
    fn full_frame(&self, p: &Painter, view: Rect, s: f32, art: &super::art::Art, card: &Card) -> bool {
        let second = card.angel.is_none() && self.t >= SPLIT;
        let tex = match card.angel {
            Some(kind) => art.angel_closeup(kind, self.t),
            None if second => art.attack(card.mech_id),
            None => art.closeup(card.mech_id),
        };
        let Some(tex) = tex else {
            return false;
        };
        let ease = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
        let a_in = ease(self.t / 0.08);
        let a_out = ease((self.t - (self.dur - 0.1)) / 0.1);
        let vis = a_in * (1.0 - a_out);
        if vis <= 0.0 {
            return true;
        }
        // Split: the art fills the top ~58% of the view; the live 3D scene
        // (the units and the hit) stays visible below the title strip.
        let full = view;
        let view = Rect::from_min_max(full.min, Pos2::new(full.max.x, full.min.y + full.height() * 0.58));
        let p = &p.with_clip_rect(view.intersect(p.clip_rect()));
        let w = view.width();
        let h = full.height();
        let angel = card.angel.is_some();
        // Painted backdrop, a different sky per unit: gradient sky, a glow on
        // the horizon, and drifting smoke wisps.
        let (top, bot, glow, smoke): ([f32; 3], [f32; 3], [f32; 3], [f32; 3]) = match (card.angel, card.mech_id % 2) {
            (Some(AlienKind::Mass), _) => ([0.07, 0.01, 0.03], [0.50, 0.10, 0.07], [1.0, 0.45, 0.25], [0.16, 0.04, 0.04]),
            (Some(_), _) => ([0.09, 0.02, 0.16], [0.60, 0.12, 0.45], [1.0, 0.5, 0.8], [0.2, 0.06, 0.2]),
            (None, 0) => ([0.10, 0.05, 0.24], [0.90, 0.43, 0.27], [1.0, 0.82, 0.47], [0.16, 0.08, 0.2]),
            (None, _) => ([0.03, 0.12, 0.24], [0.27, 0.67, 0.78], [0.78, 0.94, 1.0], [0.08, 0.16, 0.24]),
        };
        let col = |c: [f32; 3], a: f32| Color32::from_rgba_unmultiplied((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, (a * 255.0) as u8);
        let pm = |c: [f32; 3], a: f32| Color32::from_rgba_premultiplied((c[0] * a * 255.0) as u8, (c[1] * a * 255.0) as u8, (c[2] * a * 255.0) as u8, (a * 255.0) as u8);
        let mut sky = epaint::Mesh::default();
        let a_bg = 0.95 * vis;
        for (pos, c) in [(view.left_top(), top), (view.right_top(), top), (view.right_bottom(), bot), (view.left_bottom(), bot)] {
            sky.colored_vertex(pos, pm(c, a_bg));
        }
        sky.add_triangle(0, 1, 2);
        sky.add_triangle(0, 2, 3);
        p.add(Shape::mesh(sky));
        // Horizon glow behind the head.
        for k in 0..6 {
            let rr = (0.15 + 0.07 * k as f32) * w;
            p.circle_filled(view.center() + Vec2::new(w * 0.12, view.height() * 0.22), rr, col(glow, 0.05 * vis));
        }
        // Smoke: stylised cel wisps drifting left, hard-edged and tapered
        // to a point, a lit upper half over a darker lower half; a different
        // set per unit.
        let seed = card.mech_id as f32 * 1.7 + if angel { 9.0 } else { 0.0 };
        let lit = [
            smoke[0] + (glow[0] - smoke[0]) * 0.8,
            smoke[1] + (glow[1] - smoke[1]) * 0.8,
            smoke[2] + (glow[2] - smoke[2]) * 0.8,
        ];
        let dark = [smoke[0] * 2.2, smoke[1] * 2.2, smoke[2] * 2.2];
        for k in 0..7 {
            let fk = k as f32;
            let y0 = view.min.y + view.height() * (0.12 + ((seed + fk) * 0.618).fract() * 0.76);
            let len = w * (0.42 + ((seed + fk * 0.7) * 0.31).fract() * 0.3);
            let x0 = view.min.x + w * (((seed + fk * 1.3) * 0.37).fract() * 1.1 - 0.05) - self.t * 46.0 * s * (1.0 + fk * 0.2);
            let wid = (20.0 + ((seed + fk) * 0.53).fract() * 22.0) * s;
            let n = 16usize;
            let (mut top, mut mid, mut low) = (Vec::new(), Vec::new(), Vec::new());
            for j in 0..=n {
                let u = j as f32 / n as f32;
                let half = wid * (1.0 - u).powf(0.85) * (u * 7.0 + 0.3).min(1.0) * (1.0 + 0.16 * (u * 11.0 + seed + fk).sin());
                let spine = Pos2::new(x0 + u * len, y0 + (u * 3.4 + seed + fk).sin() * wid * 0.45);
                top.push(spine + Vec2::new(0.0, -half * 0.62));
                mid.push(spine);
                low.push(spine + Vec2::new(0.0, half * 0.55));
            }
            for (edge_a, edge_b, c) in [(&top, &mid, lit), (&mid, &low, dark)] {
                let mut m = epaint::Mesh::default();
                let a = 0.62 * vis;
                for j in 0..=n {
                    m.colored_vertex(edge_a[j], pm(c, a));
                    m.colored_vertex(edge_b[j], pm(c, a));
                }
                for j in 0..n as u32 {
                    let b = j * 2;
                    m.add_triangle(b, b + 1, b + 2);
                    m.add_triangle(b + 1, b + 3, b + 2);
                }
                p.add(Shape::mesh(m));
            }
            // Hard ink edge on the upper rim and a thin highlight along it.
            p.add(Shape::line(top.clone(), st(1.4 * s, with_alpha(Color32::from_rgb((lit[0] * 255.0) as u8, (lit[1] * 255.0) as u8, (lit[2] * 255.0) as u8), 0.8 * vis))));
        }
        // Radial speed lines: from behind the head, then from the muzzle:
        // fine hard lines plus a few tapered wedges.
        let c = if second { view.right_top() + Vec2::new(-w * 0.05, h * 0.05) } else { view.center() + Vec2::new(w * 0.12, -h * 0.08) };
        let lt = if second { self.t - SPLIT } else { self.t };
        let line_col = if angel { Color32::from_rgb(255, 205, 215) } else { Color32::WHITE };
        for i in 0..84 {
            let f = i as f32;
            let ang = f * 2.399_963;
            let r0 = (0.16 + (f * 0.618).fract() * 0.25) * w + lt * 900.0 * s;
            let len = (0.2 + (f * 0.37).fract() * 0.5) * w;
            let d = Vec2::new(ang.cos(), ang.sin());
            p.line_segment([c + d * r0, c + d * (r0 + len)], st((1.6 + (f * 0.71).fract() * 3.4) * s, with_alpha(line_col, 0.6 * vis)));
        }
        for i in 0..14 {
            let f = i as f32;
            let ang = f * 0.449 + 0.3;
            let r0 = (0.2 + (f * 0.43).fract() * 0.2) * w + lt * 700.0 * s;
            let len = (0.35 + (f * 0.29).fract() * 0.3) * w;
            let d = Vec2::new(ang.cos(), ang.sin());
            let n = d.rot90();
            let wd = (5.0 + (f * 0.77).fract() * 7.0) * s;
            p.add(Shape::convex_polygon(vec![c + d * r0 + n * wd, c + d * (r0 + len), c + d * r0 - n * wd], with_alpha(line_col, 0.26 * vis), epaint::Stroke::NONE));
        }
        // The illustration covering the view, with a slow push and a whip
        // in/out; the second beat whips in from the other side.
        let beat_t = if second { (self.t - SPLIT) / (self.dur - SPLIT) } else { self.t / if angel { self.dur } else { SPLIT } };
        let push = 1.12 - 0.1 * ease(beat_t);
        let mut size = Vec2::new(w * push, w * push / 1.6);
        if size.y < view.height() * push {
            size = Vec2::new(view.height() * push * 1.6, view.height() * push);
        }
        let enter = if second { -(1.0 - ease((self.t - SPLIT) / 0.08)) } else { 1.0 - a_in };
        let slide = (enter - a_out) * w * 0.35 * if angel { -1.0 } else { 1.0 };
        let r = Rect::from_center_size(view.center() + Vec2::new(slide, h * 0.02), size);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        p.image(tex.id(), r, uv, Color32::from_white_alpha((255.0 * vis) as u8));
        // The hard cut between the beats: a white flash.
        if card.angel.is_none() {
            let fl = 1.0 - ((self.t - SPLIT) / 0.08).clamp(0.0, 1.0);
            if self.t >= SPLIT && fl > 0.0 {
                p.rect_filled(view, 0.0, Color32::from_white_alpha((200.0 * fl) as u8));
            }
        }
        // Bottom strip: a bust, then the title fitted to the space left.
        let accent = if angel { RED } else { AMBER };
        let sh = (h * 0.11).clamp(48.0, 84.0);
        let sy = view.max.y - sh;
        let strip = Rect::from_min_max(Pos2::new(view.min.x, sy), Pos2::new(view.max.x, sy + sh));
        p.rect_filled(strip, 0.0, with_alpha(Color32::BLACK, 0.8 * vis));
        p.line_segment([strip.left_top(), strip.right_top()], st(3.0 * s, with_alpha(accent, vis)));
        p.line_segment([strip.left_bottom(), strip.right_bottom()], st(1.5 * s, with_alpha(accent, vis)));
        let bh = sh * 1.55;
        let (bust, aspect) = match card.angel {
            Some(kind) => (Some(art.angel(kind)), 240.0 / 260.0),
            None => (art.pilot(card.pilot_id), 200.0 / 240.0),
        };
        let br = Rect::from_min_size(Pos2::new(view.min.x + 12.0 * s - slide * 0.3, strip.max.y - bh), Vec2::new(bh * aspect, bh));
        if let Some(t) = bust {
            p.image(t.id(), br, uv, Color32::from_white_alpha((255.0 * vis) as u8));
        }
        let mut tx = br.max.x + 14.0 * s;
        if !angel {
            // The pilot banner covers the left of this strip; start the name
            // past its settled diagonal so the whole attack name stays visible.
            tx = tx.max(banner_right(full, strip.min.y) + 18.0 * s);
        }
        let avail = (view.max.x - 16.0 * s - tx).max(40.0);
        let mut size = sh * 0.62;
        let gw = p.layout_no_wrap(card.title.clone(), FontId::proportional(size), Color32::WHITE).size().x * 0.9;
        if gw > avail {
            size *= avail / gw;
        }
        let ty = strip.min.y + sh * 0.08;
        slanted(p, Pos2::new(tx + 3.0 * s, ty + 3.0 * s), &card.title, size, with_alpha(Color32::BLACK, vis), Align2::LEFT_TOP);
        let tr = slanted(p, Pos2::new(tx, ty), &card.title, size, with_alpha(Color32::WHITE, vis), Align2::LEFT_TOP);
        p.text(Pos2::new(tx + 4.0 * s, tr.max.y.min(strip.max.y - 12.0 * s)), Align2::LEFT_TOP, &card.line, FontId::proportional(11.0 * s), with_alpha(accent, vis));
        true
    }

    pub fn show(&self, p: &Painter, view: Rect, s: f32, art: Option<&super::art::Art>) {
        let Some(card) = &self.card else {
            return;
        };
        let angel = card.angel.is_some();
        if let (Some(art), false) = (art, self.lethal) {
            if self.full_frame(p, view, s, art, card) {
                self.pilot_banner(p, view, s, card);
                return;
            }
        }
        // Slide: from the right for the player, from the left for Angels.
        let u_in = (self.t / SLIDE).min(1.0);
        let u_out = ((self.t - (self.dur - SLIDE)) / SLIDE).clamp(0.0, 1.0);
        let ease = |x: f32| 1.0 - (1.0 - x) * (1.0 - x) * (1.0 - x);
        let side = if angel { -1.0 } else { 1.0 };
        let shift = side * view.width() * ((1.0 - ease(u_in)) - ease(u_out) * 1.0);
        // A thin band, so the units stay visible; the art pops out of it.
        let h = (view.height() * 0.2).clamp(90.0, 170.0);
        let cy = view.min.y + view.height() * 0.58;
        let slope = h * 0.28;
        let (x0, x1) = (view.min.x - 40.0 + shift, view.max.x + 40.0 + shift);
        let band = vec![
            Pos2::new(x0, cy - h * 0.5 + slope),
            Pos2::new(x1, cy - h * 0.5 - slope),
            Pos2::new(x1, cy + h * 0.5 - slope),
            Pos2::new(x0, cy + h * 0.5 + slope),
        ];
        let (bg, line_a, line_b, accent) = if angel {
            (
                Color32::from_rgba_premultiplied(26, 4, 22, 250),
                Color32::from_rgb(200, 40, 90),
                Color32::from_rgb(150, 60, 220),
                RED,
            )
        } else {
            (
                Color32::from_rgba_premultiplied(4, 12, 30, 250),
                Color32::from_rgb(70, 200, 255),
                Color32::from_rgb(255, 160, 40),
                CYAN,
            )
        };
        // Darken the scene a touch so the panel pops.
        p.rect_filled(view, 0.0, Color32::from_rgba_premultiplied(0, 0, 0, (70.0 * (1.0 - u_out)) as u8));
        p.add(Shape::convex_polygon(band.clone(), bg, st(0.0, bg)));
        // Speed lines, clipped to the band's bounding box and sloped with it.
        let bb = Rect::from_min_max(Pos2::new(view.min.x, cy - h * 0.5 - slope), Pos2::new(view.max.x, cy + h * 0.5 + slope));
        let lp = p.with_clip_rect(bb.intersect(p.clip_rect()));
        let tilt = -2.0 * slope / (x1 - x0);
        speed_lines(&lp, view, s, self.clock, 42, cy - h * 0.48, h * 0.96, tilt, shift * 0.4, side, line_a, line_b, 0.12, 0.30);
        // Edge rules.
        p.line_segment([band[0], band[1]], st(3.0 * s, accent));
        p.line_segment([band[3], band[2]], st(3.0 * s, accent));
        p.line_segment(
            [band[0] + Vec2::new(0.0, 7.0 * s), band[1] + Vec2::new(0.0, 7.0 * s)],
            st(1.0 * s, with_alpha(accent, 0.6)),
        );

        // Portrait on the leading side of the band.
        let ph = h * 0.86;
        let pw = ph * 0.82;
        let px = if angel { view.max.x - pw - 24.0 * s } else { view.min.x + 24.0 * s } + shift * 1.15;
        let pr = Rect::from_min_size(Pos2::new(px, cy - ph * 0.5 - slope * side * 0.0 + (if angel { -1.0 } else { 1.0 }) * slope * 0.55), Vec2::new(pw, ph));
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        let mut pr = pr;
        match (card.angel, art) {
            (Some(kind), Some(art)) => {
                // Angel illustration on the right, rising out of the band.
                let ih = h * 1.55;
                let r = Rect::from_min_size(Pos2::new(view.max.x - ih * 0.92 - 10.0 * s + shift * 1.15, cy + h * 0.5 - slope * 0.7 - ih), Vec2::new(ih * 240.0 / 260.0, ih));
                p.image(art.angel(kind).id(), r, uv, Color32::WHITE);
                pr = r;
            }
            (None, Some(art)) => {
                // Eva head and shoulders behind the right end, then the pilot
                // bust on the left, both rising out of the band.
                let eh = h * 1.3;
                let er = Rect::from_min_size(Pos2::new(view.max.x - eh * 1.13 + shift * 0.7, cy + h * 0.5 - slope * 0.75 - eh), Vec2::new(eh * 260.0 / 230.0, eh));
                // The band is only used for the short lethal beat now (the full
                // attack beat is full-frame): keep it to the bust and the title
                // so the art never collides with a long attack name.
                let _ = er;
                if let Some(t) = art.pilot(card.pilot_id) {
                    let ih = h * 1.5;
                    let r = Rect::from_min_size(Pos2::new(view.min.x + 14.0 * s + shift * 1.15, cy + h * 0.5 + slope * 0.7 - ih), Vec2::new(ih * 200.0 / 240.0, ih));
                    p.image(t.id(), r, uv, Color32::WHITE);
                    p.line_segment([Pos2::new(r.min.x, r.max.y), Pos2::new(r.max.x, r.max.y - 2.0 * slope * r.width() / (x1 - x0))], st(3.0 * s, accent));
                    pr = r;
                } else {
                    pilot_portrait(p, pr, card.pilot_id, &card.pilot, self.clock, s);
                }
            }
            (Some(kind), None) => angel_silhouette(p, pr, kind, self.clock, s),
            (None, None) => pilot_portrait(p, pr, card.pilot_id, &card.pilot, self.clock, s),
        }

        // Attack name: big, condensed, slanted, with a hard drop shadow.
        let mut tx = if angel { view.min.x + 30.0 * s } else { pr.max.x + 18.0 * s } + shift * 0.85;
        if !angel {
            tx = tx.max(banner_right(view, cy - h * 0.5) + 18.0 * s);
        }
        let ty = cy - h * 0.4;
        let size = (h * 0.42).clamp(30.0, 64.0);
        slanted(p, Pos2::new(tx + 4.0 * s, ty + 4.0 * s), &card.title, size, Color32::from_rgb(0, 0, 0), Align2::LEFT_TOP);
        let tr = slanted(p, Pos2::new(tx, ty), &card.title, size, Color32::WHITE, Align2::LEFT_TOP);
        slanted(p, Pos2::new(tx, ty), &card.title, size, with_alpha(if angel { RED } else { AMBER }, 0.35), Align2::LEFT_TOP);
        p.text(
            Pos2::new(tr.min.x + 6.0 * s, tr.max.y + 2.0 * s),
            Align2::LEFT_TOP,
            &card.sub,
            FontId::monospace(11.0 * s),
            accent,
        );
        // SRW-style dialogue strip.
        let dl = Rect::from_min_size(Pos2::new(tr.min.x, tr.max.y + 17.0 * s), Vec2::new((tr.width() + 40.0 * s).max(220.0 * s), 22.0 * s));
        p.rect_filled(dl, 0.0, Color32::from_rgba_premultiplied(0, 0, 0, 170));
        p.rect_stroke(dl, 0.0, st(1.0, with_alpha(accent, 0.8)), egui::StrokeKind::Inside);
        p.text(dl.left_center() + Vec2::new(8.0 * s, 0.0), Align2::LEFT_CENTER, &card.line, FontId::proportional(13.0 * s), Color32::WHITE);
        self.pilot_banner(p, view, s, card);
    }

    /// Large painted pilot banner during an Eva attack cut-in.
    fn pilot_banner(&self, p: &Painter, view: Rect, s: f32, card: &Card) {
        if card.angel.is_some() || self.t >= self.dur {
            return;
        }
        let slide = banner_slide(self.t, self.dur);
        if slide <= 0.0 {
            return;
        }
        draw_pilot_banner(p, view, s, card, slide, self.clock);
    }
}

fn title_case(t: &str) -> String {
    t.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or(String::new(), |f| f.to_string() + &c.as_str().to_lowercase())
        })
        .collect::<Vec<_>>()
        .join(" ")
}


/// Slanted speed lines shared by the attack band and the pilot banner.
fn speed_lines(
    p: &Painter,
    view: Rect,
    s: f32,
    clock: f32,
    count: usize,
    y0: f32,
    yspan: f32,
    tilt: f32,
    shift: f32,
    side: f32,
    col_a: Color32,
    col_b: Color32,
    len0: f32,
    len1: f32,
) {
    for i in 0..count {
        let fi = i as f32;
        let r1 = hash(fi * 1.7 + 0.3);
        let r2 = hash(fi * 3.1 + 1.9);
        let y = y0 + r1 * yspan;
        let len = view.width() * (len0 + len1 * r2);
        let speed = view.width() * (2.2 + 2.0 * r2);
        let x = view.min.x + ((r2 * 7.0 + clock * speed / view.width() * side * -1.0).rem_euclid(1.3) - 0.15) * view.width();
        let xa = x + shift;
        let xb = xa + len;
        let mid = view.center().x;
        let ya = y + (xa - mid) * tilt;
        let yb = y + (xb - mid) * tilt;
        let col = if i % 3 == 0 { col_b } else { col_a };
        let thick = if i % 5 == 0 { 2.2 } else { 1.0 };
        p.line_segment([Pos2::new(xa, ya), Pos2::new(xb, yb)], st(thick * s, with_alpha(col, 0.35 + 0.45 * r1)));
    }
}

fn hash(x: f32) -> f32 {
    ((x * 12.9898).sin() * 43758.547).fract().abs()
}

/// Condensed, italic-slanted heavy text; returns its rect.
pub(super) fn slanted(p: &Painter, pos: Pos2, text: &str, size: f32, color: Color32, anchor: Align2) -> Rect {
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(size), color);
    let gs = galley.size();
    let sx = 0.7;
    let rect = anchor.anchor_size(pos, Vec2::new(gs.x * sx + size * 0.1, gs.y));
    let pos = rect.min;
    let ctx = p.ctx();
    let tex = ctx.fonts(|f| f.font_image_size());
    let opts = ctx.tessellation_options(|o| *o);
    let mut tess = epaint::Tessellator::new(ctx.pixels_per_point(), opts, tex, Vec::new());
    let mut base = epaint::Mesh::default();
    tess.tessellate_text(&epaint::TextShape::new(pos, galley, color), &mut base);
    let mut mesh = epaint::Mesh::default();
    for i in 0..4 {
        let dx = i as f32 * size * 0.02;
        let mut m = base.clone();
        for v in &mut m.vertices {
            let skew = (rect.max.y - v.pos.y) * 0.22;
            v.pos.x = pos.x + dx + skew + (v.pos.x - pos.x) * sx;
        }
        mesh.append(m);
    }
    p.add(Shape::mesh(mesh));
    rect
}

/// Stylised pilot bust in the pilot's portrait colour: plugsuit shoulders,
/// head, hair, a visor glint and the initials tag.
fn pilot_portrait(p: &Painter, r: Rect, pilot_id: u32, name: &str, clock: f32, s: f32) {
    let rgb = portrait_rgb(pilot_id);
    let tint = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let dark = Color32::from_rgb(rgb[0] / 4, rgb[1] / 4, rgb[2] / 4);
    frame(p, octagon(r, 12.0 * s), Color32::from_rgb(rgb[0] / 3 + 10, rgb[1] / 3 + 10, rgb[2] / 3 + 18), st(2.0 * s, CYAN));
    let pp = p.with_clip_rect(r.shrink(2.0).intersect(p.clip_rect()));
    // Backdrop rays.
    let c = Pos2::new(r.center().x, r.min.y + r.height() * 0.42);
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU + clock * 0.6;
        let d = Vec2::angled(a) * r.width();
        let d2 = Vec2::angled(a + 0.16) * r.width();
        pp.add(Shape::convex_polygon(vec![c, c + d, c + d2], with_alpha(tint, 0.18), st(0.0, tint)));
    }
    let w = r.width();
    // Shoulders / plugsuit.
    let sy = r.min.y + r.height() * 0.78;
    pp.add(Shape::convex_polygon(
        vec![
            Pos2::new(c.x - w * 0.5, r.max.y),
            Pos2::new(c.x - w * 0.36, sy - w * 0.05),
            Pos2::new(c.x - w * 0.12, sy - w * 0.12),
            Pos2::new(c.x + w * 0.12, sy - w * 0.12),
            Pos2::new(c.x + w * 0.36, sy - w * 0.05),
            Pos2::new(c.x + w * 0.5, r.max.y),
        ],
        Color32::from_rgb(230, 230, 236),
        st(1.5 * s, dark),
    ));
    // Suit accent stripes.
    pp.line_segment([Pos2::new(c.x - w * 0.3, sy), Pos2::new(c.x - w * 0.42, r.max.y)], st(4.0 * s, tint));
    pp.line_segment([Pos2::new(c.x + w * 0.3, sy), Pos2::new(c.x + w * 0.42, r.max.y)], st(4.0 * s, tint));
    // Neck and head.
    pp.rect_filled(Rect::from_center_size(Pos2::new(c.x, sy - w * 0.14), Vec2::new(w * 0.14, w * 0.14)), 0.0, Color32::from_rgb(232, 196, 170));
    let head = Pos2::new(c.x, r.min.y + r.height() * 0.42);
    let hr = w * 0.22;
    pp.circle_filled(head, hr, Color32::from_rgb(242, 208, 182));
    // Hair: a cap over the top plus side bangs.
    pp.add(Shape::convex_polygon(
        vec![
            head + Vec2::new(-hr * 1.12, hr * 0.15),
            head + Vec2::new(-hr * 0.9, -hr * 0.85),
            head + Vec2::new(0.0, -hr * 1.18),
            head + Vec2::new(hr * 0.9, -hr * 0.85),
            head + Vec2::new(hr * 1.12, hr * 0.15),
            head + Vec2::new(hr * 0.6, -hr * 0.35),
            head + Vec2::new(-hr * 0.6, -hr * 0.35),
        ],
        dark,
        st(0.0, dark),
    ));
    pp.add(Shape::convex_polygon(
        vec![head + Vec2::new(-hr * 1.12, hr * 0.15), head + Vec2::new(-hr * 0.6, -hr * 0.35), head + Vec2::new(-hr * 0.95, hr * 0.7)],
        dark,
        st(0.0, dark),
    ));
    // Eyes: white sclera, iris in the pilot's colour, pupil, glint, and a
    // slanted brow for the determined SRW stare.
    for sx in [-1.0f32, 1.0] {
        let e = head + Vec2::new(sx * hr * 0.42, hr * 0.1);
        let (ew, eh) = (hr * 0.36, hr * 0.22);
        pp.add(Shape::convex_polygon(
            vec![
                e + Vec2::new(-ew, -eh * 0.2 * sx),
                e + Vec2::new(-ew * 0.4, -eh),
                e + Vec2::new(ew, -eh * 0.6 + eh * 0.3 * sx),
                e + Vec2::new(ew * 0.8, eh * 0.7),
                e + Vec2::new(-ew * 0.6, eh * 0.8),
            ],
            Color32::from_rgb(250, 250, 252),
            st(1.2 * s, Color32::from_rgb(30, 22, 30)),
        ));
        pp.circle_filled(e + Vec2::new(0.0, hr * 0.03), eh * 0.78, tint);
        pp.circle_filled(e + Vec2::new(0.0, hr * 0.03), eh * 0.42, Color32::from_rgb(10, 10, 20));
        pp.circle_filled(e + Vec2::new(-eh * 0.3, -eh * 0.28), eh * 0.2, Color32::WHITE);
        pp.line_segment(
            [e + Vec2::new(-ew * 1.1, -eh * 1.15 - sx * eh * 0.3), e + Vec2::new(ew * 1.1, -eh * 1.25 + sx * eh * 0.3)],
            st(2.4 * s, dark),
        );
    }
    // Neural clips (A10 connectors).
    for sx in [-1.0f32, 1.0] {
        pp.rect_filled(Rect::from_center_size(head + Vec2::new(sx * hr * 0.85, -hr * 0.55), Vec2::new(hr * 0.3, hr * 0.18)), 1.0, Color32::from_rgb(230, 60, 40));
    }
    // Name plate.
    let plate = Rect::from_min_size(Pos2::new(r.min.x + 6.0 * s, r.max.y - 22.0 * s), Vec2::new(r.width() * 0.6, 16.0 * s));
    pp.rect_filled(plate, 0.0, Color32::from_rgba_premultiplied(0, 0, 0, 190));
    pp.text(plate.left_center() + Vec2::new(5.0 * s, 0.0), Align2::LEFT_CENTER, format!("{}  {}", portrait_initials(name), name.to_uppercase()), FontId::monospace(10.0 * s), CYAN);
}

/// Red/violet Angel silhouette: spiked body, glowing core, warning hatch.
fn angel_silhouette(p: &Painter, r: Rect, kind: AlienKind, clock: f32, s: f32) {
    frame(p, octagon(r, 12.0 * s), Color32::from_rgb(40, 6, 30), st(2.0 * s, RED));
    let pp = p.with_clip_rect(r.shrink(2.0).intersect(p.clip_rect()));
    hazard(&pp, Rect::from_min_size(r.min, Vec2::new(r.width(), 10.0 * s)), with_alpha(RED, 0.7));
    let c = r.center() + Vec2::new(0.0, r.height() * 0.05);
    let w = r.width();
    let sil = Color32::from_rgb(12, 2, 14);
    let spikes = if kind == AlienKind::Splinter { 9 } else { 6 };
    // Spiky crown of the body.
    for i in 0..spikes {
        let a = std::f32::consts::PI * (1.05 + 0.9 * i as f32 / (spikes - 1) as f32);
        let base = c + Vec2::angled(a) * w * 0.2;
        let tip = c + Vec2::angled(a) * w * (0.48 + 0.08 * ((i * 7 % 3) as f32));
        let n = Vec2::angled(a + std::f32::consts::FRAC_PI_2) * w * 0.05;
        pp.add(Shape::convex_polygon(vec![base - n, tip, base + n], sil, st(1.0 * s, with_alpha(Color32::from_rgb(160, 60, 220), 0.8))));
    }
    // Body and legs.
    pp.circle_filled(c, w * 0.24, sil);
    for sx in [-1.0f32, 1.0] {
        pp.add(Shape::convex_polygon(
            vec![c + Vec2::new(sx * w * 0.1, 0.0), c + Vec2::new(sx * w * 0.42, r.height() * 0.45), c + Vec2::new(sx * w * 0.33, r.height() * 0.45)],
            sil,
            st(0.0, sil),
        ));
    }
    // Core: pulsing red sphere with a hot centre.
    let pulse = 1.0 + 0.12 * (clock * 18.0).sin();
    pp.circle_filled(c, w * 0.13 * pulse, Color32::from_rgb(120, 0, 10));
    pp.circle_filled(c, w * 0.1 * pulse, RED);
    pp.circle_filled(c - Vec2::new(w * 0.03, w * 0.03), w * 0.035, Color32::from_rgb(255, 200, 180));
    let plate = Rect::from_min_size(Pos2::new(r.min.x + 6.0 * s, r.max.y - 22.0 * s), Vec2::new(r.width() * 0.7, 16.0 * s));
    pp.rect_filled(plate, 0.0, Color32::from_rgba_premultiplied(0, 0, 0, 190));
    pp.text(plate.left_center() + Vec2::new(5.0 * s, 0.0), Align2::LEFT_CENTER, format!("ANGEL  {}", kind.label().to_uppercase()), FontId::monospace(10.0 * s), RED);
}


/// Right edge of the settled pilot banner at screen y (its diagonal runs
/// from 0.58 of the width at the top to 0.46 at the bottom).
fn banner_right(view: Rect, y: f32) -> f32 {
    let h = view.height().max(1.0);
    let t = ((y - (view.min.y - h * 0.02)) / (h + 20.0 + h * 0.02)).clamp(0.0, 1.0);
    view.min.x + view.width() * (0.58 - 0.12 * t)
}

/// Stress at or above this shows the strained portrait.
const STRESS_TINT: f32 = 0.70;

fn high_stress(stress: f32) -> bool {
    stress >= STRESS_TINT
}

/// 0 off-screen, 1 fully in. Slides in, holds, then slides out.
fn banner_slide(t: f32, dur: f32) -> f32 {
    let ease = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        1.0 - (1.0 - x) * (1.0 - x) * (1.0 - x)
    };
    let u_in = ease(t / BANNER_SLIDE);
    let u_out = ease((t - (dur - BANNER_SLIDE_OUT)) / BANNER_SLIDE_OUT);
    (u_in * (1.0 - u_out)).clamp(0.0, 1.0)
}

fn rgba(c: [u8; 3], a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t) as u8,
    ]
}

/// Vertical gradient across a convex polygon.
fn grad_poly(p: &Painter, pts: Vec<Pos2>, top: Color32, bot: Color32) {
    if pts.len() < 3 {
        return;
    }
    let ymin = pts.iter().map(|q| q.y).fold(f32::INFINITY, f32::min);
    let ymax = pts.iter().map(|q| q.y).fold(f32::NEG_INFINITY, f32::max);
    let mut mesh = epaint::Mesh::default();
    for q in &pts {
        let t = if ymax > ymin { (q.y - ymin) / (ymax - ymin) } else { 0.0 };
        let c = Color32::from_rgba_unmultiplied(
            (top.r() as f32 + (bot.r() as f32 - top.r() as f32) * t) as u8,
            (top.g() as f32 + (bot.g() as f32 - top.g() as f32) * t) as u8,
            (top.b() as f32 + (bot.b() as f32 - top.b() as f32) * t) as u8,
            (top.a() as f32 + (bot.a() as f32 - top.a() as f32) * t) as u8,
        );
        mesh.colored_vertex(*q, c);
    }
    for i in 1..pts.len() as u32 - 1 {
        mesh.add_triangle(0, i, i + 1);
    }
    p.add(Shape::mesh(mesh));
}

fn banner_line(card: &Card) -> String {
    if high_stress(card.stress) {
        let mut pilot = crate::units::Pilot::new(card.pilot_id, &card.pilot);
        pilot.stress = card.stress;
        crate::characters::dialog_beat(crate::characters::PilotDramaKind::StressSpike, &pilot)
    } else {
        card.line.clone()
    }
}

fn draw_pilot_banner(p: &Painter, view: Rect, s: f32, card: &Card, slide: f32, clock: f32) {
    let w = view.width();
    let h = view.height();
    let dx = -(1.0 - slide) * w * 0.72;
    let strained = high_stress(card.stress);
    let accent = if strained {
        Color32::from_rgb(255, 72, 58)
    } else if card.pilot_id % 2 == 0 {
        CYAN
    } else {
        Color32::from_rgb(255, 120, 190)
    };
    let poly = vec![
        Pos2::new(view.min.x - 30.0 + dx, view.min.y + h * 0.16),
        Pos2::new(view.min.x + w * 0.58 + dx, view.min.y - h * 0.02),
        Pos2::new(view.min.x + w * 0.46 + dx, view.max.y + 20.0),
        Pos2::new(view.min.x - 30.0 + dx, view.max.y + 20.0),
    ];
    let clip = Rect::from_min_max(
        Pos2::new(view.min.x, view.min.y),
        Pos2::new(view.min.x + w * 0.66, view.max.y),
    );
    let bp = p.with_clip_rect(clip.intersect(p.clip_rect()));
    let top = if strained { [48, 8, 12] } else { [8, 16, 36] };
    let bot = if strained { [92, 16, 22] } else { [16, 28, 58] };
    grad_poly(&bp, poly.clone(), rgba(top, 0.94), rgba(bot, 0.94));
    bp.add(Shape::line(vec![poly[0], poly[1]], st(3.0 * s, with_alpha(accent, 0.95))));
    bp.add(Shape::line(vec![poly[3], poly[2]], st(2.0 * s, with_alpha(accent, 0.7))));
    bp.add(Shape::line(vec![poly[1], poly[2]], st(4.0 * s, with_alpha(Color32::WHITE, 0.85))));

    let tilt = -h * 0.18 / (w * 0.58);
    speed_lines(&bp, view, s, clock, 28, view.min.y + h * 0.08, h * 0.86, tilt, dx * 0.35, -1.0, accent, Color32::WHITE, 0.10, 0.22);

    let bust_h = h * 0.92;
    let origin = Pos2::new(view.min.x + w * 0.20 + dx, view.min.y + h * 0.46);
    paint_bust(&bp, origin, bust_h, card.pilot_id, strained);

    let name = card.pilot.to_uppercase();
    let line = banner_line(card);
    let tx = view.min.x + 18.0 * s + dx;
    let ty = view.min.y + h * 0.86;
    let plate = Rect::from_min_size(
        Pos2::new(tx - 8.0 * s, ty - 6.0 * s),
        Vec2::new(w * 0.36, 72.0 * s),
    );
    bp.rect_filled(plate, 0.0, Color32::from_rgba_unmultiplied(4, 6, 14, 170));
    slanted(
        &bp,
        Pos2::new(tx + 3.0 * s, ty + 3.0 * s),
        &name,
        34.0 * s,
        Color32::from_rgba_unmultiplied(0, 0, 0, 200),
        Align2::LEFT_TOP,
    );
    slanted(&bp, Pos2::new(tx, ty), &name, 34.0 * s, Color32::WHITE, Align2::LEFT_TOP);
    bp.text(
        Pos2::new(tx + 4.0 * s, ty + 40.0 * s),
        Align2::LEFT_TOP,
        line,
        FontId::proportional(13.5 * s),
        accent,
    );
}

struct Look {
    hair: [u8; 3],
    hair_hi: [u8; 3],
    suit: [u8; 3],
    suit_dk: [u8; 3],
    eye: [u8; 3],
    long: bool,
}

fn look(id: u32) -> Look {
    if id % 2 == 0 {
        Look {
            hair: [28, 36, 68],
            hair_hi: [92, 120, 176],
            suit: [46, 150, 196],
            suit_dk: [18, 72, 112],
            eye: [70, 168, 240],
            long: false,
        }
    } else {
        Look {
            hair: [176, 48, 46],
            hair_hi: [236, 128, 96],
            suit: [196, 78, 150],
            suit_dk: [112, 32, 86],
            eye: [236, 132, 58],
            long: true,
        }
    }
}

fn shade_poly(p: &Painter, pts: Vec<Pos2>, lit: Color32, shade: Color32) {
    if pts.len() < 3 {
        return;
    }
    let key = |q: Pos2| q.x * 0.8 + q.y * 0.55;
    let lo = pts.iter().map(|q| key(*q)).fold(f32::INFINITY, f32::min);
    let hi = pts.iter().map(|q| key(*q)).fold(f32::NEG_INFINITY, f32::max);
    let mut mesh = epaint::Mesh::default();
    for q in &pts {
        let t = if hi > lo { (key(*q) - lo) / (hi - lo) } else { 0.0 };
        let ch = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
        mesh.colored_vertex(
            *q,
            Color32::from_rgba_unmultiplied(
                ch(lit.r(), shade.r()),
                ch(lit.g(), shade.g()),
                ch(lit.b(), shade.b()),
                ch(lit.a(), shade.a()),
            ),
        );
    }
    for i in 1..pts.len() as u32 - 1 {
        mesh.add_triangle(0, i, i + 1);
    }
    p.add(Shape::mesh(mesh));
}

fn paint_bust(p: &Painter, origin: Pos2, height: f32, pilot_id: u32, strained: bool) {
    let k = height / 520.0;
    let lk = look(pilot_id);
    let at = |x: f32, y: f32| origin + Vec2::new(x * k, y * k);
    let poly = |pts: &[(f32, f32)]| pts.iter().map(|&(x, y)| at(x, y)).collect::<Vec<_>>();
    let skin = [248, 216, 192];
    let skin_sh = [176, 112, 108];
    let hair = rgba(lk.hair, 1.0);
    let hair_hi = rgba(lk.hair_hi, 1.0);

    // Back hair. Nori's bob ends in strand cuts so it doesn't read as a helmet.
    let back: &[(f32, f32)] = if lk.long {
        &[
            (-86.0, -140.0), (-16.0, -190.0), (72.0, -166.0), (122.0, -86.0),
            (136.0, 36.0), (112.0, 176.0), (78.0, 214.0), (90.0, 64.0),
            (42.0, -70.0), (-74.0, -16.0), (-122.0, 48.0), (-132.0, -36.0),
        ]
    } else {
        &[
            (-90.0, -112.0), (-28.0, -178.0), (56.0, -170.0), (110.0, -104.0),
            (116.0, -16.0), (98.0, 10.0), (82.0, 58.0), (62.0, 8.0),
            (40.0, 62.0), (16.0, 6.0), (-8.0, 60.0), (-34.0, 8.0),
            (-60.0, 56.0), (-90.0, 12.0), (-126.0, -28.0),
        ]
    };
    shade_poly(p, poly(back), hair_hi, hair);

    shade_poly(
        p,
        poly(&[
            (-168.0, 250.0), (-146.0, 166.0), (-74.0, 126.0), (-20.0, 116.0),
            (42.0, 124.0), (120.0, 152.0), (156.0, 216.0), (168.0, 270.0), (-176.0, 270.0),
        ]),
        rgba(mix_rgb(lk.suit, [255, 255, 255], 0.22), 1.0),
        rgba(lk.suit_dk, 1.0),
    );
    shade_poly(
        p,
        poly(&[(-32.0, 148.0), (44.0, 144.0), (56.0, 250.0), (-44.0, 252.0)]),
        rgba([246, 246, 250], 1.0),
        rgba([176, 184, 200], 1.0),
    );
    p.circle_filled(at(8.0, 196.0), 13.0 * k, Color32::from_rgb(214, 46, 42));
    p.circle_filled(at(4.0, 192.0), 5.0 * k, Color32::from_rgb(255, 170, 150));
    shade_poly(
        p,
        poly(&[(-38.0, 126.0), (48.0, 122.0), (42.0, 150.0), (-34.0, 154.0)]),
        rgba(lk.suit_dk, 1.0),
        rgba(mix_rgb(lk.suit_dk, [0, 0, 0], 0.35), 1.0),
    );
    shade_poly(
        p,
        poly(&[(-18.0, 76.0), (34.0, 72.0), (36.0, 136.0), (-22.0, 140.0)]),
        rgba(skin, 1.0),
        rgba(skin_sh, 1.0),
    );

    // 3/4 head turned toward screen right: centreline and chin sit right,
    // the near (left) jaw is full, the far (right) jaw falls away sooner.
    shade_poly(
        p,
        poly(&[
            (-70.0, -76.0), (-18.0, -114.0), (46.0, -106.0), (78.0, -60.0),
            (84.0, -14.0), (98.0, 10.0), (86.0, 24.0), (74.0, 40.0),
            (58.0, 66.0), (30.0, 92.0), (-6.0, 76.0), (-48.0, 42.0),
            (-74.0, 0.0), (-82.0, -36.0),
        ]),
        rgba(skin, 1.0),
        rgba(skin_sh, 1.0),
    );
    // Far ear, small, on the turned side.
    p.add(Shape::convex_polygon(
        poly(&[(78.0, -16.0), (90.0, -22.0), (92.0, 10.0), (78.0, 16.0)]),
        rgba(skin_sh, 1.0),
        st(0.0, Color32::TRANSPARENT),
    ));

    // Near eye large; far eye narrower and a touch higher.
    eye(p, at(-16.0, -14.0), 26.0 * k, 16.0 * k, lk.eye, true, strained, k);
    eye(p, at(52.0, -20.0), 10.0 * k, 9.0 * k, lk.eye, false, strained, k);

    let brow = if strained { 8.0 } else { 0.0 };
    p.line_segment([at(-46.0, -40.0), at(6.0, -46.0 + brow)], st(4.2 * k, hair));
    p.line_segment([at(40.0, -46.0 + brow), at(66.0, -40.0)], st(3.0 * k, hair));

    // Nose on the turned side, bridge then a tip pointing right.
    // Shadow under the profile nose, on the turned side.
    shade_poly(
        p,
        poly(&[(78.0, -2.0), (96.0, 10.0), (86.0, 22.0), (74.0, 18.0)]),
        rgba([232, 176, 156], 0.15),
        rgba([168, 104, 98], 0.85),
    );
    p.line_segment([at(70.0, 22.0), at(84.0, 24.0)], st(1.8 * k, rgba([150, 88, 86], 0.9)));

    if strained {
        p.add(Shape::convex_polygon(
            poly(&[(22.0, 48.0), (54.0, 44.0), (50.0, 62.0), (24.0, 64.0)]),
            Color32::from_rgb(92, 32, 40),
            st(1.4 * k, Color32::from_rgb(48, 22, 28)),
        ));
        p.line_segment([at(28.0, 52.0), at(48.0, 49.0)], st(1.6 * k, Color32::from_rgb(240, 220, 214)));
    } else {
        p.line_segment([at(24.0, 52.0), at(54.0, 47.0)], st(2.4 * k, Color32::from_rgb(150, 64, 70)));
    }

    // Front hair and bangs, shaded smoothly.
    let front: &[(f32, f32)] = if lk.long {
        &[
            (-74.0, -58.0), (-80.0, -110.0), (-34.0, -158.0), (26.0, -170.0),
            (80.0, -138.0), (100.0, -74.0), (80.0, -54.0), (64.0, -84.0),
            (42.0, -64.0), (24.0, -94.0), (4.0, -62.0), (-16.0, -90.0),
            (-42.0, -60.0), (-56.0, -76.0),
        ]
    } else {
        &[
            (-80.0, -54.0), (-94.0, -98.0), (-46.0, -152.0), (12.0, -174.0),
            (70.0, -148.0), (100.0, -92.0), (86.0, -58.0), (68.0, -76.0),
            (50.0, -58.0), (32.0, -82.0), (10.0, -60.0), (-10.0, -86.0),
            (-30.0, -58.0), (-48.0, -78.0), (-64.0, -52.0),
        ]
    };
    shade_poly(p, poly(front), hair_hi, hair);
    if lk.long {
        shade_poly(
            p,
            poly(&[(72.0, -68.0), (100.0, -36.0), (110.0, 74.0), (88.0, 124.0), (76.0, 22.0)]),
            hair,
            rgba(mix_rgb(lk.hair, [20, 8, 8], 0.45), 1.0),
        );
    } else {
        // Strand cuts live in the bangs, above the eyes.
        for (x0, x1) in [(-58.0, -50.0), (-24.0, -16.0), (14.0, 22.0), (48.0, 56.0)] {
            p.line_segment([at(x0, -128.0), at(x1, -78.0)], st(2.4 * k, rgba(mix_rgb(lk.hair, [0, 0, 0], 0.4), 0.75)));
        }
    }
    p.line_segment(
        [at(-34.0, -130.0), at(30.0, -144.0)],
        st(6.0 * k, rgba(mix_rgb(lk.hair_hi, [255, 255, 255], 0.35), 0.55)),
    );

    for (x, y, flip) in [(-80.0, -76.0, -1.0), (76.0, -84.0, 1.0)] {
        shade_poly(
            p,
            poly(&[
                (x, y),
                (x + flip * 28.0, y + 8.0),
                (x + flip * 24.0, y + 28.0),
                (x - flip * 2.0, y + 20.0),
            ]),
            rgba([236, 64, 52], 1.0),
            rgba([150, 24, 28], 1.0),
        );
        p.circle_filled(at(x + flip * 12.0, y + 14.0), 4.0 * k, Color32::from_rgb(255, 210, 180));
    }

    if strained {
        p.line_segment([at(80.0, -64.0), at(86.0, 12.0)], st(5.0 * k, rgba([255, 64, 48], 0.85)));
        p.line_segment([at(70.0, 18.0), at(42.0, 78.0)], st(4.0 * k, rgba([255, 80, 60], 0.75)));
        p.line_segment([at(92.0, -118.0), at(110.0, -36.0)], st(4.0 * k, rgba([255, 70, 54], 0.7)));
        for (x, y, sc) in [(60.0, -4.0, 1.0), (64.0, 22.0, 0.75), (-50.0, 10.0, 0.7)] {
            p.add(Shape::convex_polygon(
                poly(&[
                    (x, y - 10.0 * sc),
                    (x + 6.0 * sc, y + 2.0 * sc),
                    (x, y + 10.0 * sc),
                    (x - 6.0 * sc, y + 2.0 * sc),
                ]),
                rgba([186, 226, 255], 0.9),
                st(1.0 * k, rgba([80, 140, 190], 0.8)),
            ));
        }
    }
}

fn eye(p: &Painter, c: Pos2, ew: f32, eh: f32, iris: [u8; 3], lit: bool, strained: bool, k: f32) {
    let ink = Color32::from_rgb(28, 18, 24);
    let sclera = if strained { Color32::from_rgb(255, 236, 232) } else { Color32::from_rgb(250, 250, 252) };
    // Open almond, no outline, so it doesn't read as glasses.
    p.add(Shape::convex_polygon(
        vec![
            c + Vec2::new(-ew, eh * 0.1),
            c + Vec2::new(-ew * 0.2, -eh * 0.85),
            c + Vec2::new(ew * 0.7, -eh * 0.55),
            c + Vec2::new(ew, eh * 0.05),
            c + Vec2::new(ew * 0.2, eh * 0.7),
            c + Vec2::new(-ew * 0.55, eh * 0.55),
        ],
        sclera,
        st(0.0, Color32::TRANSPARENT),
    ));
    let ir = eh * if lit { 0.72 } else { 0.62 };
    p.circle_filled(c + Vec2::new(ew * 0.08, eh * 0.02), ir, rgba(iris, 1.0));
    p.circle_filled(c + Vec2::new(ew * 0.08, eh * 0.06), ir * 0.46, Color32::from_rgb(18, 14, 24));
    p.circle_filled(c + Vec2::new(-ir * 0.28, -ir * 0.32), ir * if lit { 0.34 } else { 0.22 }, Color32::WHITE);
    let drop = if strained { eh * 0.32 } else { 0.0 };
    p.line_segment(
        [c + Vec2::new(-ew * 1.05, eh * 0.05 + drop), c + Vec2::new(ew * 1.05, -eh * 0.62 + drop * 0.35)],
        st(if lit { 3.6 * k } else { 2.6 * k }, ink),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_slides_in_holds_and_slides_out() {
        let dur = PLAYER_SECS;
        assert!(banner_slide(0.0, dur) <= 0.001);
        assert!(banner_slide(BANNER_SLIDE, dur) > 0.95);
        assert!(banner_slide(dur * 0.5, dur) > 0.95);
        assert!(banner_slide(dur, dur) <= 0.001);
        assert!(banner_slide(BANNER_SLIDE * 0.4, dur) > banner_slide(BANNER_SLIDE * 0.1, dur));
    }

    #[test]
    fn stress_selection_uses_drama_line_at_high_stress() {
        assert!(!high_stress(0.69));
        assert!(high_stress(0.70));
        assert!(high_stress(1.0));
        let mut card = Card {
            angel: None,
            title: "PALLET RIFLE".into(),
            sub: String::new(),
            line: "Vesper: \"Pallet Rifle!\"".into(),
            pilot: "Vesper".into(),
            pilot_id: 1,
            mech_id: 1,
            attacker: 1,
            target: 10,
            stress: 0.2,
        };
        assert_eq!(banner_line(&card), "Vesper: \"Pallet Rifle!\"");
        card.stress = 1.0;
        let drama = banner_line(&card);
        assert_ne!(drama, card.line);
        assert!(!drama.is_empty());
        let mut pilot = crate::units::Pilot::new(1, "Vesper");
        pilot.stress = 1.0;
        assert_eq!(
            drama,
            crate::characters::dialog_beat(crate::characters::PilotDramaKind::StressSpike, &pilot)
        );
    }

    #[test]
    fn attack_name_starts_clear_of_the_pilot_banner() {
        for (w, h) in [(1280.0, 800.0), (1100.0, 720.0), (800.0, 600.0), (640.0, 480.0)] {
            let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
            let sh = (h * 0.11f32).clamp(48.0, 84.0);
            let strip_top = h * 0.58 - sh;
            let start = banner_right(view, strip_top) + 18.0;
            assert!(start > banner_right(view, strip_top));
            assert!(start < w - 40.0, "no room for the attack name at {w}x{h}");
            let band_h = (h * 0.2f32).clamp(90.0, 170.0);
            let cy = h * 0.58;
            let band_start = banner_right(view, cy - band_h * 0.5) + 18.0;
            assert!(band_start < w - 40.0);
            // Higher on the diagonal is further right, so clearing the strip top clears the title.
            assert!(banner_right(view, strip_top) >= banner_right(view, strip_top + sh));
        }
    }
}
