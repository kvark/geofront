//! Last-mission damage on the City — Surface view. Reads a damage amount and
//! mission count, picks a stable set of hero-ring blocks, and builds scorched,
//! collapsed and scaffolded overlays. Nothing here writes game state.

use glam::Vec3;

use super::skyline::{Block, Layer, LayerSet};
use super::{Mesh, Rng, Surf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScarKind {
    Scorched,
    Collapsed,
    Scaffold,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scar {
    pub block: usize,
    pub kind: ScarKind,
}

fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// How many blocks to mark. Zero damage marks none. About 11% marks a handful.
pub fn scar_count(damage: f32, blocks: usize) -> usize {
    if damage < 0.5 || blocks == 0 {
        return 0;
    }
    let n = (damage * 0.55).round() as usize;
    n.clamp(3, blocks.min(28))
}

/// Default surface camera, used only to judge which crowns read as skyline.
const EYE_X: f32 = 50.0;
const EYE_Z: f32 = -14.0;

fn cam_dist(b: Block) -> f32 {
    let dx = b.cx() - EYE_X;
    let dz = b.cz() - EYE_Z;
    (dx * dx + dz * dz).sqrt()
}

fn lateral(b: Block) -> f32 {
    // Perpendicular to the surface view direction in XZ.
    let dx = b.cx() - EYE_X;
    let dz = b.cz() - EYE_Z;
    let len = (dx * dx + dz * dz).sqrt().max(0.001);
    let px = -dz / len;
    let pz = dx / len;
    b.cx() * px + b.cz() * pz
}

/// True when this crown stands against sky or lower blocks from the default
/// surface camera: nothing farther along the view, overlapping sideways, is taller.
pub fn silhouetted(blocks: &[Block], i: usize) -> bool {
    let b = blocks[i];
    let d = cam_dist(b);
    let lat = lateral(b);
    let half = 0.55 * (b.w() + b.d());
    for (j, o) in blocks.iter().enumerate() {
        if j == i {
            continue;
        }
        if cam_dist(*o) <= d + 0.8 {
            continue;
        }
        if (lateral(*o) - lat).abs() > half + 0.45 * (o.w() + o.d()) {
            continue;
        }
        if o.height > b.height + 0.6 {
            return false;
        }
    }
    true
}


const EYE: Vec3 = Vec3::new(50.0, 20.0, -14.0);
const FOCUS: Vec3 = Vec3::new(0.0, 4.0, 8.0);

fn project_surface(p: Vec3) -> (f32, f32) {
    let fwd = (FOCUS - EYE).normalize_or_zero();
    let right = fwd.cross(Vec3::Y).normalize_or_zero();
    let up = right.cross(fwd);
    let v = p - EYE;
    let z = v.dot(fwd).max(0.001);
    let fov = 0.85f32;
    let aspect = 1280.0 / 800.0;
    let ty = (fov * 0.5).tan();
    let tx = ty * aspect;
    let sx = (v.dot(right) / z / tx * 0.5 + 0.5) * 1280.0;
    let sy = (0.5 - v.dot(up) / z / ty * 0.5) * 800.0;
    (sx, sy)
}

fn ray_box(origin: Vec3, dir: Vec3, b: Block) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = 500.0f32;
    let bounds = [(b.x0, b.x1), (0.0, b.height), (b.z0, b.z1)];
    let o = [origin.x, origin.y, origin.z];
    let d = [dir.x, dir.y, dir.z];
    for i in 0..3 {
        let (lo, hi) = bounds[i];
        if d[i].abs() < 1e-8 {
            if o[i] < lo || o[i] > hi {
                return None;
            }
            continue;
        }
        let mut t1 = (lo - o[i]) / d[i];
        let mut t2 = (hi - o[i]) / d[i];
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        tmin = tmin.max(t1);
        tmax = tmax.min(t2);
        if tmin > tmax {
            return None;
        }
    }
    Some(tmin)
}

/// Fraction of the upper crown that is visible from the default surface camera
/// and opens onto sky or a lower block behind, so a collapse reads as a gap.
fn skyline_gap_score(blocks: &[Block], i: usize) -> f32 {
    let b = blocks[i];
    if b.height < 16.0 {
        return 0.0;
    }
    let (rx, ry) = project_surface(Vec3::new(b.cx(), b.height, b.cz()));
    if !(180.0..720.0).contains(&rx) || ry > 280.0 {
        return 0.0;
    }
    let cut = collapse_cut(b);
    let mut gap = 0.0;
    let mut seen = 0.0;
    let mut total = 0.0;
    for t in 0..6 {
        let y = cut + (b.height - 0.2 - cut) * (t as f32 + 0.5) / 6.0;
        for ix in 0..3 {
            let x = b.x0 + (ix as f32 + 0.5) / 3.0 * b.w();
            let p = Vec3::new(x, y, b.cz());
            let delta = p - EYE;
            let dist = delta.length();
            let dir = delta / dist.max(0.001);
            total += 1.0;
            let mut closer = false;
            let mut back: Option<(f32, Block)> = None;
            for (j, o) in blocks.iter().enumerate() {
                if j == i {
                    continue;
                }
                let Some(hit) = ray_box(EYE, dir, *o) else {
                    continue;
                };
                if hit < dist - 0.2 {
                    closer = true;
                } else if hit > dist + 0.2 && back.map(|prev| hit < prev.0).unwrap_or(true) {
                    back = Some((hit, *o));
                }
            }
            if closer {
                continue;
            }
            seen += 1.0;
            match back {
                None => gap += 1.0,
                Some((_, o)) if o.height < cut + 1.0 => gap += 0.7,
                Some((_, o)) => {
                }
            }
        }
    }
    if total == 0.0 {
        return 0.0;
    }
    // Prefer a crown that is actually seen. A sky gap scores highest, but a
    // wide visible crown still counts when the break itself reads from the
    // default camera, even if a taller tower stands behind it.
    let (lx, top_y) = project_surface(Vec3::new(b.x0, b.height, b.cz()));
    let (hx, _) = project_surface(Vec3::new(b.x1, b.height, b.cz()));
    let (_, cut_y) = project_surface(Vec3::new(b.cx(), cut, b.cz()));
    let width = (hx - lx).abs().max(8.0);
    let visible_top = top_y.max(0.0);
    let span = (cut_y - visible_top).max(0.0);
    let area = (width * span) / 4000.0;
    let sky = gap / total;
    let vis = seen / total;
    (0.35 * vis + 0.65 * sky) * area.max(0.05) * (0.6 + 0.4 * vis)
}

fn collapse_cut(b: Block) -> f32 {
    // Leave the lower portion, and drop the crown well below nearby roofs.
    (b.height * 0.42).max(2.6).min((b.height - 3.2).max(2.6))
}

/// Deterministic selection. Nearer rings around the battle grid come first,
/// and the mission count shuffles which blocks inside a ring are chosen.
/// Collapsed scars are then assigned to crowns that silhouette from the
/// default surface camera, so the missing top opens a gap in the skyline.
pub fn select_scars(blocks: &[Block], missions: u32, damage: f32) -> Vec<Scar> {
    let count = scar_count(damage, blocks.len());
    if count == 0 {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    order.sort_by(|&a, &b| {
        let key = |i: usize| {
            let b = blocks[i];
            let side = if b.cz() > 10.0 || b.cx() > 12.0 {
                0u32
            } else {
                1u32
            };
            let short = if b.height < 8.0 { 1u32 } else { 0u32 };
            let hash =
                mix(missions.wrapping_mul(0x9e37_79b9) ^ (i as u32).wrapping_mul(0x85eb_ca6b))
                    % 1000;
            (b.ring.max(0) as u32) * 100_000 + side * 10_000 + short * 2_000 + hash
        };
        key(a).cmp(&key(b)).then(a.cmp(&b))
    });

    let want_collapsed = ((count + 1) / 3).max(1);
    let mut collapsed: Vec<usize> = (0..blocks.len())
        .filter(|&i| skyline_gap_score(blocks, i) > 0.04)
        .collect();
    collapsed.sort_by(|&a, &b| {
        let sa = skyline_gap_score(blocks, a);
        let sb = skyline_gap_score(blocks, b);
        // Mission count nudges ties so later missions can reshuffle near-equal crowns.
        let ha = mix(missions.wrapping_mul(0x9e37_79b9) ^ (a as u32).wrapping_mul(0x85eb_ca6b)) % 17;
        let hb = mix(missions.wrapping_mul(0x9e37_79b9) ^ (b as u32).wrapping_mul(0x85eb_ca6b)) % 17;
        sb.partial_cmp(&sa)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(ha.cmp(&hb))
            .then(a.cmp(&b))
    });
    if collapsed.is_empty() {
        collapsed = (0..blocks.len())
            .filter(|&i| silhouetted(blocks, i) && blocks[i].height >= 12.0)
            .collect();
    }
    collapsed.truncate(want_collapsed.min(collapsed.len()));

    let mut chosen: Vec<usize> = collapsed.clone();
    for i in order {
        if chosen.len() >= count {
            break;
        }
        if !chosen.contains(&i) {
            chosen.push(i);
        }
    }

    let mut scars = Vec::new();
    for &block in &collapsed {
        scars.push(Scar {
            block,
            kind: ScarKind::Collapsed,
        });
    }
    let mut k = 0usize;
    for block in chosen {
        if collapsed.contains(&block) {
            continue;
        }
        let kind = if k % 2 == 0 {
            ScarKind::Scorched
        } else {
            ScarKind::Scaffold
        };
        k += 1;
        scars.push(Scar { block, kind });
    }
    scars
}

/// Apply scars to a copy of the city. Collapsed blocks lose their top floors.
pub fn apply(city: &LayerSet, blocks: &[Block], scars: &[Scar]) -> LayerSet {
    let mut out = city.clone();
    let collapsed: Vec<(Block, f32)> = scars
        .iter()
        .filter(|s| s.kind == ScarKind::Collapsed)
        .map(|s| {
            let b = blocks[s.block];
            (b, collapse_cut(b))
        })
        .collect();
    if !collapsed.is_empty() {
        for layer in super::skyline::LAYERS {
            clip_layer(out.m(layer), &collapsed);
        }
    }
    for scar in scars {
        let block = blocks[scar.block];
        let mut rng = Rng::new(mix(scar.block as u32 ^ 0x51ce_5eed));
        match scar.kind {
            ScarKind::Scorched => scorched(&mut out, block, &mut rng),
            ScarKind::Collapsed => collapsed_dress(&mut out, block, &mut rng),
            ScarKind::Scaffold => scaffold(&mut out, block, &mut rng),
        }
    }
    out
}

fn in_block(b: Block, x: f32, z: f32, margin: f32) -> bool {
    x >= b.x0 - margin && x <= b.x1 + margin && z >= b.z0 - margin && z <= b.z1 + margin
}

fn clip_layer(mesh: &mut Mesh, collapsed: &[(Block, f32)]) {
    let hull = mesh.hull;
    let mut next = Mesh::default();
    next.hull = hull;
    let idx = mesh.indices.clone();
    for tri in idx.chunks_exact(3) {
        let verts = [
            mesh.verts[tri[0] as usize],
            mesh.verts[tri[1] as usize],
            mesh.verts[tri[2] as usize],
        ];
        let c = (verts[0].pos + verts[1].pos + verts[2].pos) / 3.0;
        let cut = collapsed
            .iter()
            .find(|(b, _)| in_block(*b, c.x, c.z, 0.22))
            .map(|(_, cut)| *cut);
        let Some(cut) = cut else {
            push_tri(&mut next, verts);
            continue;
        };
        let kept = clip_below(&verts, cut);
        if kept.len() >= 3 {
            for i in 1..kept.len() - 1 {
                push_tri(&mut next, [kept[0], kept[i], kept[i + 1]]);
            }
        }
    }
    *mesh = next;
}

fn push_tri(mesh: &mut Mesh, t: [super::Vert; 3]) {
    let base = mesh.verts.len() as u32;
    mesh.verts.extend_from_slice(&t);
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
}

fn clip_below(verts: &[super::Vert; 3], cut: f32) -> Vec<super::Vert> {
    let mut out = Vec::new();
    for i in 0..3 {
        let a = verts[i];
        let b = verts[(i + 1) % 3];
        let a_in = a.pos.y <= cut + 1e-4;
        let b_in = b.pos.y <= cut + 1e-4;
        if a_in {
            out.push(a);
        }
        if a_in != b_in {
            let dy = b.pos.y - a.pos.y;
            let t = if dy.abs() < 1e-6 {
                0.0
            } else {
                (cut - a.pos.y) / dy
            };
            let mut m = a;
            m.pos = a.pos.lerp(b.pos, t.clamp(0.0, 1.0));
            m.pos.y = cut;
            out.push(m);
        }
    }
    out
}

fn face_quad(mesh: &mut Mesh, a: Vec3, b: Vec3, c: Vec3, d: Vec3, inside: Vec3) {
    mesh.quad([a, b, c, d], inside, Surf::Plain, 0.5);
}

fn facade_point(b: Block, n: Vec3, along_z: bool, along: f32, y: f32, out: f32) -> Vec3 {
    let o = n * out;
    if along_z {
        Vec3::new(if n.x > 0.0 { b.x1 } else { b.x0 }, y, along) + o
    } else {
        Vec3::new(along, y, if n.z > 0.0 { b.z1 } else { b.z0 }) + o
    }
}

/// Soot gradient on each facade: clear below the window band, darkening upward.
fn soot_gradient(set: &mut LayerSet, b: Block, top: f32, start_frac: f32) {
    let faces = [
        (Vec3::X, true),
        (-Vec3::X, true),
        (Vec3::Z, false),
        (-Vec3::Z, false),
    ];
    let start = (b.height * start_frac).min(top - 1.2).max(1.2);
    if top <= start + 0.6 {
        return;
    }
    let bands = 4;
    for (n, along_z) in faces {
        let span0 = if along_z { b.z0 } else { b.x0 };
        let span1 = if along_z { b.z1 } else { b.x1 };
        if span1 - span0 < 0.4 {
            continue;
        }
        for k in 0..bands {
            let t0 = k as f32 / bands as f32;
            let t1 = (k + 1) as f32 / bands as f32;
            let y0 = start + (top - start) * t0;
            let y1 = start + (top - start) * t1;
            let layer = if k < 2 { Layer::SootMid } else { Layer::Soot };
            let inside = Vec3::new(b.cx(), (y0 + y1) * 0.5, b.cz());
            face_quad(
                set.m(layer),
                facade_point(b, n, along_z, span0 + 0.04, y0, 0.06),
                facade_point(b, n, along_z, span1 - 0.04, y0, 0.06),
                facade_point(b, n, along_z, span1 - 0.04, y1, 0.06),
                facade_point(b, n, along_z, span0 + 0.04, y1, 0.06),
                inside,
            );
        }
    }
}

fn ember_and_smoke(set: &mut LayerSet, b: Block, y: f32, rng: &mut Rng) {
    // Warm embers at the upper facade and a thin rising plume.
    for k in 0..5 {
        let x = b.x0 + b.w() * (0.14 + 0.18 * k as f32);
        let z = b.z0 - 0.18;
        let s = rng.range(0.42, 0.68);
        set.m(Layer::Ember).cuboid(
            Vec3::new(x - s, y - 0.85 - 0.08 * k as f32, z - s),
            Vec3::new(x + s, y + 0.22, z + s * 0.45),
            Surf::Plain,
            0.2,
        );
    }
    // Thin opaque plume, offset so it does not blanket the broken crown.
    let smoke = set.m(Layer::Smoke);
    let mut px = b.cx() + b.w() * 0.18;
    let mut pz = b.cz();
    let mut py = y + 0.8;
    for k in 0..6 {
        let w = 0.22 + 0.10 * k as f32;
        let h = 1.3 + 0.28 * k as f32;
        px += rng.range(-0.08, 0.18);
        pz += rng.range(-0.06, 0.10);
        smoke.cuboid(
            Vec3::new(px - w, py, pz - w * 0.7),
            Vec3::new(px + w, py + h, pz + w * 0.7),
            Surf::Plain,
            0.3,
        );
        py += h * 0.78;
    }
}

/// Scorched facade: upward soot gradient, dark windows, embers and smoke.
fn scorched(set: &mut LayerSet, b: Block, rng: &mut Rng) {
    soot_gradient(set, b, b.height - 0.15, 0.38);
    ember_and_smoke(set, b, b.height * 0.92, rng);
}

fn collapsed_dress(set: &mut LayerSet, b: Block, rng: &mut Rng) {
    let cut = collapse_cut(b);
    soot_gradient(set, b, cut - 0.05, 0.12);
    // Exposed floor slab at the break.
    set.m(Layer::ConcreteCool).cuboid(
        Vec3::new(b.x0 - 0.12, cut - 0.18, b.z0 - 0.12),
        Vec3::new(b.x1 + 0.12, cut + 0.08, b.z1 + 0.12),
        Surf::Plain,
        0.4,
    );
    // Pale broken slab edge, left visible instead of a soot cap.
    set.m(Layer::ConcreteCool).cuboid(
        Vec3::new(b.x0 - 0.02, cut + 0.06, b.z0 - 0.02),
        Vec3::new(b.x1 + 0.02, cut + 0.22, b.z1 + 0.02),
        Surf::Plain,
        0.3,
    );
    // Jagged broken crown, kept short so it does not refill the skyline gap.
    let shards = 8;
    for i in 0..shards {
        let t = (i as f32 + 0.5) / shards as f32;
        let h = rng.range(1.1, 3.4);
        let side = i % 4;
        let (x, z, sx, sz) = match side {
            0 => (b.x1 - 0.06, b.z0 + t * b.d(), 0.14, 0.26),
            1 => (b.x0 + 0.06, b.z0 + t * b.d(), 0.14, 0.26),
            2 => (b.x0 + t * b.w(), b.z1 - 0.06, 0.26, 0.14),
            _ => (b.x0 + t * b.w(), b.z0 + 0.06, 0.26, 0.14),
        };
        let layer = if i % 2 == 0 { Layer::Soot } else { Layer::ConcreteDark };
        set.m(layer).cuboid(
            Vec3::new(x - sx, cut - 0.04, z - sz),
            Vec3::new(x + sx, cut + h, z + sz),
            Surf::Plain,
            0.3,
        );
    }
    // Rebar edges at the break.
    for k in 0..5 {
        let x = b.x0 + b.w() * (0.15 + 0.16 * k as f32);
        let z = b.z0 + 0.12;
        set.m(Layer::Steel).beam(
            Vec3::new(x, cut, z),
            Vec3::new(x + rng.range(-0.12, 0.12), cut + rng.range(1.4, 2.6), z - rng.range(0.0, 0.25)),
            0.045,
            Surf::Plain,
        );
    }
    rubble(set, b, rng);
    ember_and_smoke(set, b, cut + 0.3, rng);
}

fn rubble(set: &mut LayerSet, b: Block, rng: &mut Rng) {
    let n = 14;
    for i in 0..n {
        let ang = i as f32 / n as f32 * std::f32::consts::TAU + rng.range(-0.15, 0.15);
        let reach = 0.7 + rng.range(0.0, 1.3);
        let cx = b.cx() + ang.cos() * (b.w() * 0.5 + reach);
        let cz = b.cz() + ang.sin() * (b.d() * 0.5 + reach);
        let s = rng.range(0.55, 1.35);
        let h = rng.range(0.4, 1.5);
        let layer = if i % 3 == 0 {
            Layer::Steel
        } else {
            Layer::ConcreteDark
        };
        set.m(layer).cuboid(
            Vec3::new(cx - s, 0.0, cz - s * 0.75),
            Vec3::new(cx + s * 0.8, h, cz + s),
            Surf::Plain,
            rng.f(),
        );
    }
}

fn scaffold(set: &mut LayerSet, b: Block, rng: &mut Rng) {
    let gap = 0.28;
    let x0 = b.x0 - gap;
    let x1 = b.x1 + gap;
    let z0 = b.z0 - gap;
    let z1 = b.z1 + gap;
    let top = (b.height * 0.95).max(3.2);
    let steel = set.m(Layer::Pipe);
    let posts_x = [x0, (x0 + x1) * 0.5, x1];
    let posts_z = [z0, (z0 + z1) * 0.5, z1];
    for &x in &posts_x {
        steel.beam(
            Vec3::new(x, 0.0, z0),
            Vec3::new(x, top, z0),
            0.11,
            Surf::Plain,
        );
        steel.beam(
            Vec3::new(x, 0.0, z1),
            Vec3::new(x, top, z1),
            0.11,
            Surf::Plain,
        );
    }
    for &z in &posts_z {
        steel.beam(
            Vec3::new(x0, 0.0, z),
            Vec3::new(x0, top, z),
            0.11,
            Surf::Plain,
        );
        steel.beam(
            Vec3::new(x1, 0.0, z),
            Vec3::new(x1, top, z),
            0.11,
            Surf::Plain,
        );
    }
    let mut y = 0.9;
    while y < top - 0.15 {
        steel.beam(
            Vec3::new(x0, y, z0),
            Vec3::new(x1, y, z0),
            0.08,
            Surf::Plain,
        );
        steel.beam(
            Vec3::new(x0, y, z1),
            Vec3::new(x1, y, z1),
            0.08,
            Surf::Plain,
        );
        steel.beam(
            Vec3::new(x0, y, z0),
            Vec3::new(x0, y, z1),
            0.08,
            Surf::Plain,
        );
        steel.beam(
            Vec3::new(x1, y, z0),
            Vec3::new(x1, y, z1),
            0.08,
            Surf::Plain,
        );
        y += 1.15;
    }
    steel.beam(
        Vec3::new(x0, 0.3, z1 + 0.02),
        Vec3::new(x1, top * 0.7, z1 + 0.02),
        0.07,
        Surf::Plain,
    );
    steel.beam(
        Vec3::new(x1 + 0.02, 0.3, z0),
        Vec3::new(x1 + 0.02, top * 0.7, z1),
        0.07,
        Surf::Plain,
    );

    // Sheeting sits behind the outer pipes and covers only part of each face,
    // so the lattice stays readable.
    let sheet = set.m(Layer::Sheet);
    let y0 = 1.0;
    let y1 = top * rng.range(0.55, 0.72);
    let back = 0.16;
    face_quad(
        sheet,
        Vec3::new(x0 + 0.12, y0, z1 - back),
        Vec3::new((x0 + x1) * 0.5, y0, z1 - back),
        Vec3::new((x0 + x1) * 0.5, y1, z1 - back),
        Vec3::new(x0 + 0.12, y1, z1 - back),
        Vec3::new(b.cx(), (y0 + y1) * 0.5, b.cz()),
    );
    face_quad(
        sheet,
        Vec3::new(x0 + 0.08, y0, z0 + back),
        Vec3::new(x1 - 0.08, y0, z0 + back),
        Vec3::new(x1 - 0.08, y1, z0 + back),
        Vec3::new(x0 + 0.08, y1, z0 + back),
        Vec3::new(b.cx(), (y0 + y1) * 0.5, b.cz()),
    );
    face_quad(
        sheet,
        Vec3::new(x1 - back, y0, z0 + 0.08),
        Vec3::new(x1 - back, y0, z1 - 0.08),
        Vec3::new(x1 - back, y1, z1 - 0.08),
        Vec3::new(x1 - back, y1, z0 + 0.08),
        Vec3::new(b.cx(), (y0 + y1) * 0.5, b.cz()),
    );
    // Dark seams so the sheeting reads as a tarp over the lattice.
    let seams = set.m(Layer::Pipe);
    let mut sy = y0 + 1.1;
    while sy < y1 - 0.3 {
        seams.beam(
            Vec3::new(x0 + 0.1, sy, z0 + back - 0.03),
            Vec3::new(x1 - 0.1, sy, z0 + back - 0.03),
            0.035,
            Surf::Plain,
        );
        seams.beam(
            Vec3::new(x1 - back + 0.03, sy, z0 + 0.1),
            Vec3::new(x1 - back + 0.03, sy, z1 - 0.1),
            0.035,
            Surf::Plain,
        );
        sy += 1.15;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procgen::skyline;

    #[test]
    fn scar_selection_is_deterministic_and_scales_with_damage() {
        let blocks = skyline::build().blocks;
        assert!(blocks.len() > 8, "hero ring should expose blocks");
        assert!(select_scars(&blocks, 1, 0.0).is_empty());
        assert_eq!(scar_count(0.0, blocks.len()), 0);

        let a = select_scars(&blocks, 1, 11.0);
        let b = select_scars(&blocks, 1, 11.0);
        assert_eq!(a, b);
        assert!(
            a.len() >= 4 && a.len() <= 8,
            "11% should mark a handful, got {}",
            a.len()
        );
        assert!(a.iter().any(|s| s.kind == ScarKind::Scorched));
        assert!(a.iter().any(|s| s.kind == ScarKind::Collapsed));
        for scar in a.iter().filter(|s| s.kind == ScarKind::Collapsed) {
            assert!(
                skyline_gap_score(&blocks, scar.block) > 0.04,
                "collapsed block {} should open a skyline gap from the default surface camera",
                scar.block
            );
        }
        assert!(a.iter().any(|s| s.kind == ScarKind::Scaffold));

        let heavy = select_scars(&blocks, 1, 50.0);
        assert!(
            heavy.len() > a.len(),
            "heavier damage should mark more blocks"
        );
        assert_eq!(heavy, select_scars(&blocks, 1, 50.0));

        let other = select_scars(&blocks, 2, 11.0);
        assert_eq!(other.len(), a.len());
        // A different mission count may reshuffle, but stays deterministic.
        assert_eq!(other, select_scars(&blocks, 2, 11.0));

        let near = a.iter().filter(|s| blocks[s.block].ring <= 2).count();
        assert!(
            near * 2 >= a.len(),
            "scars should prefer the battle district"
        );
    }

    #[test]
    fn zero_damage_leaves_the_city_triangle_count_unchanged() {
        let sky = skyline::build();
        let scars = select_scars(&sky.blocks, 1, 0.0);
        let out = apply(&sky.city, &sky.blocks, &scars);
        assert_eq!(out.triangle_count(), sky.city.triangle_count());
    }
}
