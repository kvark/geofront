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

/// Deterministic selection. Nearer rings around the battle grid come first,
/// and the mission count shuffles which blocks inside a ring are chosen.
pub fn select_scars(blocks: &[Block], missions: u32, damage: f32) -> Vec<Scar> {
    let count = scar_count(damage, blocks.len());
    if count == 0 {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    order.sort_by(|&a, &b| {
        let key = |i: usize| {
            let b = blocks[i];
            // The surface overview looks across the battle street from the
            // south-east. The south rim is hidden behind foreground towers,
            // so prefer the far (north) rim and the east rim, and prefer
            // taller blocks so a collapse changes the silhouette.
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
    order.truncate(count);
    order
        .into_iter()
        .enumerate()
        .map(|(i, block)| {
            let kind = match i % 3 {
                0 => ScarKind::Scorched,
                1 => ScarKind::Collapsed,
                _ => ScarKind::Scaffold,
            };
            Scar { block, kind }
        })
        .collect()
}

/// Apply scars to a copy of the city. Collapsed blocks lose their top floors.
pub fn apply(city: &LayerSet, blocks: &[Block], scars: &[Scar]) -> LayerSet {
    let mut out = city.clone();
    let collapsed: Vec<(Block, f32)> = scars
        .iter()
        .filter(|s| s.kind == ScarKind::Collapsed)
        .map(|s| {
            let b = blocks[s.block];
            let cut = (b.height * 0.72).max(2.4).min(b.height - 2.0);
            (b, cut)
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

/// Dark streaks and a scorched band on each facade.
fn scorched(set: &mut LayerSet, b: Block, rng: &mut Rng) {
    let soot = set.m(Layer::Soot);
    let faces = [
        (Vec3::X, b.x1, true),
        (-Vec3::X, b.x0, true),
        (Vec3::Z, b.z1, false),
        (-Vec3::Z, b.z0, false),
    ];
    for (n, plane, along_z) in faces {
        let span0 = if along_z { b.z0 } else { b.x0 };
        let span1 = if along_z { b.z1 } else { b.x1 };
        let width = span1 - span0;
        if width < 0.4 {
            continue;
        }
        let streaks = 3 + (rng.next_u32() % 3) as i32;
        for _ in 0..streaks {
            let w = rng.range(0.28, 0.55) * width.min(2.0);
            let u = rng.range(span0 + 0.08, (span1 - w - 0.08).max(span0 + 0.08));
            let top = b.height * rng.range(0.55, 0.92);
            let bot = rng.range(0.4, 1.6);
            if top <= bot + 0.4 {
                continue;
            }
            let o = n * 0.045;
            let p = |along: f32, y: f32| {
                if along_z {
                    Vec3::new(plane, y, along) + o
                } else {
                    Vec3::new(along, y, plane) + o
                }
            };
            let inside = Vec3::new(b.cx(), (top + bot) * 0.5, b.cz());
            face_quad(
                soot,
                p(u, bot),
                p(u + w, bot),
                p(u + w, top),
                p(u, top),
                inside,
            );
        }
        // Broad soot wash across the facade.
        let y0 = b.height * rng.range(0.18, 0.32);
        let y1 = (b.height * 0.78).min(b.height - 0.3);
        if y1 > y0 + 0.3 {
            let o = n * 0.035;
            let p = |along: f32, y: f32| {
                if along_z {
                    Vec3::new(plane, y, along) + o
                } else {
                    Vec3::new(along, y, plane) + o
                }
            };
            let inside = Vec3::new(b.cx(), (y0 + y1) * 0.5, b.cz());
            face_quad(
                soot,
                p(span0 + 0.06, y0),
                p(span1 - 0.06, y0),
                p(span1 - 0.06, y1),
                p(span0 + 0.06, y1),
                inside,
            );
        }
    }
}

fn collapsed_dress(set: &mut LayerSet, b: Block, rng: &mut Rng) {
    let cut = (b.height * 0.72).max(2.4).min(b.height - 2.0);
    // Exposed floor slab.
    set.m(Layer::Soot).cuboid(
        Vec3::new(b.x0 - 0.02, cut - 0.16, b.z0 - 0.02),
        Vec3::new(b.x1 + 0.02, cut + 0.10, b.z1 + 0.02),
        Surf::Plain,
        0.4,
    );
    // Jagged broken crown: uneven shards around the rim.
    let shards = 7;
    for i in 0..shards {
        let t = (i as f32 + 0.5) / shards as f32;
        let h = rng.range(0.7, 2.2);
        let side = i % 4;
        let (x, z, sx, sz) = match side {
            0 => (b.x1 - 0.08, b.z0 + t * b.d(), 0.16, 0.28),
            1 => (b.x0 + 0.08, b.z0 + t * b.d(), 0.16, 0.28),
            2 => (b.x0 + t * b.w(), b.z1 - 0.08, 0.28, 0.16),
            _ => (b.x0 + t * b.w(), b.z0 + 0.08, 0.28, 0.16),
        };
        let lean = rng.range(-0.12, 0.12);
        set.m(Layer::Soot).cuboid(
            Vec3::new(x - sx * 1.4, cut - 0.05, z - sz * 1.4),
            Vec3::new(x + sx * 1.4 + lean, cut + h, z + sz * 1.4),
            Surf::Plain,
            0.3,
        );
    }
    // Rebar stubs.
    for k in 0..4 {
        let x = b.x0 + b.w() * (0.25 + 0.16 * k as f32);
        let z = b.cz() + rng.range(-0.2, 0.2) * b.d();
        set.m(Layer::Steel).beam(
            Vec3::new(x, cut, z),
            Vec3::new(x + rng.range(-0.08, 0.08), cut + rng.range(0.4, 0.9), z),
            0.025,
            Surf::Plain,
        );
    }
    rubble(set, b, rng);
    // Dark broken lip on the camera-facing sides, so the missing top
    // floors still read when a neighbour fills the silhouette.
    let teeth = 5;
    for i in 0..teeth {
        let t = (i as f32 + 0.5) / teeth as f32;
        let h = rng.range(0.45, 1.5);
        let w = b.w() / teeth as f32 * 0.7;
        let x = b.x0 + t * b.w();
        set.m(Layer::ConcreteDark).cuboid(
            Vec3::new(x - w * 0.5, cut - 0.2, b.z0 - 0.18),
            Vec3::new(x + w * 0.5, cut + h, b.z0 - 0.04),
            Surf::Plain,
            0.25,
        );
        let d = b.d() / teeth as f32 * 0.7;
        let z = b.z0 + t * b.d();
        set.m(Layer::ConcreteDark).cuboid(
            Vec3::new(b.x1 + 0.04, cut - 0.2, z - d * 0.5),
            Vec3::new(b.x1 + 0.18, cut + h * 0.8, z + d * 0.5),
            Surf::Plain,
            0.25,
        );
    }
    // Broken slabs leaning off the camera-facing sides, so the collapse
    // still reads when a taller tower behind hides the missing crown.
    for k in 0..3 {
        let t = 0.22 + 0.28 * k as f32;
        let h = rng.range(0.45, 0.9);
        set.m(Layer::ConcreteDark).cuboid(
            Vec3::new(b.x0 + t * b.w(), cut - 0.35, b.z0 - 0.55),
            Vec3::new(b.x0 + t * b.w() + 0.55, cut + h, b.z0 - 0.08),
            Surf::Plain,
            0.2,
        );
        set.m(Layer::Soot).cuboid(
            Vec3::new(b.x1 + 0.06, cut - 0.2, b.z0 + t * b.d()),
            Vec3::new(b.x1 + 0.48, cut + h * 0.8, b.z0 + t * b.d() + 0.5),
            Surf::Plain,
            0.2,
        );
    }
}

fn rubble(set: &mut LayerSet, b: Block, rng: &mut Rng) {
    let n = 8;
    for i in 0..n {
        let ang = i as f32 / n as f32 * std::f32::consts::TAU + rng.range(-0.2, 0.2);
        let reach = 0.55 + rng.range(0.0, 0.7);
        let cx = b.cx() + ang.cos() * (b.w() * 0.5 + reach);
        let cz = b.cz() + ang.sin() * (b.d() * 0.5 + reach);
        let s = rng.range(0.28, 0.62);
        let h = rng.range(0.22, 0.62);
        let layer = if i % 3 == 0 {
            Layer::Steel
        } else {
            Layer::ConcreteDark
        };
        set.m(layer).cuboid(
            Vec3::new(cx - s, 0.0, cz - s * 0.8),
            Vec3::new(cx + s * 0.7, h, cz + s),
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
