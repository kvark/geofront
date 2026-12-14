//! Cut-in illustrations, painted procedurally at startup by a tiny CPU
//! rasteriser (signed-distance shapes, anti-aliased, ink outlines and
//! two-tone cel shading) and uploaded once as egui textures. No image
//! assets: anime pilot busts per pilot, Eva head-and-shoulders, and the two
//! Angels (Sachiel-style Mass, Shamshel-style Splinter).

use crate::characters::portrait_rgb;
use crate::units::AlienKind;
use egui::{ColorImage, TextureHandle, TextureOptions};
use glam::Vec2;
use std::collections::HashMap;

type Rgb = [f32; 3];
const INK: Rgb = [0.07, 0.05, 0.09];

fn rgb(c: [u8; 3]) -> Rgb {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0]
}
fn mul(c: Rgb, k: f32) -> Rgb {
    [c[0] * k, c[1] * k, c[2] * k]
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

// --- signed distances (pixels; negative inside) ---
fn sd_circle(p: Vec2, c: Vec2, r: f32) -> f32 {
    (p - c).length() - r
}
fn sd_ellipse(p: Vec2, c: Vec2, r: Vec2) -> f32 {
    (((p - c) / r).length() - 1.0) * r.min_element()
}
fn sd_seg(p: Vec2, a: Vec2, b: Vec2, ra: f32, rb: f32) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = (pa.dot(ba) / ba.dot(ba)).clamp(0.0, 1.0);
    (pa - ba * h).length() - (ra + (rb - ra) * h)
}
fn sd_poly(p: Vec2, pts: &[Vec2]) -> f32 {
    let n = pts.len();
    let mut d = (p - pts[0]).length_squared();
    let mut s = 1.0;
    let mut j = n - 1;
    for i in 0..n {
        let e = pts[j] - pts[i];
        let w = p - pts[i];
        let b = w - e * (w.dot(e) / e.dot(e)).clamp(0.0, 1.0);
        d = d.min(b.dot(b));
        let c1 = p.y >= pts[i].y;
        let c2 = p.y < pts[j].y;
        let c3 = e.x * w.y > e.y * w.x;
        if (c1 && c2 && c3) || (!c1 && !c2 && !c3) {
            s = -s;
        }
        j = i;
    }
    s * d.sqrt()
}

thread_local! {
    /// Which horizontal strip (index, count) the next 'Canvas::scaled' covers.
    /// (0, 1) is the whole image; the web bake draws one strip per frame.
    static STRIP: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 1)) };
}

struct Canvas {
    w: usize,
    h: usize,
    /// Rows [sy0, sy1) of the full 'h' are stored and drawn (a strip).
    sy0: usize,
    sy1: usize,
    /// Supersampling: shapes are given in design pixels, the canvas is
    /// 'ss' times larger.
    ss: f32,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, sy0: 0, sy1: h, ss: 1.0, px: vec![[0.0; 4]; w * h] }
    }

    /// A canvas 'ss' times the design size 'w' x 'h'.
    fn scaled(w: usize, h: usize, ss: f32) -> Self {
        let (w, h) = ((w as f32 * ss) as usize, (h as f32 * ss) as usize);
        let (i, n) = STRIP.with(|s| s.get());
        let (sy0, sy1) = (h * i / n, h * (i + 1) / n);
        Self { w, h, sy0, sy1, ss, px: vec![[0.0; 4]; w * (sy1 - sy0)] }
    }

    fn blend(&mut self, x: usize, y: usize, c: Rgb, a: f32) {
        if a <= 0.0 {
            return;
        }
        let d = &mut self.px[(y - self.sy0) * self.w + x];
        let na = a + d[3] * (1.0 - a);
        for k in 0..3 {
            d[k] = (c[k] * a + d[k] * d[3] * (1.0 - a)) / na.max(1e-5);
        }
        d[3] = na;
    }

    /// Fill 'sdf' with 'paint', with an ink outline 'ow' pixels wide.
    fn shape(&mut self, sdf: &dyn Fn(Vec2) -> f32, paint: &dyn Fn(Vec2) -> Rgb, ow: f32) {
        // Coarse scan for the bounding box, then the fine pass inside it.
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        let step = 3;
        for y in (self.sy0..self.sy1 + step).step_by(step) {
            for x in (0..self.w + step).step_by(step) {
                if sdf(v(x as f32, y as f32) / self.ss) * self.ss < (ow + 4.0) * self.ss {
                    x0 = x0.min(x.saturating_sub(step));
                    y0 = y0.min(y.saturating_sub(step));
                    x1 = x1.max(x + step);
                    y1 = y1.max(y + step);
                }
            }
        }
        for y in y0.max(self.sy0)..y1.min(self.sy1) {
            for x in x0..x1.min(self.w) {
                let p = v(x as f32 + 0.5, y as f32 + 0.5) / self.ss;
                let d = sdf(p) * self.ss;
                if ow > 0.0 {
                    self.blend(x, y, INK, (0.5 - (d - ow * self.ss)).clamp(0.0, 1.0));
                }
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, paint(p), cov);
                }
            }
        }
    }

    /// Painted fill: 'paint', plus a rim light of 'rim' on edges facing
    /// 'dir' (within 'rw' px of the contour), with an 'ow' ink contour.
    fn painted(&mut self, sdf: &dyn Fn(Vec2) -> f32, paint: &dyn Fn(Vec2) -> Rgb, ow: f32, rim: Rgb, dir: Vec2, rw: f32) {
        let dir = dir.normalize();
        self.shape(
            &|p| sdf(p),
            &|p| {
                let d = sdf(p);
                let e = 1.0;
                let g = Vec2::new(sdf(p + Vec2::X * e) - sdf(p - Vec2::X * e), sdf(p + Vec2::Y * e) - sdf(p - Vec2::Y * e)).normalize_or_zero();
                let edge = (1.0 + d / rw).clamp(0.0, 1.0);
                let k = (g.dot(dir)).max(0.0) * edge;
                mix(paint(p), rim, k.powf(0.7))
            },
            ow,
        );
    }

    /// Translucent soft glow: coverage fades over 'soft' px, times 'a'.
    fn glow(&mut self, sdf: &dyn Fn(Vec2) -> f32, col: Rgb, a: f32, soft: f32) {
        // Coarse scan for the bounding box first, as in 'shape'.
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        let step = 4;
        for y in (self.sy0..self.sy1 + step).step_by(step) {
            for x in (0..self.w + step).step_by(step) {
                if sdf(v(x as f32, y as f32) / self.ss) < soft + 4.0 {
                    x0 = x0.min(x.saturating_sub(step));
                    y0 = y0.min(y.saturating_sub(step));
                    x1 = x1.max(x + step);
                    y1 = y1.max(y + step);
                }
            }
        }
        for y in y0.max(self.sy0)..y1.min(self.sy1) {
            for x in x0..x1.min(self.w) {
                let d = sdf(v(x as f32 + 0.5, y as f32 + 0.5) / self.ss);
                if d < soft {
                    self.blend(x, y, col, (1.0 - d.max(0.0) / soft) * a);
                }
            }
        }
    }

    fn flat(&mut self, sdf: &dyn Fn(Vec2) -> f32, c: Rgb, ow: f32) {
        self.shape(sdf, &|_| c, ow);
    }

    fn image(&self) -> ColorImage {
        let mut bytes = Vec::with_capacity(self.w * (self.sy1 - self.sy0) * 4);
        for p in &self.px {
            for k in 0..3 {
                bytes.push((p[k].clamp(0.0, 1.0) * 255.0) as u8);
            }
            bytes.push((p[3].clamp(0.0, 1.0) * 255.0) as u8);
        }
        ColorImage::from_rgba_unmultiplied([self.w, self.sy1 - self.sy0], &bytes)
    }
}

/// Two-tone cel shade: lit 'base' toward the upper left, 'shade' beyond a
/// soft terminator along 'dir' through 'c'.
fn cel(p: Vec2, c: Vec2, dir: Vec2, base: Rgb, shade: Rgb) -> Rgb {
    let t = ((p - c).dot(dir.normalize()) / 1.5).clamp(-0.5, 0.5) + 0.5;
    mix(base, shade, t)
}

fn hair_rgb(id: u32) -> Rgb {
    rgb(match id % 6 {
        0 => [38, 44, 70],    // blue-black
        1 => [196, 64, 54],   // red
        2 => [150, 196, 230], // pale blue
        3 => [230, 196, 110], // blonde
        4 => [70, 40, 50],    // auburn-dark
        _ => [120, 90, 160],  // violet
    })
}

fn eye_rgb(id: u32) -> Rgb {
    rgb(match id % 6 {
        0 => [60, 140, 230],
        1 => [230, 120, 60],
        2 => [200, 40, 60],
        3 => [80, 180, 120],
        4 => [150, 90, 220],
        _ => [220, 180, 60],
    })
}

/// Anime pilot bust: plugsuit with chest plate and collar, neck, cel-shaded
/// face, back hair + spiky bangs, big eyes, A10 clips.
fn pilot(id: u32) -> ColorImage {
    let (w, h) = (200usize, 240usize);
    let mut c = Canvas::new(w, h);
    let suit = rgb(portrait_rgb(id));
    let hair = hair_rgb(id);
    let skin = [1.0, 0.86, 0.76];
    let skin_sh = [0.93, 0.7, 0.62];
    let light = v(1.0, 0.4);
    // Back hair (behind the head), a little longer on one pilot in two.
    let long = if id % 2 == 1 { 40.0 } else { 0.0 };
    let back = vec![v(52.0, 70.0), v(100.0, 26.0), v(150.0, 70.0), v(158.0, 132.0 + long), v(136.0, 150.0 + long), v(64.0, 150.0 + long), v(42.0, 132.0 + long)];
    c.shape(&|p| sd_poly(p, &back), &|p| cel(p, v(100.0, 90.0), light, hair, mul(hair, 0.62)), 2.5);
    // Plugsuit shoulders and chest.
    let body = vec![v(8.0, 240.0), v(22.0, 196.0), v(62.0, 172.0), v(138.0, 172.0), v(178.0, 196.0), v(192.0, 240.0)];
    c.shape(&|p| sd_poly(p, &body), &|p| cel(p, v(100.0, 200.0), light, suit, mul(suit, 0.66)), 2.5);
    // White chest plate + collar ring + shoulder pads.
    let plate = vec![v(70.0, 180.0), v(130.0, 180.0), v(122.0, 236.0), v(78.0, 236.0)];
    c.shape(&|p| sd_poly(p, &plate), &|p| cel(p, v(100.0, 205.0), light, [0.96, 0.96, 0.98], [0.72, 0.74, 0.82]), 2.0);
    c.flat(&|p| sd_circle(p, v(100.0, 214.0), 8.0), [0.9, 0.2, 0.18], 1.5);
    for sx in [-1.0f32, 1.0] {
        let pad = vec![v(100.0 + sx * 60.0, 174.0), v(100.0 + sx * 92.0, 194.0), v(100.0 + sx * 86.0, 222.0), v(100.0 + sx * 56.0, 196.0)];
        c.shape(&|p| sd_poly(p, &pad), &|p| cel(p, v(100.0 + sx * 72.0, 196.0), light, mul(suit, 1.15), mul(suit, 0.7)), 2.0);
    }
    // Neck with collar.
    c.shape(&|p| sd_seg(p, v(100.0, 140.0), v(100.0, 176.0), 15.0, 17.0), &|p| cel(p, v(100.0, 160.0), light, skin, skin_sh), 2.0);
    c.flat(&|p| sd_seg(p, v(80.0, 176.0), v(120.0, 176.0), 6.0, 6.0), mul(suit, 0.5), 1.5);
    // Face: rounded top + pointed anime chin.
    let face = move |p: Vec2| {
        let top = sd_circle(p, v(100.0, 92.0), 46.0);
        let chin = sd_poly(p, &[v(56.0, 98.0), v(144.0, 98.0), v(124.0, 140.0), v(100.0, 152.0), v(76.0, 140.0)]);
        top.min(chin)
    };
    c.shape(&face, &|p| cel(p, v(116.0, 100.0), light, skin, skin_sh), 2.5);
    // Ears.
    for sx in [-1.0f32, 1.0] {
        c.shape(&|p| sd_ellipse(p, v(100.0 + sx * 47.0, 104.0), v(7.0, 12.0)), &|_| skin_sh, 2.0);
    }
    // Eyes.
    let iris = eye_rgb(id);
    for sx in [-1.0f32, 1.0] {
        let e = v(100.0 + sx * 21.0, 106.0);
        let white = move |p: Vec2| sd_ellipse(p, e, v(13.0, 11.0));
        c.flat(&white, [0.99, 0.99, 1.0], 0.0);
        let ir = move |p: Vec2| sd_ellipse(p, e + v(-sx * 1.0, 1.5), v(8.5, 10.5)).max(white(p));
        c.shape(&ir, &|p| mix(mul(iris, 0.55), mul(iris, 1.25), ((p.y - e.y + 8.0) / 18.0).clamp(0.0, 1.0)), 0.0);
        c.flat(&move |p| sd_ellipse(p, e + v(-sx * 1.0, 2.0), v(4.0, 5.5)).max(white(p)), [0.05, 0.04, 0.08], 0.0);
        c.flat(&move |p| sd_circle(p, e + v(-4.0, -3.5), 3.0), [1.0, 1.0, 1.0], 0.0);
        c.flat(&move |p| sd_circle(p, e + v(3.5, 4.0), 1.5), [1.0, 1.0, 1.0], 0.0);
        // Upper lash line (thick, flicked out) and brow.
        let lash = vec![e + v(-15.0 * sx, 2.0), e + v(-12.0 * sx, -9.0), e + v(2.0 * sx, -13.0), e + v(16.0 * sx, -8.0), e + v(19.0 * sx, -12.0), e + v(14.0 * sx, -4.0), e + v(1.0 * sx, -9.5), e + v(-11.0 * sx, -6.0)];
        c.flat(&|p| sd_poly(p, &lash), INK, 0.0);
        c.flat(&|p| sd_seg(p, e + v(-13.0 * sx, -20.0), e + v(12.0 * sx, -24.0 + 3.0 * sx), 2.6, 1.6), mul(hair, 0.5), 0.0);
    }
    // Nose and mouth.
    c.flat(&|p| sd_seg(p, v(103.0, 120.0), v(100.0, 126.0), 1.1, 1.1), [0.7, 0.45, 0.42], 0.0);
    c.flat(&|p| sd_seg(p, v(92.0, 138.0), v(108.0, 136.0), 1.4, 1.2), [0.55, 0.25, 0.25], 0.0);
    // Front bangs: spiky locks over the forehead.
    let bangs = vec![
        v(50.0, 96.0), v(54.0, 62.0), v(76.0, 40.0), v(104.0, 34.0), v(132.0, 42.0), v(150.0, 64.0), v(152.0, 100.0),
        v(140.0, 76.0), v(132.0, 96.0), v(122.0, 70.0), v(112.0, 92.0), v(100.0, 66.0), v(88.0, 94.0), v(80.0, 70.0), v(68.0, 98.0), v(62.0, 78.0),
    ];
    c.shape(&|p| sd_poly(p, &bangs), &|p| {
        let base = cel(p, v(104.0, 60.0), light, hair, mul(hair, 0.62));
        // Glossy highlight band across the crown.
        let hl = ((p - v(96.0, 52.0)).length() - 30.0).abs() < 3.0 && p.y < 60.0;
        if hl { mix(base, [1.0, 1.0, 1.0], 0.45) } else { base }
    }, 2.5);
    // A10 neural clips.
    for sx in [-1.0f32, 1.0] {
        let cl = vec![v(100.0 + sx * 40.0, 56.0), v(100.0 + sx * 56.0, 62.0), v(100.0 + sx * 52.0, 74.0), v(100.0 + sx * 38.0, 68.0)];
        c.shape(&|p| sd_poly(p, &cl), &|_| [0.85, 0.12, 0.12], 1.8);
    }
    c.image()
}

/// Eva head and shoulders, after Unit-01: a long narrow head with a single
/// long forehead horn, a recessed visor with two eyes, a long narrow jaw
/// with green seams, on a thin neck between shoulder pylons. Variant 1 is
/// Unit-00 style: blue and white, no horn, a single cyclops lens.
fn eva(variant: u32) -> ColorImage {
    let (w, h) = (260usize, 230usize);
    let mut c = Canvas::new(w, h);
    let unit00 = variant % 2 == 1;
    let (armor, accent, eye) = if unit00 {
        ([0.86, 0.88, 0.92], [0.98, 0.62, 0.15], [1.0, 0.55, 0.2])
    } else {
        ([0.42, 0.26, 0.62], [0.45, 0.85, 0.3], [1.0, 0.95, 0.45])
    };
    let trim = if unit00 { [0.22, 0.38, 0.78] } else { [0.32, 0.18, 0.48] };
    let light = v(1.0, 0.5);
    let sh = mul(armor, 0.58);
    // Shoulder pylons: tall, rounded tops, an accent band.
    for sx in [-1.0f32, 1.0] {
        let x = 130.0 + sx * 84.0;
        let py = move |p: Vec2| sd_poly(p, &[v(x - 38.0, 150.0), v(x + 38.0, 150.0), v(x + 34.0, 232.0), v(x - 34.0, 232.0)]).min(sd_ellipse(p, v(x, 152.0), v(38.0, 22.0)));
        c.shape(&py, &|p| cel(p, v(x + sx * 10.0, 180.0), light, armor, sh), 3.0);
        let band = vec![v(x - 36.0, 176.0), v(x + 36.0, 176.0), v(x + 35.0, 188.0), v(x - 35.0, 188.0)];
        c.flat(&|p| sd_poly(p, &band), if unit00 { trim } else { accent }, 1.5);
    }
    // Long thin neck in segments.
    c.shape(&|p| sd_seg(p, v(130.0, 150.0), v(130.0, 220.0), 15.0, 22.0), &|p| cel(p, v(130.0, 180.0), light, mul(trim, 0.9), mul(trim, 0.5)), 3.0);
    for i in 0..3 {
        let y = 172.0 + i as f32 * 14.0;
        c.flat(&|p| sd_seg(p, v(116.0, y), v(144.0, y), 1.2, 1.2), mul(trim, 0.35), 0.0);
    }
    // Swept-back side fins.
    for sx in [-1.0f32, 1.0] {
        let fin = vec![v(130.0 + sx * 20.0, 60.0), v(130.0 + sx * 46.0, 40.0), v(130.0 + sx * 26.0, 92.0)];
        c.shape(&|p| sd_poly(p, &fin), &|_| mul(armor, 0.8), 2.0);
    }
    // Head: narrow forehead, slight cheeks, long jaw to a narrow chin.
    let head = vec![v(119.0, 44.0), v(141.0, 44.0), v(152.0, 78.0), v(150.0, 112.0), v(141.0, 148.0), v(135.0, 170.0), v(125.0, 170.0), v(119.0, 148.0), v(110.0, 112.0), v(108.0, 78.0)];
    c.shape(&|p| sd_poly(p, &head) - 2.0, &|p| cel(p, v(134.0, 100.0), light, armor, sh), 3.0);
    // Jaw: accent side seams and the closed mouth line.
    for sx in [-1.0f32, 1.0] {
        c.flat(&|p| sd_seg(p, v(130.0 + sx * 17.0, 112.0), v(130.0 + sx * 6.0, 160.0), 2.4, 1.6), accent, 0.0);
    }
    c.flat(&|p| sd_seg(p, v(122.0, 140.0), v(138.0, 140.0), 1.1, 1.1), INK, 0.0);
    // Recessed visor: dark slot with a bevel, eyes glowing inside.
    let visor = vec![v(112.0, 78.0), v(148.0, 78.0), v(145.0, 100.0), v(115.0, 100.0)];
    c.flat(&|p| sd_poly(p, &visor) - 1.5, mul(armor, 0.3), 0.0);
    c.flat(&|p| sd_poly(p, &visor) + 1.5, [0.05, 0.04, 0.07], 0.0);
    if unit00 {
        let e = v(130.0, 89.0);
        c.flat(&move |p| sd_circle(p, e, 13.0), mul(eye, 0.35), 0.0);
        c.flat(&move |p| sd_circle(p, e, 8.5), eye, 1.5);
        c.flat(&move |p| sd_circle(p, e + v(-2.5, -2.5), 2.5), [1.0, 1.0, 1.0], 0.0);
    } else {
        for sx in [-1.0f32, 1.0] {
            let e = v(130.0 + sx * 9.0, 90.0);
            let glow = move |p: Vec2| sd_ellipse(p, e, v(5.5, 3.6));
            c.flat(&move |p| glow(p) - 4.0, mul(eye, 0.3), 0.0);
            c.flat(&glow, eye, 0.0);
            c.flat(&move |p| sd_circle(p, e, 1.6), [1.0, 1.0, 1.0], 0.0);
        }
        // Single long forehead horn, with a collar at its base.
        let horn = vec![v(124.0, 58.0), v(129.0, 2.0), v(133.0, 2.0), v(137.0, 58.0)];
        c.shape(&|p| sd_poly(p, &horn), &|p| cel(p, v(131.0, 30.0), light, mul(armor, 1.15), sh), 2.5);
        c.flat(&|p| sd_ellipse(p, v(130.5, 58.0), v(10.0, 5.0)), mul(armor, 0.75), 2.0);
    }
    c.image()
}

/// Full-frame Eva close-up for the attack beat, in 3/4 view facing right:
/// layered armour plates (cranium, temple plate, face plate, brow ridge),
/// a recessed socket with the near eye large and the far eye small, the
/// single long horn sweeping up and forward (Unit-01), a long jaw with a
/// slatted mouth guard and pointed chin, a segmented neck and a shoulder
/// pylon. Painted: gradients, cel layers, rim light, specular, heavy outer
/// contours and thin panel lines with rivets and vents. Unit-00 variant:
/// white/blue, no horn, a single round lens.
fn eva_closeup(variant: u32) -> ColorImage {
    let mut c = Canvas::scaled(640, 400, 1.5);
    let unit00 = variant % 2 == 1;
    let (armor, accent, eye) = if unit00 {
        ([0.88, 0.9, 0.95], [0.98, 0.62, 0.15], [1.0, 0.5, 0.15])
    } else {
        ([0.47, 0.29, 0.7], [0.45, 0.9, 0.32], [1.0, 0.96, 0.5])
    };
    let trim = if unit00 { [0.2, 0.36, 0.8] } else { [0.3, 0.16, 0.46] };
    let dark = mul(armor, 0.55);
    let rim = [0.8, 1.0, 1.0];
    let rdir = v(0.85, -0.2);
    // Design space: head ~200 units tall, facing +x; mapped at 1.6x, tilted.
    let k = 1.6f32;
    let (sn, cs) = (-0.12f32).sin_cos();
    let o = v(392.0, 200.0);
    let d0 = v(150.0, 120.0);
    let to = move |p: Vec2| {
        let q = (p - o) / k;
        v(q.x * cs + q.y * sn, -q.x * sn + q.y * cs) + d0
    };
    let poly = |pts: Vec<Vec2>| move |p: Vec2| sd_poly(to(p), &pts) * k;
    let seg = |a: Vec2, b: Vec2, r: f32| move |p: Vec2| sd_seg(to(p), a, b, r, r) * k;
    let shade = move |base: Rgb, c0: Vec2, r: f32| move |p: Vec2| painted_shade(base, to(p), c0, r);

    // Shoulder pylon (lower left) and the segmented neck.
    let pyl = poly(vec![v(-40.0, 196.0), v(70.0, 180.0), v(96.0, 330.0), v(-30.0, 340.0)]);
    c.painted(&pyl, &shade(armor, v(30.0, 240.0), 90.0), 6.0, rim, rdir, 12.0);
    c.flat(&poly(vec![v(-36.0, 226.0), v(78.0, 212.0), v(81.0, 228.0), v(-34.0, 242.0)]), if unit00 { trim } else { accent }, 2.0);
    for (a, b) in [(v(10.0, 270.0), v(80.0, 262.0)), (v(14.0, 300.0), v(86.0, 292.0))] {
        c.flat(&seg(a, b, 0.5), INK, 0.0);
    }
    c.painted(&|p| sd_seg(to(p), v(140.0, 190.0), v(118.0, 320.0), 34.0, 42.0) * k, &shade(trim, v(130.0, 250.0), 50.0), 6.0, rim, rdir, 10.0);
    for i in 0..4 {
        let y = 222.0 + i as f32 * 22.0;
        c.flat(&seg(v(100.0 - i as f32 * 3.0, y), v(166.0 - i as f32 * 4.0, y - 6.0), 1.0), mul(trim, 0.35), 0.0);
    }
    // Cranium (back of the helmet).
    let cran = vec![v(70.0, 62.0), v(110.0, 30.0), v(160.0, 26.0), v(192.0, 48.0), v(200.0, 94.0), v(188.0, 130.0), v(150.0, 152.0), v(100.0, 152.0), v(70.0, 120.0)];
    c.painted(&poly(cran), &shade(armor, v(130.0, 80.0), 80.0), 7.0, rim, rdir, 14.0);
    // Cranium seams and rivets.
    c.flat(&seg(v(96.0, 44.0), v(84.0, 118.0), 0.6), INK, 0.0);
    c.flat(&seg(v(120.0, 30.0), v(112.0, 90.0), 0.5), INK, 0.0);
    for (x, y) in [(92.0f32, 60.0f32), (88.0, 100.0), (116.0, 46.0)] {
        c.flat(&move |p| sd_circle(to(p), v(x, y), 2.2) * k, mul(armor, 1.35), 0.8);
    }
    // Back fin.
    c.painted(&poly(vec![v(76.0, 66.0), v(20.0, 22.0), v(70.0, 96.0)]), &shade(dark, v(60.0, 60.0), 40.0), 5.0, rim, rdir, 6.0);
    // Temple / ear plate on the near side, with vents.
    let temple = vec![v(78.0, 90.0), v(122.0, 82.0), v(136.0, 120.0), v(124.0, 162.0), v(88.0, 160.0), v(72.0, 128.0)];
    c.painted(&poly(temple), &shade(dark, v(104.0, 120.0), 50.0), 5.0, rim, rdir, 8.0);
    for i in 0..3 {
        let y = 112.0 + i as f32 * 12.0;
        c.flat(&seg(v(90.0, y), v(118.0, y - 3.0), 1.6), [0.06, 0.04, 0.08], 0.0);
    }
    c.flat(&move |p| sd_circle(to(p), v(104.0, 98.0), 6.0) * k, mul(trim, 1.2), 1.5);
    // Jaw hinge plate.
    c.painted(&poly(vec![v(120.0, 150.0), v(154.0, 140.0), v(162.0, 198.0), v(130.0, 204.0)]), &shade(mul(armor, 0.8), v(140.0, 170.0), 30.0), 5.0, rim, rdir, 6.0);
    // Face plate (front).
    let face = vec![v(148.0, 58.0), v(198.0, 60.0), v(216.0, 100.0), v(210.0, 140.0), v(188.0, 168.0), v(160.0, 170.0), v(144.0, 128.0)];
    c.painted(&poly(face), &shade(mul(armor, 1.08), v(180.0, 100.0), 60.0), 6.0, rim, rdir, 16.0);
    c.flat(&seg(v(150.0, 128.0), v(206.0, 136.0), 0.5), INK, 0.0);
    c.flat(&seg(v(172.0, 60.0), v(166.0, 84.0), 0.45), INK, 0.0);
    // Long jaw with the slatted mouth guard and a pointed chin.
    let jaw = vec![v(150.0, 134.0), v(208.0, 140.0), v(218.0, 178.0), v(200.0, 216.0), v(194.0, 236.0), v(176.0, 222.0), v(152.0, 190.0)];
    c.painted(&poly(jaw.clone()), &shade(mul(armor, 0.95), v(184.0, 180.0), 50.0), 6.0, rim, rdir, 12.0);
    let guard = vec![v(166.0, 162.0), v(210.0, 166.0), v(206.0, 196.0), v(172.0, 196.0)];
    c.painted(&poly(guard), &shade(accent, v(188.0, 178.0), 30.0), 3.0, [1.0, 1.0, 0.9], rdir, 4.0);
    for i in 0..6 {
        let x = 174.0 + i as f32 * 6.0;
        c.flat(&seg(v(x, 166.0), v(x + 0.5, 194.0), 0.7), mul(accent, 0.3), 0.0);
    }
    c.flat(&seg(v(168.0, 180.0), v(208.0, 182.0), 0.5), mul(accent, 0.35), 0.0);
    // Brow ridge overhanging the socket.
    c.painted(&poly(vec![v(140.0, 68.0), v(214.0, 72.0), v(220.0, 86.0), v(144.0, 84.0)]), &shade(mul(armor, 0.9), v(180.0, 76.0), 30.0), 4.5, rim, rdir, 5.0);
    // Recessed socket and eyes (near large, far small at the edge).
    let sock = vec![v(152.0, 88.0), v(214.0, 92.0), v(210.0, 112.0), v(158.0, 112.0)];
    c.flat(&poly(sock.clone()), mul(armor, 0.25), 0.0);
    c.flat(&|p| sd_poly(to(p), &sock) * k + 2.5, [0.03, 0.02, 0.05], 0.0);
    if unit00 {
        let e = v(184.0, 100.0);
        c.glow(&move |p| sd_circle(to(p), e, 9.0) * k, eye, 0.55, 26.0);
        c.flat(&move |p| sd_circle(to(p), e, 9.0) * k, eye, 1.5);
        c.flat(&move |p| sd_circle(to(p), e + v(-2.5, -2.5), 2.6) * k, [1.0, 1.0, 1.0], 0.0);
    } else {
        for (e, r) in [(v(178.0, 100.0), v(15.0, 5.5)), (v(207.0, 100.0), v(5.0, 4.5))] {
            c.glow(&move |p| sd_ellipse(to(p), e, r) * k, eye, 0.5, 22.0);
            c.flat(&move |p| sd_ellipse(to(p), e, r) * k, eye, 0.0);
            c.flat(&move |p| sd_ellipse(to(p), e, r * 0.4) * k, [1.0, 1.0, 1.0], 0.0);
        }
        // The single long horn, sweeping up and forward off the frame.
        let horn = vec![v(160.0, 50.0), v(186.0, 46.0), v(250.0, -110.0), v(240.0, -116.0)];
        c.painted(&poly(horn), &shade(mul(armor, 1.12), v(200.0, -20.0), 60.0), 6.0, rim, rdir, 10.0);
        c.flat(&seg(v(176.0, 44.0), v(242.0, -100.0), 0.5), mul(armor, 0.5), 0.0);
        c.painted(&|p| sd_ellipse(to(p), v(173.0, 50.0), v(17.0, 7.0)) * k, &shade(mul(armor, 0.8), v(173.0, 50.0), 15.0), 4.0, rim, rdir, 4.0);
    }
    c.image()
}

/// Painted shading shared by the full-frame illustrations: a light-to-dark
/// gradient, two cel shadow layers and a soft specular spot (design px).
fn painted_shade(base: Rgb, q: Vec2, c0: Vec2, radius: f32) -> Rgb {
    let light = v(-0.7, -0.7).normalize();
    let t = ((q - c0).dot(-light) / radius).clamp(-1.0, 1.0);
    let grad = mix(mul(base, 1.2), mul(base, 0.7), t * 0.5 + 0.5);
    let s1 = if t > 0.15 { mul(grad, 0.78) } else { grad };
    let s2 = if t > 0.6 { mul(s1, 0.8) } else { s1 };
    let spec = (1.0 - ((q - (c0 + light * radius * 0.55)).length() / (radius * 0.25))).clamp(0.0, 1.0);
    // Painted texture: brush strokes (value noise stretched along the
    // light's diagonal) and ink cross-hatching in the deepest shadow.
    let along = q.dot(v(0.7, -0.7));
    let across = q.dot(v(0.7, 0.7));
    let stroke = value_noise(v(along * 0.035, across * 0.33)) * 0.7 + value_noise(v(along * 0.09, across * 0.9)) * 0.3;
    let s3 = mul(s2, 0.9 + stroke * 0.2);
    let hatch = if t > 0.45 {
        let k = ((t - 0.45) / 0.55).clamp(0.0, 1.0);
        let l1 = (1.0 - (across.rem_euclid(5.0) - 2.5).abs() / 0.6).clamp(0.0, 1.0);
        let l2 = if t > 0.75 { (1.0 - (along.rem_euclid(5.0) - 2.5).abs() / 0.6).clamp(0.0, 1.0) } else { 0.0 };
        l1.max(l2) * k * 0.35
    } else {
        0.0
    };
    mix(mix(s3, INK, hatch), [1.0, 1.0, 1.0], spec * 0.5)
}

/// Smooth 2D value noise in 0..1 (hash lattice, smoothstep blend).
fn value_noise(p: Vec2) -> f32 {
    let hash = |x: i32, y: i32| {
        let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841);
        h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
        ((h ^ (h >> 15)) & 0xffff) as f32 / 65535.0
    };
    let (ix, iy) = (p.x.floor() as i32, p.y.floor() as i32);
    let (fx, fy) = (p.x - p.x.floor(), p.y - p.y.floor());
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash(ix, iy) + (hash(ix + 1, iy) - hash(ix, iy)) * ux;
    let b = hash(ix, iy + 1) + (hash(ix + 1, iy + 1) - hash(ix, iy + 1)) * ux;
    a + (b - a) * uy
}

/// Second beat of the Eva attack: an angled low body shot with the rifle
/// raised and firing, off the top right of the frame.
fn eva_attack(variant: u32) -> ColorImage {
    let mut c = Canvas::scaled(640, 400, 1.5);
    let unit00 = variant % 2 == 1;
    let (armor, accent, eye) = if unit00 {
        ([0.88, 0.9, 0.95], [0.98, 0.62, 0.15], [1.0, 0.5, 0.15])
    } else {
        ([0.46, 0.28, 0.68], [0.45, 0.9, 0.3], [1.0, 0.96, 0.5])
    };
    let trim = if unit00 { [0.2, 0.36, 0.8] } else { [0.3, 0.16, 0.46] };
    let rim = [0.8, 1.0, 1.0];
    let rdir = v(0.9, -0.3);
    let gun = [0.2, 0.2, 0.24];
    // Muzzle flash behind everything, at the top right.
    c.glow(&|p| sd_circle(p, v(626.0, 8.0), 20.0), [1.0, 0.85, 0.4], 0.9, 90.0);
    // Left (far) arm reaching up to support the rifle.
    c.painted(&|p| sd_seg(p, v(250.0, 210.0), v(300.0, 300.0), 26.0, 22.0).min(sd_seg(p, v(300.0, 300.0), v(455.0, 168.0), 20.0, 16.0)), &|p| painted_shade(mul(armor, 0.8), p, v(320.0, 250.0), 90.0), 5.0, rim, rdir, 10.0);
    // Torso, foreshortened from below.
    let torso = vec![v(230.0, 420.0), v(215.0, 260.0), v(285.0, 172.0), v(405.0, 160.0), v(458.0, 236.0), v(440.0, 420.0)];
    c.painted(&|p| sd_poly(p, &torso) - 3.0, &|p| painted_shade(armor, p, v(330.0, 290.0), 130.0), 7.0, rim, rdir, 22.0);
    for sx in [-1.0f32, 1.0] {
        c.flat(&|p| sd_seg(p, v(335.0 + sx * 40.0, 200.0), v(335.0 + sx * 22.0, 330.0), 4.0, 3.0), accent, 0.0);
    }
    c.flat(&|p| sd_seg(p, v(300.0, 250.0), v(372.0, 246.0), 0.8, 0.8), INK, 0.0);
    // Plating seams: chest plates, abdomen bands and rivets.
    let seam = mul(armor, 0.4);
    for (a, b) in [(v(236.0, 280.0), v(300.0, 250.0)), (v(372.0, 246.0), v(452.0, 262.0)), (v(240.0, 340.0), v(436.0, 330.0)), (v(244.0, 370.0), v(434.0, 362.0)), (v(246.0, 400.0), v(432.0, 394.0)), (v(336.0, 250.0), v(336.0, 420.0)), (v(290.0, 180.0), v(312.0, 248.0)), (v(400.0, 168.0), v(380.0, 246.0))] {
        ink(&mut c, a, b, 0.7, seam);
    }
    for (x, y) in [(252.0f32, 300.0f32), (420.0, 300.0), (258.0, 352.0), (414.0, 346.0), (300.0, 200.0), (390.0, 190.0)] {
        c.flat(&move |p| sd_circle(p, v(x, y), 2.4), mul(armor, 1.25), 0.8);
    }
    c.painted(&|p| sd_circle(p, v(336.0, 228.0), 16.0), &|p| painted_shade([0.85, 0.15, 0.12], p, v(336.0, 228.0), 16.0), 3.0, rim, rdir, 4.0);
    // Neck and head (small, high: the low angle).
    c.painted(&|p| sd_seg(p, v(345.0, 170.0), v(350.0, 120.0), 16.0, 12.0), &|p| painted_shade(trim, p, v(348.0, 145.0), 30.0), 5.0, rim, rdir, 6.0);
    let hq = |p: Vec2| (p - v(352.0, 92.0)) / 0.85 + v(130.0, 100.0);
    let head = vec![v(119.0, 44.0), v(141.0, 44.0), v(152.0, 78.0), v(150.0, 112.0), v(141.0, 148.0), v(135.0, 172.0), v(125.0, 172.0), v(119.0, 148.0), v(110.0, 112.0), v(108.0, 78.0)];
    c.painted(&|p| (sd_poly(hq(p), &head) - 2.0) * 0.85, &|p| painted_shade(armor, hq(p), v(130.0, 100.0), 50.0), 5.0, rim, rdir, 10.0);
    let visor = vec![v(112.0, 78.0), v(148.0, 78.0), v(145.0, 100.0), v(115.0, 100.0)];
    c.flat(&|p| (sd_poly(hq(p), &visor) + 1.0) * 0.85, [0.04, 0.03, 0.06], 0.0);
    if unit00 {
        c.glow(&|p| sd_circle(hq(p), v(130.0, 89.0), 6.0) * 0.85, eye, 0.6, 14.0);
        c.flat(&|p| sd_circle(hq(p), v(130.0, 89.0), 6.0) * 0.85, eye, 0.0);
    } else {
        for sx in [-1.0f32, 1.0] {
            c.glow(&|p| sd_ellipse(hq(p), v(130.0 + sx * 9.0, 90.0), v(5.0, 3.0)) * 0.85, eye, 0.6, 12.0);
            c.flat(&|p| sd_ellipse(hq(p), v(130.0 + sx * 9.0, 90.0), v(5.0, 3.0)) * 0.85, eye, 0.0);
        }
        let horn = vec![v(124.0, 58.0), v(129.0, -10.0), v(132.5, -10.0), v(137.0, 58.0)];
        c.painted(&|p| sd_poly(hq(p), &horn) * 0.85, &|p| painted_shade(mul(armor, 1.1), hq(p), v(131.0, 20.0), 30.0), 4.0, rim, rdir, 5.0);
    }
    // Shoulder pylons.
    for (x, y, a) in [(212.0f32, 196.0f32, 0.35f32), (452.0, 168.0, -0.25)] {
        let (sn, cs) = a.sin_cos();
        let local = move |p: Vec2| { let d = p - v(x, y); v(d.x * cs + d.y * sn, -d.x * sn + d.y * cs) };
        let py = move |p: Vec2| { let q = local(p); sd_poly(q, &[v(-48.0, -10.0), v(48.0, -10.0), v(42.0, 110.0), v(-42.0, 110.0)]).min(sd_ellipse(q, v(0.0, -8.0), v(48.0, 26.0))) };
        c.painted(&py, &|p| painted_shade(armor, p, v(x, y + 40.0), 70.0), 6.0, rim, rdir, 14.0);
        c.flat(&move |p| { let q = local(p); sd_poly(q, &[v(-46.0, 22.0), v(46.0, 22.0), v(45.0, 36.0), v(-45.0, 36.0)]) }, if unit00 { trim } else { accent }, 2.0);
        // Pylon seams, vents and bolts.
        let wp = move |q: Vec2| { let r = v(q.x * cs - q.y * sn, q.x * sn + q.y * cs); r + v(x, y) };
        for (a, b) in [(v(-44.0, 60.0), v(44.0, 60.0)), (v(0.0, 36.0), v(0.0, 108.0)), (v(-40.0, -20.0), v(36.0, -28.0))] {
            ink(&mut c, wp(a), wp(b), 0.7, mul(armor, 0.4));
        }
        for k in 0..3 {
            let yy = 72.0 + k as f32 * 10.0;
            ink(&mut c, wp(v(-34.0, yy)), wp(v(-8.0, yy)), 1.6, [0.06, 0.05, 0.08]);
        }
        for q in [v(26.0, 72.0), v(26.0, 96.0), v(-30.0, 48.0), v(30.0, 48.0)] {
            let pp = wp(q);
            c.flat(&move |p| sd_circle(p, pp, 2.6), mul(armor, 1.25), 0.8);
        }
    }
    // Right (near) arm raised, and the rifle along it off the frame.
    c.painted(&|p| sd_seg(p, v(470.0, 190.0), v(530.0, 128.0), 30.0, 25.0).min(sd_seg(p, v(530.0, 128.0), v(560.0, 70.0), 24.0, 20.0)), &|p| painted_shade(armor, p, v(515.0, 130.0), 70.0), 6.0, rim, rdir, 12.0);
    c.painted(&|p| sd_seg(p, v(440.0, 190.0), v(660.0, -20.0), 13.0, 10.0), &|p| painted_shade(gun, p, v(540.0, 90.0), 80.0), 5.0, [1.0, 0.8, 0.5], v(0.7, -0.7), 6.0);
    let body = vec![v(470.0, 150.0), v(560.0, 66.0), v(590.0, 96.0), v(500.0, 180.0)];
    c.painted(&|p| sd_poly(p, &body), &|p| painted_shade(gun, p, v(530.0, 120.0), 50.0), 5.0, [1.0, 0.8, 0.5], v(0.7, -0.7), 6.0);
    c.flat(&|p| sd_seg(p, v(505.0, 150.0), v(520.0, 190.0), 9.0, 8.0), mul(gun, 0.8), 3.0);
    c.flat(&|p| sd_seg(p, v(480.0, 156.0), v(570.0, 74.0), 1.5, 1.5), accent, 0.0);
    // Rifle linework: barrel rail, cooling slots, scope, magazine, muzzle brake.
    let gl = mul(gun, 2.4);
    let dir = (v(660.0, -20.0) - v(440.0, 190.0)).normalize();
    let n = dir.perp();
    let along = |t: f32, o: f32| v(440.0, 190.0) + dir * t + n * o;
    ink(&mut c, along(150.0, -6.0), along(300.0, -6.0), 0.8, gl);
    ink(&mut c, along(150.0, 5.0), along(300.0, 5.0), 0.6, mul(gun, 0.4));
    for k in 0..6 {
        let t = 170.0 + k as f32 * 16.0;
        ink(&mut c, along(t, -7.0), along(t, 7.0), 1.4, [0.05, 0.05, 0.06]);
    }
    c.painted(&|p| sd_seg(p, along(70.0, -26.0), along(130.0, -26.0), 7.0, 7.0), &|p| painted_shade(gun, p, along(100.0, -26.0), 30.0), 3.0, [1.0, 0.8, 0.5], v(0.7, -0.7), 3.0);
    c.flat(&|p| sd_circle(p, along(130.0, -26.0), 5.0), [0.5, 0.8, 1.0], 1.5);
    let m0 = along(60.0, 14.0);
    let mag = vec![m0, m0 + dir * 26.0, m0 + dir * 30.0 + n * 40.0, m0 + dir * 6.0 + n * 44.0];
    c.painted(&|p| sd_poly(p, &mag), &|p| painted_shade(gun, p, m0, 30.0), 3.0, [1.0, 0.8, 0.5], v(0.7, -0.7), 3.0);
    ink(&mut c, m0 + n * 14.0 + dir * 3.0, m0 + n * 14.0 + dir * 27.0, 0.6, gl);
    ink(&mut c, m0 + n * 28.0 + dir * 4.0, m0 + n * 28.0 + dir * 28.0, 0.6, gl);
    for k in 0..3 {
        let t = 304.0 - k as f32 * 7.0;
        ink(&mut c, along(t, -12.0), along(t, 12.0), 1.2, INK);
    }
    for (a, b) in [(v(478.0, 152.0), v(566.0, 70.0)), (v(500.0, 176.0), v(588.0, 94.0))] {
        ink(&mut c, a, b, 0.6, gl);
    }
    c.image()
}

/// Ink line helper for the full-frame illustrations (design px).
fn ink(c: &mut Canvas, a: Vec2, b: Vec2, w: f32, col: Rgb) {
    c.flat(&|p| sd_seg(p, a, b, w, w * 0.8), col, 0.0);
}

/// Smooth minimum of two distances: organic blends instead of hard unions.
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// A tapered capsule chain through 'pts' (radius 'r0' at the start to 'r1' at
/// the end): ribs, horns, whips, tentacles.
fn sd_chain(p: Vec2, pts: &[Vec2], r0: f32, r1: f32) -> f32 {
    let n = (pts.len() - 1) as f32;
    let mut d = f32::MAX;
    for i in 0..pts.len() - 1 {
        let (ra, rb) = (r0 + (r1 - r0) * i as f32 / n, r0 + (r1 - r0) * (i + 1) as f32 / n);
        d = d.min(sd_seg(p, pts[i], pts[i + 1], ra, rb));
    }
    d
}

/// Points along an elliptical arc (angles in radians, 0 = +x, y down).
fn arc(c: Vec2, rx: f32, ry: f32, a0: f32, a1: f32, n: usize) -> Vec<Vec2> {
    (0..=n).map(|i| {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        v(c.x + a.cos() * rx, c.y + a.sin() * ry)
    }).collect()
}

/// Branching crack web (Sachiel's shoulder plates): jittered radial cracks
/// from 'o', joined by two broken rings.
fn cracks(c: &mut Canvas, o: Vec2, r: f32, col: Rgb, seed: f32) {
    let n = 8usize;
    let ang = |k: usize| seed + k as f32 * std::f32::consts::TAU / n as f32 + (seed * 3.0 + k as f32 * 1.7).sin() * 0.22;
    for k in 0..n {
        let len = r * (0.65 + 0.35 * (k as f32 * 2.3 + seed).sin().abs());
        let (mut p, mut a) = (o, ang(k));
        for s in 0..4 {
            let np = p + v(a.cos(), a.sin()) * (len / 4.0);
            ink(c, p, np, 0.9 - s as f32 * 0.14, col);
            p = np;
            a += (k as f32 * 1.3 + s as f32 * 2.1 + seed).sin() * 0.3;
        }
    }
    for (f, skip) in [(0.34f32, 3usize), (0.62, 5)] {
        for k in 0..n {
            if k % skip == 2 {
                continue;
            }
            let (a0, a1) = (ang(k), ang((k + 1) % n));
            ink(c, o + v(a0.cos(), a0.sin()) * r * f, o + v(a1.cos(), a1.sin()) * r * f * 1.05, 0.7, col);
        }
    }
}

/// A bone spur: a tapered cone from 'base' to 'tip', cel-shaded.
fn spur(c: &mut Canvas, base: Vec2, tip: Vec2, w: f32, bone: Rgb) {
    let n = (tip - base).normalize_or_zero().perp();
    let tri = [base + n * w, tip, base - n * w];
    c.shape(&|p| sd_poly(p, &tri), &|p| cel(p, base, v(0.7, 0.7), bone, mul(bone, 0.68)), 3.0);
}

/// Mass (Sachiel style) full-frame close-up, after Asari's design sheet: a
/// hunched slate-grey torso with curved bone ribs and spurs, big pale
/// shoulder plates with a dark beam hole and a web of cracks, the bird-skull
/// mask set in the chest, and a glossy red core gripped by bone talons.
fn mass_closeup() -> ColorImage {
    let mut c = Canvas::scaled(640, 400, 1.5);
    let body = [0.40, 0.42, 0.50];
    let bone = [0.95, 0.92, 0.82];
    let bone_d = mul(bone, 0.78);
    let seam = mul(bone, 0.36);
    let rim = [0.6, 0.8, 1.0];
    let rdir = v(-0.7, -0.6);
    let pshade = |base: Rgb, c0: Vec2, r: f32| move |p: Vec2| painted_shade(base, p, c0, r);
    // Hunched body: smooth blend of the back hump, shoulders and chest.
    let torso = |p: Vec2| {
        let hump = sd_ellipse(p, v(350.0, 215.0), v(190.0, 120.0));
        let ls = sd_ellipse(p, v(110.0, 255.0), v(120.0, 80.0));
        let rs = sd_ellipse(p, v(580.0, 240.0), v(110.0, 90.0));
        let chest = sd_ellipse(p, v(340.0, 400.0), v(330.0, 150.0));
        smin(smin(hump, ls, 40.0), smin(rs, chest, 40.0), 40.0)
    };
    c.painted(&torso, &pshade(body, v(330.0, 280.0), 230.0), 7.0, rim, rdir, 18.0);
    // Sinew folds and a pale belly plate so the torso reads as a form.
    for pts in [arc(v(110.0, 255.0), 90.0, 52.0, 3.5, 5.6, 8), arc(v(580.0, 240.0), 80.0, 62.0, 3.6, 5.5, 8), arc(v(350.0, 215.0), 150.0, 90.0, 3.4, 4.0, 6), arc(v(350.0, 215.0), 150.0, 90.0, 5.2, 5.9, 6), arc(v(300.0, 330.0), 120.0, 60.0, 3.3, 4.6, 6)] {
        for w in pts.windows(2) {
            ink(&mut c, w[0], w[1], 1.0, mul(body, 0.4));
        }
    }
    // Spurs along the back and shoulders.
    for (b, t, w) in [(v(250.0, 128.0), v(228.0, 54.0), 13.0f32), (v(468.0, 120.0), v(496.0, 50.0), 13.0), (v(190.0, 150.0), v(150.0, 92.0), 10.0), (v(520.0, 150.0), v(560.0, 96.0), 10.0)] {
        spur(&mut c, b, t, w, bone);
    }
    // Ribs: curved bone bars wrapping the right chest, thinner toward the back.
    for k in 0..5 {
        let y = 255.0 + k as f32 * 30.0;
        let pts = arc(v(430.0 + k as f32 * 8.0, y + 30.0), 190.0 - k as f32 * 6.0, 52.0, -2.6, -0.5, 10);
        let r0 = 10.0 - k as f32 * 0.8;
        c.painted(&|p| sd_chain(p, &pts, r0, r0 * 0.45), &pshade(bone_d, v(520.0, y), 70.0), 3.0, rim, rdir, 5.0);
        ink(&mut c, pts[2], pts[7], 0.6, seam);
    }
    // Shoulder plates: broad pale wedges with a dark beam hole and cracks.
    for (pts, r0, hole, seed) in [
        (vec![v(70.0, 300.0), v(22.0, 214.0), v(40.0, 124.0), v(104.0, 60.0), v(166.0, 30.0)], 58.0f32, v(58.0, 190.0), 0.6f32),
        (vec![v(590.0, 300.0), v(628.0, 214.0), v(606.0, 124.0), v(544.0, 64.0), v(486.0, 34.0)], 52.0f32, v(590.0, 176.0), 2.1f32),
    ] {
        c.painted(&|p| sd_chain(p, &pts, r0, 20.0), &pshade(bone, pts[1], 70.0), 6.0, rim, rdir, 10.0);
        cracks(&mut c, hole, 78.0, seam, seed);
        c.flat(&move |p| sd_circle(p, hole, 15.0), bone_d, 2.0);
        c.flat(&move |p| sd_circle(p, hole, 11.0), [0.03, 0.03, 0.05], 0.0);
    }
    // The skull mask, set in the chest: dome, brow shelf, narrowing beak.
    let (sn, cs) = (0.1f32).sin_cos();
    let mq = move |p: Vec2| { let d = p - v(372.0, 170.0); v(d.x * cs + d.y * sn, -d.x * sn + d.y * cs) };
    let mask = move |p: Vec2| {
        let q = mq(p);
        let dome = sd_ellipse(q, v(0.0, -34.0), v(92.0, 96.0));
        let beak = sd_chain(q, &[v(0.0, 20.0), v(2.0, 80.0), v(6.0, 136.0)], 60.0, 18.0);
        smin(dome, beak, 46.0)
    };
    // Dark recess behind the mask so it sits in the flesh.
    c.flat(&move |p| mask(p) - 11.0, mul(body, 0.3), 0.0);
    c.painted(&mask, &move |p| painted_shade(mul(bone, 1.04), mq(p), v(-20.0, -50.0), 130.0), 7.0, rim, rdir, 22.0);
    let mp = move |x: f32, y: f32| mq_inv(v(x, y), 372.0, 170.0, sn, cs);
    // Brow arches over the eyes, nasal slits and sutures down the middle.
    for sx in [-1.0f32, 1.0] {
        let pts = arc(v(sx * 44.0, -14.0), 34.0, 20.0, if sx < 0.0 { 3.4 } else { 4.6 }, if sx < 0.0 { 4.8 } else { 6.0 }, 7);
        for w in pts.windows(2) {
            ink(&mut c, mq_inv(w[0], 372.0, 170.0, sn, cs), mq_inv(w[1], 372.0, 170.0, sn, cs), 1.2, seam);
        }
    }
    for (a, b) in [(mp(0.0, -130.0), mp(0.0, -30.0)), (mp(0.0, -30.0), mp(3.0, 40.0)), (mp(-58.0, -60.0), mp(-40.0, 10.0)), (mp(60.0, -64.0), mp(46.0, 0.0)), (mp(-30.0, 60.0), mp(-14.0, 120.0)), (mp(32.0, 62.0), mp(16.0, 118.0))] {
        ink(&mut c, a, b, 0.8, seam);
    }
    // Eyes: small and deep, ringed in shadow, with burning pins.
    for (sx, k) in [(-1.0f32, 0.8f32), (1.0, 1.0)] {
        let e = mp(sx * 42.0, -4.0);
        c.flat(&move |p| sd_ellipse(p, e, v(21.0, 15.0) * k), mul(bone, 0.5), 0.0);
        c.flat(&move |p| sd_ellipse(p, e, v(16.0, 11.0) * k), [0.02, 0.02, 0.03], 0.0);
        c.glow(&move |p| sd_circle(p, e + v(1.0, 2.0), 3.5 * k), [1.0, 0.75, 0.3], 0.9, 20.0);
        c.flat(&move |p| sd_circle(p, e + v(1.0, 2.0), 3.0 * k), [1.0, 0.85, 0.5], 0.0);
    }
    for sx in [-1.0f32, 1.0] {
        let a = mp(sx * 9.0, 48.0);
        ink(&mut c, a, a + v(sx * 1.5, 12.0), 2.0, [0.05, 0.03, 0.04]);
    }
    for i in 0..9 {
        let x = -30.0 + i as f32 * 7.5;
        let a = mp(x, 96.0 - (x.abs() * 0.05));
        ink(&mut c, a, a + v(0.0, 8.0), 1.4, mul(bone, 1.1));
        ink(&mut c, a, a + v(0.0, 8.0), 0.4, seam);
    }
    ink(&mut c, mp(-34.0, 95.0), mp(34.0, 95.0), 0.8, [0.05, 0.03, 0.04]);
    // The core: a glossy red sphere gripped by curved bone talons.
    // Set high enough that the core and its talons clear the title strip
    // (the strip hides roughly the bottom quarter of this image).
    let cc = v(190.0, 218.0);
    c.glow(&move |p| sd_circle(p, cc, 46.0), [1.0, 0.2, 0.15], 0.6, 40.0);
    c.shape(&move |p| sd_circle(p, cc, 46.0), &move |p| {
        let k = ((p - (cc + v(-18.0, -20.0))).length() / 68.0).clamp(0.0, 1.0);
        mix([1.0, 0.55, 0.5], [0.4, 0.0, 0.04], k)
    }, 5.0);
    c.flat(&move |p| sd_ellipse(p, cc + v(-18.0, -21.0), v(15.0, 8.0)), [1.0, 0.95, 0.93], 0.0);
    for k in 0..5 {
        let a = -3.6 + k as f32 * 0.8;
        let at = |r: f32, da: f32| cc + v((a + da).cos() * r, (a + da).sin() * r);
        let pts = vec![at(110.0, -0.1), at(86.0, 0.18), at(60.0, 0.42), at(38.0, 0.52)];
        c.painted(&|p| sd_chain(p, &pts, 15.0, 2.5), &pshade(bone, cc, 110.0), 4.0, rim, rdir, 6.0);
        ink(&mut c, pts[0] + (pts[1] - pts[0]) * 0.4, pts[2], 0.7, seam);
    }
    c.image()
}

/// Rotate-and-place helper for the mask's local frame.
fn mq_inv(q: Vec2, ox: f32, oy: f32, sn: f32, cs: f32) -> Vec2 {
    v(q.x * cs - q.y * sn + ox, q.x * sn + q.y * cs + oy)
}

/// Splinter (Shamshel style) full-frame close-up, one of three frames,
/// after the series' Shamshel: a thin, flat maroon boomerang body with hard
/// edges and two-tone cel shading, a cream rib-spine and collar around a
/// small red core, and long thin glowing pink-violet whips (phase per frame).
fn splinter_closeup(frame: u32) -> ColorImage {
    let mut c = Canvas::scaled(640, 400, 1.2);
    let hide = [0.56, 0.09, 0.26];
    let hide_d = [0.30, 0.04, 0.17];
    let cream = [0.95, 0.89, 0.78];
    let vio = [1.0, 0.58, 0.98];
    let ph = frame as f32 * 2.1;
    // Whips first, behind the body: thin, glowing, out to the frame edges.
    for (i, (side, y0, up)) in [(-1.0f32, 290.0f32, 1.0f32), (1.0, 296.0, 1.0), (-1.0, 250.0, -1.0), (1.0, 244.0, -1.0)].into_iter().enumerate() {
        let thick = if i < 2 { 1.0 } else { 0.7 };
        let pts: Vec<Vec2> = (0..20).map(|k| {
            let t = k as f32 / 19.0;
            let wob = (t * 8.0 + ph * side + i as f32 * 1.3).sin() * 24.0 * t;
            v(320.0 + side * (80.0 + t * 330.0), y0 + up * (t * t * 150.0 + wob))
        }).collect();
        let g = pts.clone();
        c.glow(&move |p| sd_chain(p, &g, 4.5 * thick, 2.0), vio, 0.55, 14.0);
        let g = pts.clone();
        c.flat(&move |p| sd_chain(p, &g, 3.8 * thick, 1.3), vio, 0.0);
        c.flat(&move |p| sd_chain(p, &pts, 1.5 * thick, 0.5), [1.0, 0.95, 1.0], 0.0);
    }
    // Body: a flat boomerang, wings sweeping up and out from a thick centre.
    let lpts = [v(320.0, 238.0), v(230.0, 240.0), v(140.0, 208.0), v(78.0, 142.0), v(34.0, 62.0)];
    let rpts = [v(320.0, 238.0), v(410.0, 240.0), v(500.0, 206.0), v(564.0, 140.0), v(608.0, 54.0)];
    let wings = |p: Vec2| smin(sd_chain(p, &lpts, 60.0, 4.0), sd_chain(p, &rpts, 60.0, 4.0), 40.0);
    let body = move |p: Vec2| smin(wings(p), sd_ellipse(p, v(320.0, 240.0), v(92.0, 54.0)), 30.0);
    c.shape(&body, &|p| cel(p, v(320.0, 188.0), v(0.25, 1.0), hide, hide_d), 5.0);
    // Panel lines along the leading edges, and a lighter dorsal hump.
    for pts in [&lpts, &rpts] {
        for w in pts.windows(2) {
            ink(&mut c, w[0] + v(0.0, -16.0), w[1] + v(0.0, -14.0), 0.9, [0.9, 0.4, 0.62]);
            ink(&mut c, w[0] + v(0.0, 12.0), w[1] + v(0.0, 9.0), 0.8, mul(hide_d, 0.7));
        }
    }
    c.shape(&|p| sd_ellipse(p, v(320.0, 216.0), v(62.0, 32.0)), &|p| cel(p, v(320.0, 206.0), v(0.25, 1.0), mul(hide, 1.3), hide), 3.0);
    // Cream underside: rib-spine hanging below, a collar plate and the core.
    for i in 0..6 {
        let t = i as f32;
        let ctr = v(320.0, 314.0 + t * 17.0);
        let r = v(38.0 - t * 5.0, 9.0);
        c.shape(&move |p| sd_ellipse(p, ctr, r), &move |p| cel(p, ctr, v(0.2, 1.0), cream, mul(cream, 0.7)), 2.5);
    }
    c.shape(&|p| sd_ellipse(p, v(320.0, 276.0), v(66.0, 30.0)), &|p| cel(p, v(320.0, 268.0), v(0.25, 1.0), cream, mul(cream, 0.68)), 4.0);
    for k in -3i32..=3 {
        let x = 320.0 + k as f32 * 15.0;
        ink(&mut c, v(x, 258.0), v(x * 0.97 + 320.0 * 0.03, 296.0 - (k.abs() as f32) * 3.0), 0.6, mul(cream, 0.5));
    }
    let mc = v(320.0, 272.0);
    c.glow(&move |p| sd_circle(p, mc, 22.0), [1.0, 0.2, 0.2], 0.7, 28.0);
    c.shape(&move |p| sd_circle(p, mc, 19.0), &move |p| mix([1.0, 0.55, 0.5], [0.45, 0.0, 0.06], ((p - mc - v(-6.0, -6.0)).length() / 26.0).clamp(0.0, 1.0)), 3.0);
    c.flat(&move |p| sd_ellipse(p, mc + v(-6.0, -7.0), v(6.0, 3.5)), [1.0, 0.95, 0.93], 0.0);
    c.image()
}

/// Sachiel-style Angel (Mass), small bust for the title strip: slate torso,
/// pale shoulder plates with a dark hole and cracks, the bird-skull mask, a
/// glossy red core gripped by bone talons.
fn angel_mass() -> ColorImage {
    let (w, h) = (240usize, 260usize);
    let mut c = Canvas::new(w, h);
    let body = [0.40, 0.42, 0.50];
    let bone = [0.95, 0.92, 0.82];
    let seam = mul(bone, 0.36);
    let light = v(1.0, 0.4);
    // Long thin arms with bone elbows.
    for sx in [-1.0f32, 1.0] {
        let sh = v(120.0 + sx * 58.0, 104.0);
        let el = v(120.0 + sx * 100.0, 168.0);
        let ha = v(120.0 + sx * 84.0, 242.0);
        c.shape(&|p| sd_seg(p, sh, el, 13.0, 8.0).min(sd_seg(p, el, ha, 8.0, 4.0)), &|p| cel(p, el, light, body, mul(body, 0.6)), 2.5);
        spur(&mut c, el + v(sx * 2.0, -2.0), el + v(sx * 26.0, 12.0), 7.0, bone);
    }
    // Hunched torso: chest tapering into the hips.
    let torso = |p: Vec2| smin(sd_ellipse(p, v(120.0, 140.0), v(58.0, 62.0)), sd_ellipse(p, v(120.0, 214.0), v(32.0, 48.0)), 26.0);
    c.shape(&torso, &|p| cel(p, v(124.0, 150.0), light, body, mul(body, 0.6)), 3.0);
    for i in 0..4 {
        let y = 160.0 + i as f32 * 14.0;
        for sx in [-1.0f32, 1.0] {
            let pts = arc(v(120.0 + sx * 6.0, y + 14.0), 40.0, 14.0, if sx < 0.0 { 3.7 } else { -0.6 }, if sx < 0.0 { 5.0 } else { 0.6 }, 5);
            c.flat(&|p| sd_chain(p, &pts, 3.4, 1.8), bone, 1.2);
        }
    }
    // Shoulder plates with a beam hole and cracks.
    for (sx, seed) in [(-1.0f32, 0.6f32), (1.0, 2.1)] {
        let pts = vec![v(120.0 + sx * 40.0, 122.0), v(120.0 + sx * 70.0, 96.0), v(120.0 + sx * 78.0, 62.0), v(120.0 + sx * 58.0, 36.0)];
        c.shape(&|p| sd_chain(p, &pts, 28.0, 11.0), &|p| cel(p, pts[1], light, bone, mul(bone, 0.7)), 2.8);
        let hole = v(120.0 + sx * 70.0, 84.0);
        cracks(&mut c, hole, 34.0, seam, seed);
        c.flat(&move |p| sd_circle(p, hole, 6.0), [0.03, 0.03, 0.05], 1.4);
    }
    // Core with talons curling over it.
    let cc = v(120.0, 168.0);
    c.shape(&|p| sd_circle(p, cc, 20.0), &|p| mix([1.0, 0.5, 0.45], [0.5, 0.0, 0.05], ((p - cc - v(-8.0, -9.0)).length() / 28.0).clamp(0.0, 1.0)), 3.0);
    c.flat(&|p| sd_ellipse(p, cc + v(-8.0, -9.0), v(6.0, 3.5)), [1.0, 0.92, 0.9], 0.0);
    for k in 0..3 {
        let a = -2.5 + k as f32 * 1.1;
        let at = |r: f32, da: f32| cc + v((a + da).cos() * r, (a + da).sin() * r);
        let pts = vec![at(40.0, -0.1), at(30.0, 0.2), at(20.0, 0.5)];
        c.shape(&|p| sd_chain(p, &pts, 6.0, 1.5), &|p| cel(p, cc, light, bone, mul(bone, 0.7)), 2.0);
    }
    // Bird-skull mask: oval dome narrowing to a beak, deep sockets, pins.
    let mask = move |p: Vec2| smin(sd_ellipse(p, v(120.0, 56.0), v(30.0, 36.0)), sd_chain(p, &[v(120.0, 70.0), v(120.0, 98.0)], 20.0, 6.0), 18.0);
    c.shape(&mask, &|p| cel(p, v(126.0, 60.0), light, bone, mul(bone, 0.7)), 3.0);
    for sx in [-1.0f32, 1.0] {
        let e = v(120.0 + sx * 12.0, 52.0);
        c.flat(&move |p| sd_ellipse(p, e, v(7.5, 9.0)), [0.03, 0.03, 0.04], 0.0);
        c.flat(&move |p| sd_circle(p, e + v(0.0, 2.0), 2.0), [1.0, 0.8, 0.4], 0.0);
    }
    c.flat(&|p| sd_seg(p, v(120.0, 68.0), v(120.0, 94.0), 1.0, 0.5), seam, 0.0);
    c.image()
}

/// Shamshel-style Angel (Splinter), small bust for the title strip: a thin
/// maroon boomerang with a cream collar, rib-spine and red core, and two
/// glowing pink-violet whips.
fn angel_splinter() -> ColorImage {
    let (w, h) = (240usize, 260usize);
    let mut c = Canvas::new(w, h);
    let hide = [0.56, 0.09, 0.26];
    let hide_d = [0.30, 0.04, 0.17];
    let cream = [0.95, 0.89, 0.78];
    let vio = [1.0, 0.58, 0.98];
    let dir = v(0.25, 1.0);
    // Whips sweeping down and out behind the body.
    for sx in [-1.0f32, 1.0] {
        let pts: Vec<Vec2> = (0..14).map(|i| {
            let t = i as f32 / 13.0;
            v(120.0 + sx * (24.0 + t * 100.0), 134.0 + t * t * 110.0 + (t * 7.0).sin() * 8.0 * sx)
        }).collect();
        let g = pts.clone();
        c.glow(&move |p| sd_chain(p, &g, 4.0, 1.8), vio, 0.7, 12.0);
        let g = pts.clone();
        c.flat(&move |p| sd_chain(p, &g, 3.2, 1.2), vio, 0.0);
        c.flat(&move |p| sd_chain(p, &pts, 1.2, 0.5), [1.0, 0.95, 1.0], 0.0);
    }
    // Spine segments hanging below the collar.
    for i in 0..5 {
        let t = i as f32;
        let ctr = v(120.0, 168.0 + t * 15.0);
        let r = v(22.0 - t * 3.5, 7.0);
        c.shape(&move |p| sd_ellipse(p, ctr, r), &move |p| cel(p, ctr, dir, cream, mul(cream, 0.7)), 2.0);
    }
    // The boomerang body: wings sweeping up from a thick centre.
    let lpts = [v(120.0, 118.0), v(82.0, 120.0), v(44.0, 98.0), v(18.0, 56.0), v(8.0, 18.0)];
    let rpts = [v(120.0, 118.0), v(158.0, 120.0), v(196.0, 98.0), v(222.0, 56.0), v(232.0, 18.0)];
    let wings = |p: Vec2| smin(sd_chain(p, &lpts, 30.0, 3.0), sd_chain(p, &rpts, 30.0, 3.0), 20.0);
    let body = move |p: Vec2| smin(wings(p), sd_ellipse(p, v(120.0, 120.0), v(44.0, 26.0)), 16.0);
    c.shape(&body, &|p| cel(p, v(120.0, 96.0), dir, hide, hide_d), 3.0);
    c.shape(&|p| sd_ellipse(p, v(120.0, 106.0), v(30.0, 16.0)), &|p| cel(p, v(120.0, 100.0), dir, mul(hide, 1.3), hide), 2.0);
    c.shape(&|p| sd_ellipse(p, v(120.0, 138.0), v(34.0, 15.0)), &|p| cel(p, v(120.0, 134.0), dir, cream, mul(cream, 0.68)), 2.5);
    let mc = v(120.0, 136.0);
    c.glow(&move |p| sd_circle(p, mc, 11.0), [1.0, 0.2, 0.2], 0.6, 10.0);
    c.shape(&move |p| sd_circle(p, mc, 10.0), &move |p| mix([1.0, 0.55, 0.5], [0.45, 0.0, 0.06], ((p - mc - v(-3.0, -3.0)).length() / 14.0).clamp(0.0, 1.0)), 2.0);
    c.flat(&move |p| sd_ellipse(p, mc + v(-3.0, -4.0), v(3.0, 1.8)), [1.0, 0.95, 0.93], 0.0);
    c.image()
}

/// Strips per big illustration on the web bake.
const BAKE_STRIPS: usize = 10;

/// The baked textures (built once, from the first frame after mission load).
pub struct Art {
    pilots: HashMap<u32, TextureHandle>,
    evas: [TextureHandle; 2],
    /// The big full-frame illustrations, by name. Native: baked on a
    /// background thread and uploaded as they arrive. Web (no threads):
    /// baked one per frame from the first battle frame.
    big: HashMap<String, TextureHandle>,
    pending: Vec<(String, fn(u32) -> ColorImage, u32)>,
    /// The web job in progress: its strips so far.
    strips: Vec<ColorImage>,
    #[cfg(not(target_arch = "wasm32"))]
    baked: Option<std::sync::mpsc::Receiver<(String, ColorImage)>>,
    left: usize,
    mass: TextureHandle,
    splinter: TextureHandle,
}

impl Art {
    pub fn bake(ctx: &egui::Context, pilot_ids: impl Iterator<Item = u32>) -> Self {
        let opt = TextureOptions::LINEAR;
        let pilots = pilot_ids.map(|id| (id, ctx.load_texture(format!("cutin-pilot-{id}"), pilot(id), opt))).collect();
        let pending: Vec<(String, fn(u32) -> ColorImage, u32)> = vec![
                ("close-0".into(), eva_closeup, 0),
                ("close-1".into(), eva_closeup, 1),
                ("attack-0".into(), eva_attack, 0),
                ("attack-1".into(), eva_attack, 1),
                ("mass-close".into(), |_| mass_closeup(), 0),
                ("splinter-close-0".into(), splinter_closeup, 0),
                ("splinter-close-1".into(), splinter_closeup, 1),
                ("splinter-close-2".into(), splinter_closeup, 2),
        ];
        let left = pending.len();
        #[cfg(not(target_arch = "wasm32"))]
        let (pending, baked) = {
            let (tx, rx) = std::sync::mpsc::channel();
            let jobs = pending;
            let spawned = std::thread::Builder::new().name("art-bake".into()).spawn(move || {
                for (name, f, arg) in jobs.into_iter().rev() {
                    if tx.send((name, f(arg))).is_err() {
                        break;
                    }
                }
            });
            (Vec::new(), spawned.ok().map(|_| rx))
        };
        // No thread: the full-frame beats fall back to the band cut-in.
        #[cfg(not(target_arch = "wasm32"))]
        let left = if baked.is_some() { left } else { 0 };
        Self {
            pilots,
            evas: [ctx.load_texture("cutin-eva-0", eva(0), opt), ctx.load_texture("cutin-eva-1", eva(1), opt)],
            big: HashMap::new(),
            pending,
            strips: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            baked,
            left,
            mass: ctx.load_texture("cutin-mass", angel_mass(), opt),
            splinter: ctx.load_texture("cutin-splinter", angel_splinter(), opt),
        }
    }

    pub fn pilot(&self, id: u32) -> Option<&TextureHandle> {
        self.pilots.get(&id)
    }

    /// Upload illustrations the bake thread finished (native), or bake one
    /// pending illustration (web). Call once per frame.
    pub fn step(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(rx) = &self.baked {
            while let Ok((name, img)) = rx.try_recv() {
                let tex = ctx.load_texture(format!("cutin-{name}"), img, TextureOptions::LINEAR);
                self.big.insert(name, tex);
                self.left = self.left.saturating_sub(1);
            }
        }
        // Web: one strip of the current illustration per frame, so no frame
        // pays for more than 1/BAKE_STRIPS of it.
        if let Some((name, f, arg)) = self.pending.last().cloned() {
            let i = self.strips.len();
            STRIP.with(|s| s.set((i, BAKE_STRIPS)));
            let part = f(arg);
            STRIP.with(|s| s.set((0, 1)));
            self.strips.push(part);
            if self.strips.len() == BAKE_STRIPS {
                let w = self.strips[0].size[0];
                let h = self.strips.iter().map(|p| p.size[1]).sum();
                let pixels = self.strips.drain(..).flat_map(|p| p.pixels).collect();
                let img = ColorImage { size: [w, h], source_size: egui::Vec2::new(w as f32, h as f32), pixels };
                let tex = ctx.load_texture(format!("cutin-{name}"), img, TextureOptions::LINEAR);
                self.big.insert(name, tex);
                self.pending.pop();
                self.left = self.left.saturating_sub(1);
            }
        }
    }

    /// Full-frame close-up of the Eva for the attack beat, once baked.
    pub fn closeup(&self, mech_id: u32) -> Option<&TextureHandle> {
        self.big.get(&format!("close-{}", mech_id % 2))
    }

    /// Second beat: the Eva's raised-rifle body shot, once baked.
    pub fn attack(&self, mech_id: u32) -> Option<&TextureHandle> {
        self.big.get(&format!("attack-{}", mech_id % 2))
    }

    /// Full-frame Angel close-up at cut-in time 't' (Splinter's whips cycle
    /// through their baked frames), once baked.
    pub fn angel_closeup(&self, kind: AlienKind, t: f32) -> Option<&TextureHandle> {
        match kind {
            AlienKind::Mass => self.big.get("mass-close"),
            AlienKind::Splinter => self.big.get(&format!("splinter-close-{}", ((t * 14.0) as usize) % 3)),
        }
    }

    /// Every full-frame illustration is baked.
    pub fn ready(&self) -> bool {
        self.left == 0
    }

    pub fn eva(&self, mech_id: u32) -> &TextureHandle {
        &self.evas[(mech_id % 2) as usize]
    }

    pub fn angel(&self, kind: AlienKind) -> &TextureHandle {
        match kind {
            AlienKind::Mass => &self.mass,
            AlienKind::Splinter => &self.splinter,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every illustration bakes, has an opaque subject and a clear border.
    /// GEOFRONT_ART_DUMP=<dir> also writes them as PAM files for review.
    #[test]
    #[ignore]
    fn illustration_bake_times() {
        let jobs: [(&str, fn(u32) -> ColorImage, u32); 8] = [("close0", eva_closeup, 0), ("close1", eva_closeup, 1), ("attack0", eva_attack, 0), ("attack1", eva_attack, 1), ("mass", |_| mass_closeup(), 0), ("spl0", splinter_closeup, 0), ("spl1", splinter_closeup, 1), ("spl2", splinter_closeup, 2)];
        let all = std::time::Instant::now();
        for (name, f, a) in jobs {
            let t = std::time::Instant::now();
            let _ = f(a);
            eprintln!("bake {name}: {:.0} ms", t.elapsed().as_secs_f32() * 1000.0);
        }
        eprintln!("bake total: {:.0} ms", all.elapsed().as_secs_f32() * 1000.0);
    }

    #[test]
    fn strips_match_whole() {
        let whole = mass_closeup();
        let mut pixels = Vec::new();
        let mut worst = 0.0f32;
        for i in 0..BAKE_STRIPS {
            STRIP.with(|s| s.set((i, BAKE_STRIPS)));
            let t = std::time::Instant::now();
            let part = mass_closeup();
            worst = worst.max(t.elapsed().as_secs_f32() * 1000.0);
            pixels.extend(part.pixels);
        }
        STRIP.with(|s| s.set((0, 1)));
        eprintln!("mass worst strip: {worst:.0} ms");
        assert_eq!(pixels, whole.pixels);
    }

    #[test]
    fn illustrations_bake() {
        let imgs = [("pilot0", pilot(0)), ("pilot1", pilot(1)), ("eva0", eva(0)), ("eva1", eva(1)), ("close0", eva_closeup(0)), ("close1", eva_closeup(1)), ("attack0", eva_attack(0)), ("attack1", eva_attack(1)), ("mass_close", mass_closeup()), ("splinter_close0", splinter_closeup(0)), ("splinter_close1", splinter_closeup(1)), ("mass", angel_mass()), ("splinter", angel_splinter())];
        for (name, img) in &imgs {
            let n = img.pixels.len();
            let solid = img.pixels.iter().filter(|p| p.a() > 200).count();
            assert!(solid > n / 6, "{name}: {solid}/{n}");
            assert!(img.pixels[0].a() == 0, "{name}: corner should be clear");
            if let Ok(dir) = std::env::var("GEOFRONT_ART_DUMP") {
                let [w, h] = img.size;
                let mut out = format!("P7
WIDTH {w}
HEIGHT {h}
DEPTH 4
MAXVAL 255
TUPLTYPE RGB_ALPHA
ENDHDR
").into_bytes();
                for p in &img.pixels {
                    out.extend_from_slice(&p.to_srgba_unmultiplied());
                }
                std::fs::write(format!("{dir}/{name}.pam"), out).unwrap();
            }
        }
    }
}
