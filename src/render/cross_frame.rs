//! Framing of the kill's wide shot: where the standing cross, its crossbar
//! ends and its base land on screen, kept inside the visible window with a
//! margin, clear of the KILL card and the bottom HUD strip. The eye is fixed
//! (it was checked against the city); the lens and the aim are fitted here,
//! and the aim follows the cross up when it launches.

use glam::{Vec2, Vec3};

/// Cross geometry the frame must hold (see render/fx.rs), metres from its base.
const TIP_Y: f32 = 26.0;
const BAR_Y: f32 = 17.5;
const BAR_REACH: f32 = 6.5;
const BAR_HALF_H: f32 = 2.2;
const FOOT_Y: f32 = -0.3;
const SHAFT_REACH: f32 = 2.6;

/// Margin kept inside the visible window, as a fraction of its size.
pub const MARGIN: f32 = 0.06;
/// Roll left uncorrected, radians (about 1.4 deg: a lean of about 1.5 deg).
const ROLL_SLACK: f32 = 0.0245;
/// Gap kept to the KILL card, in window heights.
const CARD_GAP: f32 = 0.03;
/// Top of the bottom HUD strip (sync gauge, unit status), in window heights.
const HUD_STRIP_Y: f32 = 0.77;
/// The KILL card (hud/readout.rs: 214 x 94 at 10 px inset, in a 540 px tall
/// window), in window heights.
const CARD_W: f32 = 214.0 / 540.0;
const CARD_H: f32 = 94.0 / 540.0;
const CARD_INSET: f32 = 10.0 / 540.0;

/// A rectangle in window units: the window is 'aspect' wide and 1 tall, y down.
#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
}

impl Rect {
    fn centre(&self) -> Vec2 {
        Vec2::new((self.x0 + self.x1) * 0.5, (self.y0 + self.y1) * 0.5)
    }
    fn intersects(&self, o: &Rect) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }
}

/// The KILL card's rectangle for a window 'aspect' wide with the HUD panel
/// taking 'hud_frac' of its width.
pub fn card_rect(aspect: f32, hud_frac: f32) -> Rect {
    let vr = aspect * (1.0 - hud_frac);
    Rect { x0: vr - CARD_INSET - CARD_W, x1: vr - CARD_INSET, y0: CARD_INSET, y1: CARD_INSET + CARD_H }
}

struct Pin {
    eye: Vec3,
    fwd: Vec3,
    right: Vec3,
    up: Vec3,
    t: f32,
    aspect: f32,
}

impl Pin {
    /// 'roll' turns the camera about its view axis (radians).
    fn new(eye: Vec3, focus: Vec3, fov: f32, aspect: f32, roll: f32) -> Self {
        let fwd = (focus - eye).normalize_or_zero();
        let right0 = fwd.cross(Vec3::Y).normalize_or_zero();
        let up0 = right0.cross(fwd);
        let (s, c) = roll.sin_cos();
        Self { eye, fwd, right: right0 * c + up0 * s, up: up0 * c - right0 * s, t: (fov * 0.5).tan(), aspect }
    }

    /// Window position (units of the window height, y down) of 'p'.
    fn project(&self, p: Vec3) -> Vec2 {
        let d = p - self.eye;
        let z = d.dot(self.fwd).max(0.05);
        let x = d.dot(self.right) / z / (self.t * self.aspect);
        let y = d.dot(self.up) / z / self.t;
        Vec2::new((x + 1.0) * 0.5 * self.aspect, (1.0 - y) * 0.5)
    }
}

/// The points that must stay in frame: tip, base, crossbar corners and the
/// foot of the shaft's glow, with the cross lifted 'lift' metres.
fn points(c: Vec3, lift: f32, right: Vec3) -> [Vec3; 10] {
    let r = Vec3::new(right.x, 0.0, right.z).normalize_or_zero();
    let at = |y: f32, s: f32| c + Vec3::Y * (lift + y) + r * s;
    [
        at(TIP_Y, 0.0),
        at(FOOT_Y, 0.0),
        at(FOOT_Y, SHAFT_REACH),
        at(FOOT_Y, -SHAFT_REACH),
        at(BAR_Y + BAR_HALF_H, BAR_REACH),
        at(BAR_Y + BAR_HALF_H, -BAR_REACH),
        at(BAR_Y - BAR_HALF_H, BAR_REACH),
        at(BAR_Y - BAR_HALF_H, -BAR_REACH),
        at(BAR_Y, BAR_REACH),
        at(BAR_Y, -BAR_REACH),
    ]
}

fn bbox(pin: &Pin, c: Vec3, lift: f32) -> Rect {
    let mut b = Rect { x0: f32::MAX, x1: f32::MIN, y0: f32::MAX, y1: f32::MIN };
    for p in points(c, lift, pin.right) {
        let q = pin.project(p);
        b.x0 = b.x0.min(q.x);
        b.x1 = b.x1.max(q.x);
        b.y0 = b.y0.min(q.y);
        b.y1 = b.y1.max(q.y);
    }
    b
}

/// Aim at the cross's centre, then walk the aim until its box is centred on 'r'.
fn aim(eye: Vec3, c: Vec3, lift: f32, fov: f32, aspect: f32, roll: f32, r: &Rect) -> (Vec3, Rect) {
    let mut focus = c + Vec3::Y * (lift + 12.5);
    let d = (focus - eye).length();
    let mut b = Rect { x0: 0.0, x1: 0.0, y0: 0.0, y1: 0.0 };
    for _ in 0..4 {
        let pin = Pin::new(eye, focus, fov, aspect, roll);
        b = bbox(&pin, c, lift);
        let (bc, rc) = (b.centre(), r.centre());
        // Content moves right when the aim moves left, so the aim goes the other way.
        focus -= pin.right * ((rc.x - bc.x) * 2.0 * pin.t * d);
        focus += pin.up * ((rc.y - bc.y) * 2.0 * pin.t * d);
    }
    (focus, b)
}

/// The fitted shot.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    pub focus: Vec3,
    pub fov: f32,
    /// Box of the cross in window units, and the free region it was fitted to.
    pub bbox: Rect,
    pub region: Rect,
    /// Roll about the view axis that stands the shaft upright, radians.
    pub roll: f32,
    /// Lean of the shaft from vertical on screen after the roll, degrees; and
    /// before it (the lean the same aim would have without the roll).
    pub lean_deg: f32,
    pub lean_unrolled_deg: f32,
}

/// Lean of the shaft from vertical on screen, degrees.
fn lean(eye: Vec3, c: Vec3, lift: f32, focus: Vec3, fov: f32, aspect: f32, roll: f32) -> f32 {
    let pin = Pin::new(eye, focus, fov, aspect, roll);
    let (tip, foot) = (pin.project(c + Vec3::Y * (lift + TIP_Y - 1.0)), pin.project(c + Vec3::Y * (lift + FOOT_Y)));
    (tip.x - foot.x).atan2(foot.y - tip.y).to_degrees()
}

/// Fit the lens and aim for a cross at 'c' lifted 'lift' metres, seen from
/// 'eye'. 'design' is the lens that fills about half the frame (never zoomed
/// in past it); it is widened until the cross fits, with a margin, in the
/// free part of the visible window: left of the KILL card, or below it.
pub fn fit(eye: Vec3, c: Vec3, lift: f32, aspect: f32, hud_frac: f32, design: f32) -> Fit {
    let vr = aspect * (1.0 - hud_frac);
    let card = card_rect(aspect, hud_frac);
    let mx = MARGIN * vr;
    let regions = [
        Rect { x0: mx, x1: card.x0 - CARD_GAP, y0: MARGIN, y1: HUD_STRIP_Y },
        Rect { x0: mx, x1: vr - mx, y0: card.y1 + CARD_GAP, y1: HUD_STRIP_Y },
    ];
    let mut best: Option<(f32, Rect)> = None;
    for r in regions {
        let mut fov = design;
        for _ in 0..8 {
            let (_, b) = aim(eye, c, 0.0, fov, aspect, 0.0, &r);
            let s = ((b.x1 - b.x0) / (r.x1 - r.x0)).max((b.y1 - b.y0) / (r.y1 - r.y0));
            if s <= 1.0 {
                break;
            }
            fov = 2.0 * ((fov * 0.5).tan() * s * 1.02).atan();
        }
        // The first (left) region wins ties: the cross stays in the left third.
        if best.map_or(true, |(f, _)| fov < f - 0.02) {
            best = Some((fov, r));
        }
    }
    let (fov, region) = best.unwrap_or((design, regions[0]));
    let (focus0, _) = aim(eye, c, lift, fov, aspect, 0.0, &region);
    let lean_unrolled_deg = lean(eye, c, lift, focus0, fov, aspect, 0.0);
    // Roll the camera until the shaft is vertical (secant steps; the aim is
    // re-centred each time because the roll moves the box).
    let mut roll = 0.0f32;
    for _ in 0..3 {
        let focus = aim(eye, c, lift, fov, aspect, roll, &region).0;
        let l0 = lean(eye, c, lift, focus, fov, aspect, roll);
        let l1 = lean(eye, c, lift, focus, fov, aspect, roll + 0.04);
        let slope = (l1 - l0) / 0.04;
        if slope.abs() > 1.0 {
            roll -= l0 / slope;
        }
    }
    // A dead zone: the roll only takes out the lean beyond about 1.5 deg, so the
    // image does not swing for the last degrees (the shaft stays within 1.5 deg).
    roll -= roll.clamp(-ROLL_SLACK, ROLL_SLACK);
    let (focus, b) = aim(eye, c, lift, fov, aspect, roll, &region);
    let lean_deg = lean(eye, c, lift, focus, fov, aspect, roll);
    Fit { focus, fov, bbox: b, region, roll, lean_deg, lean_unrolled_deg }
}

/// Smallest gap, as a fraction of the visible window, between the cross's box
/// and the visible window's edges; negative when it spills out. Also true
/// when it clears the KILL card.
pub fn margins(f: &Fit, aspect: f32, hud_frac: f32) -> (f32, bool) {
    let vr = aspect * (1.0 - hud_frac);
    let b = f.bbox;
    let m = (b.x0 / vr).min((vr - b.x1) / vr).min(b.y0).min(1.0 - b.y1);
    (m, !b.intersects(&card_rect(aspect, hud_frac)))
}

thread_local! {
    static LOGGED: std::cell::Cell<i32> = const { std::cell::Cell::new(-1) };
}

/// Log the fit about every 0.3 s of the cross's life (the frame is fitted twice a frame).
pub fn report(f: &Fit, age: f32, aspect: f32, hud_frac: f32) {
    let bucket = (age / 0.3) as i32;
    if LOGGED.with(|l| l.replace(bucket)) == bucket {
        return;
    }
    let (m, clear) = margins(f, aspect, hud_frac);
    let vr = aspect * (1.0 - hud_frac);
    log::info!(
        "cross frame: age {age:.2} fov {:.2} roll {:.1} deg lean {:.1} deg (unrolled {:.1}) margin {:.1}% box x {:.2}-{:.2} of {vr:.2}, y {:.2}-{:.2}, clear of KILL card {clear}, region x {:.2}-{:.2}",
        f.fov,
        f.roll.to_degrees(),
        f.lean_deg,
        f.lean_unrolled_deg,
        m * 100.0,
        f.bbox.x0,
        f.bbox.x1,
        f.bbox.y0,
        f.bbox.y1,
        f.region.x0,
        f.region.x1
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two vantages the autoplay kills pick, and their crosses.
    const KILLS: [(Vec3, Vec3); 2] = [
        (Vec3::new(61.96, 24.0, 36.0), Vec3::new(10.0, -0.18, 6.0)),
        (Vec3::new(61.43, 24.0, -12.96), Vec3::new(6.0, -0.18, 10.0)),
    ];

    #[test]
    fn the_whole_cross_stays_in_frame_clear_of_the_kill_card_and_upright() {
        for (eye, c) in KILLS {
            for (aspect, hud) in [(1100.0 / 720.0, 360.0 / 1100.0), (1280.0 / 800.0, 360.0 / 1280.0), (1.9, 0.19)] {
                let design = (2.0 * (22.0 / (eye - (c + Vec3::Y * 12.0)).length()).atan()).clamp(0.3, 0.7);
                for age in [0.0, 0.3, 0.9, 1.5, 1.8, 2.1, 2.4, 2.6] {
                    let lift = super::super::fx::cross_lift(age);
                    let f = fit(eye, c, lift, aspect, hud, design);
                    let (m, clear) = margins(&f, aspect, hud);
                    assert!(m >= 0.05, "margin {m} at age {age} aspect {aspect} eye {eye:?}: {f:?}");
                    assert!(clear, "cross box overlaps the KILL card at age {age}: {f:?}");
                    assert!(f.lean_deg.abs() < 3.0, "lean {} at age {age} aspect {aspect}", f.lean_deg);
                }
            }
        }
    }
}
