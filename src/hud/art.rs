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

struct Canvas {
    w: usize,
    h: usize,
    /// Supersampling: shapes are given in design pixels, the canvas is
    /// 'ss' times larger.
    ss: f32,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, ss: 1.0, px: vec![[0.0; 4]; w * h] }
    }

    /// A canvas 'ss' times the design size 'w' x 'h'.
    fn scaled(w: usize, h: usize, ss: f32) -> Self {
        let (w, h) = ((w as f32 * ss) as usize, (h as f32 * ss) as usize);
        Self { w, h, ss, px: vec![[0.0; 4]; w * h] }
    }

    fn blend(&mut self, x: usize, y: usize, c: Rgb, a: f32) {
        if a <= 0.0 {
            return;
        }
        let d = &mut self.px[y * self.w + x];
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
        for y in (0..self.h + step).step_by(step) {
            for x in (0..self.w + step).step_by(step) {
                if sdf(v(x as f32, y as f32) / self.ss) * self.ss < (ow + 4.0) * self.ss {
                    x0 = x0.min(x.saturating_sub(step));
                    y0 = y0.min(y.saturating_sub(step));
                    x1 = x1.max(x + step);
                    y1 = y1.max(y + step);
                }
            }
        }
        for y in y0..y1.min(self.h) {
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
        for y in (0..self.h + step).step_by(step) {
            for x in (0..self.w + step).step_by(step) {
                if sdf(v(x as f32, y as f32) / self.ss) < soft + 4.0 {
                    x0 = x0.min(x.saturating_sub(step));
                    y0 = y0.min(y.saturating_sub(step));
                    x1 = x1.max(x + step);
                    y1 = y1.max(y + step);
                }
            }
        }
        for y in y0..y1.min(self.h) {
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
        let mut bytes = Vec::with_capacity(self.w * self.h * 4);
        for p in &self.px {
            for k in 0..3 {
                bytes.push((p[k].clamp(0.0, 1.0) * 255.0) as u8);
            }
            bytes.push((p[3].clamp(0.0, 1.0) * 255.0) as u8);
        }
        ColorImage::from_rgba_unmultiplied([self.w, self.h], &bytes)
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

/// Full-frame Eva close-up for the attack beat: the head tilted at a
/// dramatic angle with the horn running off the top, a shoulder pylon in
/// the lower left, painted with gradients, cel shadow layers, a cyan-white
/// rim light, specular streaks, a heavy outer contour and thin inner lines.
fn eva_closeup(variant: u32) -> ColorImage {
    // Designed at 640x400, baked at 1.5x (960x600) for the full frame.
    let mut c = Canvas::scaled(640, 400, 1.5);
    let unit00 = variant % 2 == 1;
    let (armor, accent, eye) = if unit00 {
        ([0.88, 0.9, 0.95], [0.98, 0.62, 0.15], [1.0, 0.5, 0.15])
    } else {
        ([0.46, 0.28, 0.68], [0.45, 0.9, 0.3], [1.0, 0.96, 0.5])
    };
    let trim = if unit00 { [0.2, 0.36, 0.8] } else { [0.3, 0.16, 0.46] };
    let rim = [0.8, 1.0, 1.0];
    // Design space = the 260x230 bust; scale 3.1, tilted, head right of centre.
    let k = 3.1f32;
    let ang = -0.3f32;
    let (sn, cs) = ang.sin_cos();
    let o = v(400.0, 235.0);
    let d0 = v(130.0, 100.0);
    let to = move |p: Vec2| {
        let q = (p - o) / k;
        v(q.x * cs + q.y * sn, -q.x * sn + q.y * cs) + d0
    };
    let light = v(-0.7, -0.7); // key light from the upper left
    let rdir = v(0.8, 0.3); // rim from the right
    let shade = |base: Rgb, p: Vec2, c0: Vec2| {
        // Gradient + two cel shadow layers + a soft specular spot.
        let q = to(p);
        let t = ((q - c0).dot(-light.normalize()) / 40.0).clamp(-1.0, 1.0);
        let grad = mix(mul(base, 1.18), mul(base, 0.72), t * 0.5 + 0.5);
        let s1 = if t > 0.15 { mul(grad, 0.78) } else { grad };
        let s2 = if t > 0.6 { mul(s1, 0.8) } else { s1 };
        let spec = (1.0 - ((q - (c0 + light * 22.0)).length() / 9.0)).clamp(0.0, 1.0);
        mix(s2, [1.0, 1.0, 1.0], spec * 0.55)
    };
    // Backdrop is left clear: the cut-in draws speed lines behind.
    // Shoulder pylon (lower left, big).
    let px = 130.0 - 84.0;
    let pyl = move |q: Vec2| sd_poly(q, &[v(px - 38.0, 150.0), v(px + 38.0, 150.0), v(px + 34.0, 260.0), v(px - 34.0, 260.0)]).min(sd_ellipse(q, v(px, 152.0), v(38.0, 22.0)));
    c.painted(&|p| pyl(to(p)) * k, &|p| shade(armor, p, v(px, 180.0)), 6.0, rim, rdir, 10.0);
    let band = vec![v(px - 36.0, 176.0), v(px + 36.0, 176.0), v(px + 35.0, 190.0), v(px - 35.0, 190.0)];
    c.flat(&|p| sd_poly(to(p), &band) * k, if unit00 { trim } else { accent }, 2.0);
    // Neck.
    c.painted(&|p| sd_seg(to(p), v(130.0, 150.0), v(130.0, 260.0), 15.0, 24.0) * k, &|p| shade(trim, p, v(130.0, 190.0)), 6.0, rim, rdir, 8.0);
    for i in 0..4 {
        let y = 172.0 + i as f32 * 16.0;
        c.flat(&|p| sd_seg(to(p), v(116.0, y), v(144.0, y), 0.6, 0.6) * k, mul(trim, 0.35), 0.0);
    }
    // Fins.
    for sx in [-1.0f32, 1.0] {
        let fin = vec![v(130.0 + sx * 20.0, 60.0), v(130.0 + sx * 50.0, 34.0), v(130.0 + sx * 26.0, 94.0)];
        c.painted(&|p| sd_poly(to(p), &fin) * k, &|p| shade(mul(armor, 0.85), p, v(130.0 + sx * 30.0, 60.0)), 4.5, rim, rdir, 6.0);
    }
    // Head.
    let head = vec![v(119.0, 44.0), v(141.0, 44.0), v(152.0, 78.0), v(150.0, 112.0), v(141.0, 148.0), v(135.0, 172.0), v(125.0, 172.0), v(119.0, 148.0), v(110.0, 112.0), v(108.0, 78.0)];
    c.painted(&|p| (sd_poly(to(p), &head) - 2.0) * k, &|p| shade(armor, p, v(130.0, 100.0)), 7.0, rim, rdir, 28.0);
    // Cel shadow layer under the cheekbone and a specular streak down the
    // lit edge of the face.
    let cheek = vec![v(110.0, 112.0), v(150.0, 112.0), v(141.0, 148.0), v(135.0, 172.0), v(125.0, 172.0), v(119.0, 148.0)];
    c.glow(&|p| (sd_poly(to(p), &cheek) + 3.0) * k, mul(armor, 0.45), 0.45, 3.0);
    c.glow(&|p| sd_seg(to(p), v(113.0, 76.0), v(121.0, 146.0), 1.2, 0.4) * k, [1.0, 1.0, 1.0], 0.5, 8.0);
    c.glow(&|p| sd_seg(to(p), v(121.0, 48.0), v(110.0, 76.0), 1.0, 0.6) * k, [1.0, 1.0, 1.0], 0.45, 6.0);
    // Hard rim band inside the lit right edge of the face, plus its glow.
    let hd = { let head = head.clone(); move |q: Vec2| sd_poly(q, &head) - 2.0 };
    let band = { let hd = hd.clone(); move |q: Vec2| hd(q).max(-(hd(q) + 3.2)).max(127.0 - q.x + (q.y - 100.0) * 0.12) };
    { let b2 = band.clone(); c.glow(&move |p| b2(to(p)) * k, rim, 0.4, 16.0); }
    c.flat(&|p| band(to(p)) * k, rim, 0.0);
    // Panel detail: forehead V, cheek plates, jaw vents, bolts.
    for sx in [-1.0f32, 1.0] {
        c.flat(&|p| sd_seg(to(p), v(130.0, 70.0), v(130.0 + sx * 13.0, 50.0), 0.45, 0.45) * k, mul(armor, 0.4), 0.0);
        let plate = [v(130.0 + sx * 19.0, 104.0), v(130.0 + sx * 21.0, 122.0), v(130.0 + sx * 12.0, 134.0)];
        for i in 0..2 {
            c.flat(&|p| sd_seg(to(p), plate[i], plate[i + 1], 0.4, 0.4) * k, INK, 0.0);
        }
        c.flat(&|p| sd_circle(to(p), v(130.0 + sx * 15.0, 74.0), 1.3) * k, mul(armor, 1.35), 0.6);
        for j in 0..3 {
            let y = 146.0 + j as f32 * 5.0;
            c.flat(&|p| sd_seg(to(p), v(130.0 + sx * 3.0, y), v(130.0 + sx * 7.0, y + 2.0), 0.6, 0.6) * k, [0.05, 0.03, 0.08], 0.0);
        }
    }
    // Interior panel lines (thin).
    c.flat(&|p| sd_seg(to(p), v(112.0, 110.0), v(148.0, 110.0), 0.45, 0.45) * k, INK, 0.0);
    for sx in [-1.0f32, 1.0] {
        c.flat(&|p| sd_seg(to(p), v(130.0 + sx * 17.0, 114.0), v(130.0 + sx * 6.0, 162.0), 2.2, 1.4) * k, accent, 0.0);
        c.flat(&|p| sd_seg(to(p), v(130.0 + sx * 21.0, 70.0), v(130.0 + sx * 12.0, 46.0), 0.4, 0.4) * k, INK, 0.0);
    }
    c.flat(&|p| sd_seg(to(p), v(122.0, 142.0), v(138.0, 142.0), 0.7, 0.7) * k, INK, 0.0);
    // Recessed visor with glowing eyes and bloom.
    let visor = vec![v(112.0, 78.0), v(148.0, 78.0), v(145.0, 100.0), v(115.0, 100.0)];
    c.flat(&|p| (sd_poly(to(p), &visor) - 1.5) * k, mul(armor, 0.32), 0.0);
    c.flat(&|p| (sd_poly(to(p), &visor) + 1.0) * k, [0.04, 0.03, 0.06], 0.0);
    let eyes: Vec<(Vec2, Vec2)> = if unit00 { vec![(v(130.0, 89.0), v(8.0, 8.0))] } else { vec![(v(121.0, 90.0), v(5.5, 3.4)), (v(139.0, 90.0), v(5.5, 3.4))] };
    for (e, r) in eyes {
        c.glow(&move |p| sd_ellipse(to(p), e, r) * k, eye, 0.5, 26.0);
        c.flat(&move |p| sd_ellipse(to(p), e, r) * k, eye, 0.0);
        c.flat(&move |p| sd_ellipse(to(p), e, r * 0.45) * k, [1.0, 1.0, 1.0], 0.0);
    }
    if !unit00 {
        // The single long horn, sweeping off the top of the frame.
        let horn = vec![v(124.0, 58.0), v(128.5, -40.0), v(132.5, -40.0), v(137.0, 58.0)];
        c.painted(&|p| sd_poly(to(p), &horn) * k, &|p| shade(mul(armor, 1.1), p, v(131.0, 10.0)), 6.0, rim, rdir, 9.0);
        c.flat(&|p| sd_seg(to(p), v(131.5, 50.0), v(130.6, -30.0), 0.5, 0.3) * k, mul(armor, 0.55), 0.0);
        c.painted(&|p| sd_ellipse(to(p), v(130.5, 58.0), v(10.0, 5.0)) * k, &|p| shade(mul(armor, 0.8), p, v(130.0, 58.0)), 4.0, rim, rdir, 4.0);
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
    mix(s2, [1.0, 1.0, 1.0], spec * 0.5)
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
    }
    // Right (near) arm raised, and the rifle along it off the frame.
    c.painted(&|p| sd_seg(p, v(470.0, 190.0), v(530.0, 128.0), 30.0, 25.0).min(sd_seg(p, v(530.0, 128.0), v(560.0, 70.0), 24.0, 20.0)), &|p| painted_shade(armor, p, v(515.0, 130.0), 70.0), 6.0, rim, rdir, 12.0);
    c.painted(&|p| sd_seg(p, v(440.0, 190.0), v(660.0, -20.0), 13.0, 10.0), &|p| painted_shade(gun, p, v(540.0, 90.0), 80.0), 5.0, [1.0, 0.8, 0.5], v(0.7, -0.7), 6.0);
    let body = vec![v(470.0, 150.0), v(560.0, 66.0), v(590.0, 96.0), v(500.0, 180.0)];
    c.painted(&|p| sd_poly(p, &body), &|p| painted_shade(gun, p, v(530.0, 120.0), 50.0), 5.0, [1.0, 0.8, 0.5], v(0.7, -0.7), 6.0);
    c.flat(&|p| sd_seg(p, v(505.0, 150.0), v(520.0, 190.0), 9.0, 8.0), mul(gun, 0.8), 3.0);
    c.flat(&|p| sd_seg(p, v(480.0, 156.0), v(570.0, 74.0), 1.5, 1.5), accent, 0.0);
    c.image()
}

/// Mass (Sachiel style) full-frame close-up: the bird-skull mask huge on
/// the right, black sockets with burning pin eyes, a bone shoulder plate
/// and the glossy red core in the lower left, lit red from the core.
fn mass_closeup() -> ColorImage {
    let mut c = Canvas::scaled(640, 400, 1.5);
    let body = [0.16, 0.2, 0.17];
    let bone = [0.95, 0.92, 0.85];
    let rim = [1.0, 0.35, 0.3];
    let rdir = v(-0.8, 0.6);
    // Dark body mass and ribs.
    let torso = vec![v(80.0, 420.0), v(120.0, 230.0), v(300.0, 180.0), v(520.0, 240.0), v(600.0, 420.0)];
    c.painted(&|p| sd_poly(p, &torso), &|p| painted_shade(body, p, v(330.0, 320.0), 160.0), 7.0, rim, rdir, 20.0);
    for i in 0..4 {
        let y = 300.0 + i as f32 * 26.0;
        c.painted(&|p| sd_seg(p, v(330.0, y), v(470.0, y - 22.0), 7.0, 3.0), &|p| painted_shade(bone, p, v(400.0, y), 40.0), 2.0, rim, rdir, 3.0);
    }
    // Shoulder plate.
    c.painted(&|p| sd_ellipse(p, v(140.0, 240.0), v(110.0, 52.0)), &|p| painted_shade(bone, p, v(140.0, 240.0), 90.0), 6.0, rim, rdir, 12.0);
    c.flat(&|p| sd_seg(p, v(70.0, 236.0), v(200.0, 222.0), 0.8, 0.8), mul(bone, 0.55), 0.0);
    // Mask: huge tilted oval with a beak.
    let (sn, cs) = (0.18f32).sin_cos();
    let mq = move |p: Vec2| { let d = p - v(410.0, 160.0); v(d.x * cs + d.y * sn, -d.x * sn + d.y * cs) };
    let mask = move |p: Vec2| { let q = mq(p); sd_ellipse(q, v(0.0, -10.0), v(112.0, 140.0)).min(sd_poly(q, &[v(-60.0, 90.0), v(60.0, 90.0), v(0.0, 210.0)])) };
    c.painted(&mask, &|p| painted_shade(bone, mq(p), v(0.0, 0.0), 140.0), 8.0, rim, rdir, 26.0);
    c.flat(&|p| sd_seg(mq(p), v(0.0, 60.0), v(0.0, 190.0), 1.0, 0.5), mul(bone, 0.5), 0.0);
    for sx in [-1.0f32, 1.0] {
        let e = v(sx * 46.0, -20.0);
        c.flat(&move |p| sd_ellipse(mq(p), e, v(30.0, 40.0)), [0.03, 0.02, 0.03], 0.0);
        c.glow(&move |p| sd_circle(mq(p), e + v(0.0, 8.0), 5.0), [1.0, 0.9, 0.5], 0.8, 22.0);
        c.flat(&move |p| sd_circle(mq(p), e + v(0.0, 8.0), 5.0), [1.0, 1.0, 0.8], 0.0);
        // Cracks.
        c.flat(&move |p| sd_seg(mq(p), e + v(sx * 26.0, -30.0), e + v(sx * 50.0, -70.0), 0.8, 0.4), mul(bone, 0.45), 0.0);
    }
    // The core: big glossy red sphere with a hard highlight and bloom.
    c.glow(&|p| sd_circle(p, v(230.0, 330.0), 70.0), [1.0, 0.2, 0.15], 0.5, 40.0);
    c.shape(&|p| sd_circle(p, v(230.0, 330.0), 70.0), &|p| {
        let k = ((p - v(205.0, 300.0)).length() / 95.0).clamp(0.0, 1.0);
        mix([1.0, 0.5, 0.45], [0.45, 0.0, 0.04], k)
    }, 6.0);
    c.flat(&|p| sd_ellipse(p, v(203.0, 296.0), v(22.0, 13.0)), [1.0, 0.94, 0.92], 0.0);
    c.image()
}

/// Splinter (Shamshel style) full-frame close-up, one of three frames:
/// the magenta hood with rows of eye spots, and glowing whips sweeping
/// across the frame (their phase advances per frame).
fn splinter_closeup(frame: u32) -> ColorImage {
    let mut c = Canvas::scaled(640, 400, 1.2);
    let body = [0.62, 0.16, 0.42];
    let rim = [1.0, 0.75, 1.0];
    let rdir = v(0.6, 0.8);
    let ph = frame as f32 * 2.1;
    let whip = move |p: Vec2, side: f32| {
        let mut d = f32::MAX;
        let pts: Vec<Vec2> = (0..20).map(|i| {
            let t = i as f32 / 19.0;
            v(360.0 + side * t * 380.0, 230.0 + t * 200.0 * side.abs() - 80.0 * t + (t * 6.0 + ph * side).sin() * 60.0 * t)
        }).collect();
        for i in 0..pts.len() - 1 {
            let r0 = 12.0 * (1.0 - i as f32 / 20.0) + 2.0;
            d = d.min(sd_seg(p, pts[i], pts[i + 1], r0, r0 * 0.92));
        }
        d
    };
    // Back whip behind the body.
    c.glow(&|p| whip(p, 1.0), [0.9, 0.45, 1.0], 0.6, 26.0);
    c.flat(&|p| whip(p, 1.0), [1.0, 0.85, 1.0], 0.0);
    // Trunk and hood.
    let trunk = vec![v(260.0, 180.0), v(470.0, 170.0), v(440.0, 420.0), v(300.0, 420.0)];
    c.painted(&|p| sd_poly(p, &trunk) - 4.0, &|p| painted_shade(body, p, v(360.0, 300.0), 140.0), 7.0, rim, rdir, 18.0);
    let hood = vec![v(160.0, 160.0), v(360.0, -40.0), v(580.0, 150.0), v(520.0, 250.0), v(360.0, 200.0), v(210.0, 250.0)];
    c.painted(&|p| sd_poly(p, &hood) - 6.0, &|p| painted_shade(mul(body, 1.2), p, v(370.0, 110.0), 180.0), 8.0, rim, rdir, 24.0);
    for i in 0..4 {
        c.flat(&|p| sd_seg(p, v(360.0, 10.0 + i as f32 * 40.0), v(360.0 + (i as f32 - 1.5) * 8.0, 40.0 + i as f32 * 40.0), 0.8, 0.8), mul(body, 0.5), 0.0);
    }
    // Eye spots along the hood's underside.
    for i in 0..5 {
        for sx in [-1.0f32, 1.0] {
            let e = v(360.0 + sx * (170.0 - i as f32 * 26.0), 210.0 + i as f32 * 30.0 - (if i == 0 { 20.0 } else { 0.0 }));
            let r = 15.0 - i as f32 * 1.6;
            c.glow(&move |p| sd_circle(p, e, r), [1.0, 0.8, 0.25], 0.5, 14.0);
            c.flat(&move |p| sd_circle(p, e, r), [1.0, 0.82, 0.25], 2.5);
            c.flat(&move |p| sd_circle(p, e, r * 0.38), [0.2, 0.05, 0.05], 0.0);
        }
    }
    // Front whip sweeping across the near side.
    c.glow(&|p| whip(p, -1.0), [0.9, 0.45, 1.0], 0.7, 30.0);
    c.flat(&|p| whip(p, -1.0), [1.0, 0.9, 1.0], 0.0);
    c.image()
}

/// Sachiel-style Angel (Mass): dark body, white bird-skull mask with black
/// sockets, bony shoulder plates, ribs, a glossy red core.
fn angel_mass() -> ColorImage {
    let (w, h) = (240usize, 260usize);
    let mut c = Canvas::new(w, h);
    let body = [0.16, 0.2, 0.17];
    let bone = [0.94, 0.92, 0.86];
    let light = v(1.0, 0.4);
    // Arms (long, thin, bony elbows).
    for sx in [-1.0f32, 1.0] {
        let sh = v(120.0 + sx * 58.0, 104.0);
        let el = v(120.0 + sx * 100.0, 168.0);
        let ha = v(120.0 + sx * 80.0, 240.0);
        c.shape(&|p| sd_seg(p, sh, el, 13.0, 8.0).min(sd_seg(p, el, ha, 8.0, 5.0)), &|p| cel(p, el, light, body, mul(body, 0.55)), 2.5);
        c.flat(&|p| sd_poly(p, &[el + v(-6.0, -4.0), el + v(sx * 20.0, 14.0), el + v(6.0, 6.0)]), bone, 1.8);
    }
    // Torso (tapered).
    let torso = vec![v(66.0, 96.0), v(174.0, 96.0), v(150.0, 230.0), v(90.0, 230.0)];
    c.shape(&|p| sd_poly(p, &torso) - 4.0, &|p| cel(p, v(124.0, 150.0), light, body, mul(body, 0.55)), 3.0);
    // Ribs.
    for i in 0..4 {
        let y = 168.0 + i as f32 * 14.0;
        for sx in [-1.0f32, 1.0] {
            c.flat(&|p| sd_seg(p, v(120.0 + sx * 18.0, y), v(120.0 + sx * 44.0, y - 8.0), 3.0, 1.5), bone, 1.2);
        }
    }
    // Shoulder bone plates.
    for sx in [-1.0f32, 1.0] {
        c.shape(&|p| sd_ellipse(p, v(120.0 + sx * 56.0, 98.0), v(30.0, 16.0)), &|p| cel(p, v(120.0 + sx * 56.0, 98.0), light, bone, [0.7, 0.68, 0.64]), 2.5);
    }
    // Red core with a hard highlight.
    c.shape(&|p| sd_circle(p, v(120.0, 138.0), 22.0), &|p| {
        let k = ((p - v(110.0, 128.0)).length() / 30.0).clamp(0.0, 1.0);
        mix([1.0, 0.45, 0.4], [0.5, 0.0, 0.04], k)
    }, 3.0);
    c.flat(&|p| sd_ellipse(p, v(111.0, 128.0), v(7.0, 4.5)), [1.0, 0.92, 0.9], 0.0);
    // Bird-skull mask: oval face, beak point, black sockets with pin pupils.
    let mask = move |p: Vec2| sd_ellipse(p, v(120.0, 58.0), v(30.0, 38.0)).min(sd_poly(p, &[v(104.0, 80.0), v(136.0, 80.0), v(120.0, 106.0)]));
    c.shape(&mask, &|p| cel(p, v(126.0, 60.0), light, bone, [0.72, 0.7, 0.66]), 3.0);
    for sx in [-1.0f32, 1.0] {
        let e = v(120.0 + sx * 12.0, 54.0);
        c.flat(&move |p| sd_ellipse(p, e, v(7.5, 10.0)), [0.03, 0.03, 0.04], 0.0);
        c.flat(&move |p| sd_circle(p, e + v(0.0, 2.0), 2.0), [1.0, 0.95, 0.6], 0.0);
    }
    c.flat(&|p| sd_seg(p, v(120.0, 72.0), v(120.0, 96.0), 1.2, 0.6), [0.5, 0.48, 0.45], 0.0);
    c.image()
}

/// Shamshel-style Angel (Splinter): magenta hooded cobra body with rows of
/// eye spots, glowing whip arms and a small red core.
fn angel_splinter() -> ColorImage {
    let (w, h) = (240usize, 260usize);
    let mut c = Canvas::new(w, h);
    let body = [0.62, 0.16, 0.42];
    let light = v(1.0, 0.3);
    // Whips: chains of tapered segments along a sine curve, with glow.
    for sx in [-1.0f32, 1.0] {
        let pts: Vec<Vec2> = (0..14)
            .map(|i| {
                let t = i as f32 / 13.0;
                v(120.0 + sx * (30.0 + t * 95.0), 120.0 + t * 120.0 + (t * 7.0).sin() * 18.0 * sx)
            })
            .collect();
        let whip = move |p: Vec2| {
            let mut d = f32::MAX;
            for i in 0..pts.len() - 1 {
                let r0 = 5.0 * (1.0 - i as f32 / 14.0) + 1.0;
                d = d.min(sd_seg(p, pts[i], pts[i + 1], r0, r0 * 0.9));
            }
            d
        };
        c.flat(&|p| whip(p) - 6.0, [0.9, 0.5, 1.0], 0.0);
        let w2 = whip.clone();
        c.shape(&w2, &|_| [1.0, 0.85, 1.0], 0.0);
    }
    // Body: hood and long tapering trunk.
    let trunk = vec![v(86.0, 80.0), v(154.0, 80.0), v(146.0, 200.0), v(126.0, 258.0), v(114.0, 258.0), v(94.0, 200.0)];
    c.shape(&|p| sd_poly(p, &trunk) - 3.0, &|p| cel(p, v(124.0, 150.0), light, body, mul(body, 0.55)), 3.0);
    let hood = vec![v(70.0, 70.0), v(120.0, 14.0), v(170.0, 70.0), v(156.0, 110.0), v(120.0, 96.0), v(84.0, 110.0)];
    c.shape(&|p| sd_poly(p, &hood) - 3.0, &|p| cel(p, v(124.0, 60.0), light, mul(body, 1.2), mul(body, 0.6)), 3.0);
    // Eye spots in two rows on the hood's underside and down the trunk.
    for i in 0..5 {
        for sx in [-1.0f32, 1.0] {
            let e = v(120.0 + sx * (34.0 - i as f32 * 5.0), 84.0 + i as f32 * 20.0);
            c.flat(&move |p| sd_circle(p, e, 5.0 - i as f32 * 0.5), [1.0, 0.82, 0.25], 1.5);
            c.flat(&move |p| sd_circle(p, e, 1.8), [0.2, 0.05, 0.05], 0.0);
        }
    }
    // Small red core.
    c.shape(&|p| sd_circle(p, v(120.0, 168.0), 13.0), &|p| mix([1.0, 0.5, 0.45], [0.55, 0.0, 0.05], ((p - v(115.0, 162.0)).length() / 18.0).clamp(0.0, 1.0)), 2.5);
    c.flat(&|p| sd_ellipse(p, v(115.0, 162.0), v(4.0, 2.5)), [1.0, 0.92, 0.9], 0.0);
    c.image()
}

/// The baked textures (built once, on the first battle frame).
pub struct Art {
    pilots: HashMap<u32, TextureHandle>,
    evas: [TextureHandle; 2],
    /// The big full-frame illustrations, baked one per frame after the
    /// first battle frame (so no single frame hitches), by name.
    big: HashMap<String, TextureHandle>,
    pending: Vec<(String, fn(u32) -> ColorImage, u32)>,
    mass: TextureHandle,
    splinter: TextureHandle,
}

impl Art {
    pub fn bake(ctx: &egui::Context, pilot_ids: impl Iterator<Item = u32>) -> Self {
        let opt = TextureOptions::LINEAR;
        let pilots = pilot_ids.map(|id| (id, ctx.load_texture(format!("cutin-pilot-{id}"), pilot(id), opt))).collect();
        Self {
            pilots,
            evas: [ctx.load_texture("cutin-eva-0", eva(0), opt), ctx.load_texture("cutin-eva-1", eva(1), opt)],
            big: HashMap::new(),
            pending: vec![
                ("close-0".into(), eva_closeup, 0),
                ("close-1".into(), eva_closeup, 1),
                ("attack-0".into(), eva_attack, 0),
                ("attack-1".into(), eva_attack, 1),
                ("mass-close".into(), |_| mass_closeup(), 0),
                ("splinter-close-0".into(), splinter_closeup, 0),
                ("splinter-close-1".into(), splinter_closeup, 1),
                ("splinter-close-2".into(), splinter_closeup, 2),
            ],
            mass: ctx.load_texture("cutin-mass", angel_mass(), opt),
            splinter: ctx.load_texture("cutin-splinter", angel_splinter(), opt),
        }
    }

    pub fn pilot(&self, id: u32) -> Option<&TextureHandle> {
        self.pilots.get(&id)
    }

    /// Bake one pending full-frame illustration (call once per frame).
    pub fn step(&mut self, ctx: &egui::Context) {
        if let Some((name, f, arg)) = self.pending.pop() {
            let tex = ctx.load_texture(format!("cutin-{name}"), f(arg), TextureOptions::LINEAR);
            self.big.insert(name, tex);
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
        self.pending.is_empty()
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
