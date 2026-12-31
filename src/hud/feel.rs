//! Battle feel overlays: move preview, attack preview, and per-unit turn
//! markers. Presentation only; reads the mission and never changes it.

use crate::combat::{Grid, Mission, TurnPhase};
use crate::render::{cell_to_world, CELL};
use crate::units::{Facing, Mech, Team};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};
use glam::{IVec2, Quat, Vec3};
use std::collections::{HashMap, VecDeque};

const CYAN: Color32 = Color32::from_rgb(90, 220, 255);
const AMBER: Color32 = Color32::from_rgb(255, 176, 64);
const RED: Color32 = Color32::from_rgb(255, 86, 64);

/// Shortest orthogonal path from the unit to goal, including both ends.
/// Empty when the goal is not reachable with the remaining MP.
pub fn path_to(mission: &Mission, unit: &Mech, goal: IVec2) -> Vec<IVec2> {
    if goal == unit.position {
        return vec![unit.position];
    }
    if !unit.can_move() {
        return Vec::new();
    }
    if !mission.grid.in_bounds(goal) || mission.occupied(goal, Some(unit.id)) {
        return Vec::new();
    }
    let mut prev: HashMap<(i32, i32), IVec2> = HashMap::new();
    let mut dist: HashMap<(i32, i32), i32> = HashMap::new();
    let mut q = VecDeque::new();
    let start = unit.position;
    dist.insert((start.x, start.y), 0);
    q.push_back(start);
    let dirs = [Facing::North, Facing::East, Facing::South, Facing::West];
    while let Some(cur) = q.pop_front() {
        let d = dist[&(cur.x, cur.y)];
        if d >= unit.move_left {
            continue;
        }
        for dir in dirs {
            let next = cur + dir.delta();
            if !mission.grid.in_bounds(next) || mission.occupied(next, Some(unit.id)) {
                continue;
            }
            let key = (next.x, next.y);
            if dist.contains_key(&key) {
                continue;
            }
            dist.insert(key, d + 1);
            prev.insert(key, cur);
            if next == goal {
                let mut path = vec![goal];
                let mut walk = goal;
                while walk != start {
                    walk = prev[&(walk.x, walk.y)];
                    path.push(walk);
                }
                path.reverse();
                return path;
            }
            q.push_back(next);
        }
    }
    Vec::new()
}

/// Tiles the unit can reach with its remaining MP, excluding its own tile.
pub fn reachable(mission: &Mission, unit: &Mech) -> Vec<IVec2> {
    let mut out = Vec::new();
    if !unit.can_move() {
        return out;
    }
    for y in 0..mission.grid.height {
        for x in 0..mission.grid.width {
            let p = IVec2::new(x, y);
            if p != unit.position && !path_to(mission, unit, p).is_empty() {
                out.push(p);
            }
        }
    }
    out
}

/// Facing after walking path. The last step sets it; staying put keeps facing.
pub fn facing_after(path: &[IVec2], current: Facing) -> Facing {
    if path.len() < 2 {
        return current;
    }
    let a = path[path.len() - 2];
    let b = path[path.len() - 1];
    Facing::from_delta(b - a).unwrap_or(current)
}

/// Enemies the attacker could hit from from, using its attack range.
pub fn targets_from(mission: &Mission, attacker: &Mech, from: IVec2) -> Vec<u32> {
    let range = attacker.attack_range();
    mission
        .living_mechs(Team::Enemy)
        .filter(|e| Grid::manhattan(from, e.position) <= range)
        .map(|e| e.id)
        .collect()
}

/// Read-only strike preview. Uses the shared combat calculation.
pub fn preview_strike(
    mission: &Mission,
    attacker_id: u32,
    target_id: u32,
    from: IVec2,
    facing: Facing,
) -> Option<crate::combat::StrikeOutcome> {
    let attacker = mission.mech(attacker_id)?;
    let target = mission.mech(target_id)?;
    if attacker.destroyed || target.destroyed || !attacker.can_act() {
        return None;
    }
    if attacker.team == target.team {
        return None;
    }
    let dist = Grid::manhattan(from, target.position);
    if dist > attacker.attack_range() {
        return None;
    }
    mission.strike_outcome(attacker_id, target_id, from, facing)
}

/// Stand and facing used by the attack preview.
/// A hovered reachable destination, or the unit's own tile, is the planned stand
/// and uses the facing after that path. Otherwise the current tile and facing.
pub fn preview_stand(
    mission: &Mission,
    unit: &Mech,
    hover: Option<IVec2>,
) -> (IVec2, Facing) {
    let reach = reachable(mission, unit);
    let hover_goal = hover.filter(|c| reach.contains(c) || *c == unit.position);
    if let Some(goal) = hover_goal {
        let path = path_to(mission, unit, goal);
        (goal, facing_after(&path, unit.facing))
    } else {
        (unit.position, unit.facing)
    }
}

/// Ground cell under a screen point, or none if the ray misses the board.
pub fn pick_cell(
    eye: Vec3,
    q: Quat,
    fov_y: f32,
    screen: Rect,
    cursor: Pos2,
    grid: &Grid,
) -> Option<IVec2> {
    let fwd = q * -Vec3::Z;
    let up = q * Vec3::Y;
    let right = fwd.cross(up);
    let aspect = screen.width() / screen.height().max(1.0);
    let half = (fov_y * 0.5).tan();
    let ndc_x = ((cursor.x - screen.min.x) / screen.width().max(1.0)) * 2.0 - 1.0;
    let ndc_y = 1.0 - ((cursor.y - screen.min.y) / screen.height().max(1.0)) * 2.0;
    let dir = (fwd + right * (ndc_x * half * aspect) + up * (ndc_y * half)).normalize_or_zero();
    if dir.y.abs() < 1e-4 {
        return None;
    }
    let t = -eye.y / dir.y;
    if t <= 0.0 {
        return None;
    }
    let hit = eye + dir * t;
    let cell = IVec2::new((hit.x / CELL).round() as i32, (hit.z / CELL).round() as i32);
    grid.in_bounds(cell).then_some(cell)
}

/// Cell under the cursor. A unit's body stands above its tile, so a cursor on
/// the model is matched to that unit before the ground-plane cell behind it.
pub fn pick_hover(
    eye: Vec3,
    q: Quat,
    fov_y: f32,
    screen: Rect,
    cursor: Pos2,
    mission: &Mission,
    project: &dyn Fn(Vec3) -> Option<Pos2>,
) -> Option<IVec2> {
    let mut best: Option<(f32, IVec2)> = None;
    for m in mission.living_mechs(Team::Player).chain(mission.living_mechs(Team::Enemy)) {
        for h in [0.8_f32, 2.2, 3.6, 5.0] {
            let Some(at) = project(cell_to_world(m.position) + Vec3::Y * h) else {
                continue;
            };
            let d = at.distance(cursor);
            if d < 42.0 && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, m.position));
            }
        }
    }
    best.map(|(_, cell)| cell)
        .or_else(|| pick_cell(eye, q, fov_y, screen, cursor, &mission.grid))
}

fn tile_corners(cell: IVec2) -> [Vec3; 4] {
    let c = cell_to_world(cell);
    let h = CELL * 0.46;
    [
        c + Vec3::new(-h, 0.05, -h),
        c + Vec3::new(h, 0.05, -h),
        c + Vec3::new(h, 0.05, h),
        c + Vec3::new(-h, 0.05, h),
    ]
}

fn project_tile(project: &dyn Fn(Vec3) -> Option<Pos2>, cell: IVec2) -> Option<Vec<Pos2>> {
    let mut pts = Vec::with_capacity(4);
    for p in tile_corners(cell) {
        pts.push(project(p)?);
    }
    Some(pts)
}

fn fill_tile(p: &Painter, pts: &[Pos2], fill: Color32, stroke: Color32) {
    p.add(Shape::convex_polygon(
        pts.to_vec(),
        fill,
        Stroke::new(1.6_f32, stroke),
    ));
}

pub struct FeelView<'a> {
    pub mission: &'a Mission,
    pub selected: u32,
    pub hover: Option<IVec2>,
    pub limb_label: &'a str,
}

pub fn draw_field(
    p: &Painter,
    view: Rect,
    s: f32,
    project: &dyn Fn(Vec3) -> Option<Pos2>,
    feel: &FeelView<'_>,
) {
    let mission = feel.mission;
    if mission.phase != TurnPhase::Player || mission.is_won() || mission.is_lost() {
        return;
    }
    let Some(unit) = mission
        .mech(feel.selected)
        .filter(|m| !m.destroyed && m.team == Team::Player)
    else {
        draw_markers(p, s, project, mission);
        return;
    };

    let reach = reachable(mission, unit);
    for cell in &reach {
        if let Some(pts) = project_tile(project, *cell) {
            fill_tile(
                p,
                &pts,
                Color32::from_rgba_unmultiplied(40, 180, 220, 55),
                Color32::from_rgba_unmultiplied(120, 230, 255, 180),
            );
        }
    }

    let hover = feel.hover.filter(|c| mission.grid.in_bounds(*c));
    let hovered_enemy = hover.and_then(|c| {
        mission
            .living_mechs(Team::Enemy)
            .find(|e| e.position == c)
            .map(|e| e.id)
    });

    let hover_goal = hover.filter(|c| reach.contains(c) || *c == unit.position);
    let (stand, facing) = preview_stand(mission, unit, hover);
    let path = if hover_goal.is_some() {
        path_to(mission, unit, stand)
    } else {
        vec![unit.position]
    };

    if path.len() >= 2 {
        let mut pts = Vec::new();
        for cell in &path {
            if let Some(at) = project(cell_to_world(*cell) + Vec3::Y * 0.08) {
                pts.push(at);
            }
        }
        if pts.len() >= 2 {
            p.add(Shape::line(pts, Stroke::new(3.0 * s, AMBER)));
        }
    }

    if hover_goal.is_some() {
        if let Some(pts) = project_tile(project, stand) {
            fill_tile(
                p,
                &pts,
                Color32::from_rgba_unmultiplied(255, 190, 70, 70),
                AMBER,
            );
        }
        if let Some(origin) = project(cell_to_world(stand) + Vec3::Y * 0.2) {
            let d = facing.delta();
            let tip_w = cell_to_world(stand) + Vec3::new(d.x as f32, 0.2, d.y as f32) * (CELL * 0.7);
            if let Some(tip) = project(tip_w) {
                p.line_segment(
                    [origin, tip],
                    Stroke::new(2.4 * s, Color32::from_rgb(255, 236, 150)),
                );
                let dir = (tip - origin).normalized();
                let side = Vec2::new(-dir.y, dir.x);
                let head = vec![
                    tip,
                    tip - dir * 10.0 * s + side * 5.0 * s,
                    tip - dir * 10.0 * s - side * 5.0 * s,
                ];
                p.add(Shape::convex_polygon(
                    head,
                    Color32::from_rgb(255, 236, 150),
                    Stroke::NONE,
                ));
            }
        }
    }

    let range = unit.attack_range();
    for y in 0..mission.grid.height {
        for x in 0..mission.grid.width {
            let cell = IVec2::new(x, y);
            let dist = Grid::manhattan(stand, cell);
            if dist == 0 || dist > range {
                continue;
            }
            if reach.contains(&cell) && hover_goal.is_none() {
                continue;
            }
            if let Some(pts) = project_tile(project, cell) {
                let edge = dist == range;
                fill_tile(
                    p,
                    &pts,
                    Color32::from_rgba_unmultiplied(255, 90, 60, if edge { 28 } else { 12 }),
                    Color32::from_rgba_unmultiplied(255, 120, 80, if edge { 170 } else { 50 }),
                );
            }
        }
    }

    let hittable = targets_from(mission, unit, stand);
    for id in &hittable {
        if let Some(enemy) = mission.mech(*id) {
            if let Some(pts) = project_tile(project, enemy.position) {
                fill_tile(
                    p,
                    &pts,
                    Color32::from_rgba_unmultiplied(255, 60, 40, 70),
                    RED,
                );
            }
            if let Some(at) = project(cell_to_world(enemy.position) + Vec3::Y * 4.6) {
                if view.contains(at) {
                    p.text(
                        at,
                        Align2::CENTER_BOTTOM,
                        "IN RANGE",
                        FontId::monospace(11.0 * s),
                        RED,
                    );
                }
            }
        }
    }

    if let Some(tid) = hovered_enemy {
        if let Some(preview) = preview_strike(mission, unit.id, tid, stand, facing) {
            draw_attack_card(p, view, s, project, mission, tid, &preview, feel.limb_label);
        }
    } else if hover_goal.is_some() {
        for tid in &hittable {
            if let Some(preview) = preview_strike(mission, unit.id, *tid, stand, facing) {
                draw_attack_card(p, view, s, project, mission, *tid, &preview, feel.limb_label);
            }
        }
    }

    draw_markers(p, s, project, mission);
    let all_acted = mission.living_mechs(Team::Player).all(|m| m.acted);
    if all_acted {
        let label = "ALL UNITS ACTED  -  END TURN";
        let pos = Pos2::new(view.center().x, view.min.y + view.height() * 0.62);
        let galley = p.layout_no_wrap(label.to_owned(), FontId::proportional(18.0 * s), AMBER);
        let rect = Rect::from_center_size(pos, galley.size() + Vec2::new(22.0, 10.0) * s);
        p.rect_filled(rect, 3.0 * s, Color32::from_rgba_unmultiplied(12, 8, 4, 210));
        p.rect_stroke(
            rect,
            3.0 * s,
            Stroke::new(1.5_f32, AMBER),
            egui::StrokeKind::Inside,
        );
        p.galley(rect.center() - galley.size() * 0.5, galley, AMBER);
    }
}

fn draw_attack_card(
    p: &Painter,
    view: Rect,
    s: f32,
    project: &dyn Fn(Vec3) -> Option<Pos2>,
    mission: &Mission,
    target_id: u32,
    preview: &crate::combat::StrikeOutcome,
    limb: &str,
) {
    let Some(target) = mission.mech(target_id) else {
        return;
    };
    let Some(anchor) = project(cell_to_world(target.position) + Vec3::Y * 5.6) else {
        return;
    };
    let hit = if preview.blocked {
        "HIT 0%  AT FIELD".to_owned()
    } else if preview.refused {
        "HIT 0%  REFUSE".to_owned()
    } else {
        format!("HIT {:.0}%", preview.hit_chance * 100.0)
    };
    let shown = if preview.blocked || preview.refused {
        0
    } else {
        preview.damage.round() as u32
    };
    let dmg = format!("DMG {shown}");
    let crit = if preview.crit {
        format!("CRIT {:.0}% YES", preview.crit_chance * 100.0)
    } else {
        format!("CRIT {:.0}%", preview.crit_chance * 100.0)
    };
    let lines = [
        format!("{}  {}", target.name.to_uppercase(), limb),
        hit,
        format!("{dmg}   {crit}"),
    ];
    let mut width: f32 = 0.0;
    let galleys: Vec<_> = lines
        .iter()
        .map(|line| {
            let g = p.layout_no_wrap(line.clone(), FontId::monospace(13.0 * s), Color32::WHITE);
            width = width.max(g.size().x);
            g
        })
        .collect();
    let height = galleys.iter().map(|g| g.size().y).sum::<f32>() + 12.0 * s;
    let mut rect = Rect::from_min_size(
        Pos2::new(anchor.x - width * 0.5 - 8.0 * s, anchor.y - height - 6.0 * s),
        Vec2::new(width + 16.0 * s, height),
    );
    if rect.min.x < view.min.x + 6.0 {
        rect = rect.translate(Vec2::new(view.min.x + 6.0 - rect.min.x, 0.0));
    }
    if rect.max.x > view.max.x - 6.0 {
        rect = rect.translate(Vec2::new(view.max.x - 6.0 - rect.max.x, 0.0));
    }
    // Keep the card below the MAGI vote panel in the top-left of the view.
    let top = view.min.y + 168.0 * s;
    if rect.min.y < top {
        rect = rect.translate(Vec2::new(0.0, top - rect.min.y));
    }
    p.rect_filled(rect, 3.0 * s, Color32::from_rgba_unmultiplied(10, 6, 8, 220));
    p.rect_stroke(
        rect,
        3.0 * s,
        Stroke::new(1.6_f32, RED),
        egui::StrokeKind::Inside,
    );
    let mut y = rect.min.y + 6.0 * s;
    for g in galleys {
        let x = rect.center().x - g.size().x * 0.5;
        let h = g.size().y;
        p.galley(Pos2::new(x, y), g, Color32::WHITE);
        y += h;
    }
}

fn draw_markers(p: &Painter, s: f32, project: &dyn Fn(Vec3) -> Option<Pos2>, mission: &Mission) {
    for m in mission.living_mechs(Team::Player) {
        let label = if m.acted {
            "ACTED"
        } else if m.can_move() {
            "CAN MOVE/ATTACK"
        } else if m.can_act() {
            "CAN ATTACK"
        } else {
            "ACTED"
        };
        let Some(at) = project(cell_to_world(m.position) + Vec3::Y * 3.4) else {
            continue;
        };
        let col = if m.acted {
            Color32::from_rgb(170, 170, 180)
        } else {
            CYAN
        };
        let galley = p.layout_no_wrap(label.to_owned(), FontId::monospace(10.0 * s), col);
        let mut rect = Rect::from_center_size(at + Vec2::new(0.0, 16.0 * s), galley.size() + Vec2::new(8.0, 3.0) * s);
        let view = p.clip_rect();
        if rect.min.x < view.min.x + 4.0 {
            rect = rect.translate(Vec2::new(view.min.x + 4.0 - rect.min.x, 0.0));
        }
        if rect.max.x > view.max.x - 4.0 {
            rect = rect.translate(Vec2::new(view.max.x - 4.0 - rect.max.x, 0.0));
        }
        p.rect_filled(rect, 2.0 * s, Color32::from_rgba_unmultiplied(6, 8, 12, 190));
        p.galley(rect.center() - galley.size() * 0.5, galley, col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::Action;
    use crate::units::LimbKind;

    #[test]
    fn reachable_tiles_respect_remaining_mp_and_blockers() {
        let mut mission = Mission::new_skirmish();
        let unit_id = 0;
        let move_left = mission.mech(unit_id).unwrap().move_left;
        let tiles = reachable(&mission, mission.mech(unit_id).unwrap());
        assert!(!tiles.is_empty());
        for t in &tiles {
            let path = path_to(&mission, mission.mech(unit_id).unwrap(), *t);
            assert!(path.len() >= 2);
            assert!((path.len() as i32 - 1) <= move_left);
            assert!(!mission.occupied(*t, Some(unit_id)));
        }
        mission.mech_mut(unit_id).unwrap().move_left = 0;
        assert!(reachable(&mission, mission.mech(unit_id).unwrap()).is_empty());
    }

    #[test]
    fn path_sets_facing_from_the_last_step() {
        let mission = Mission::new_skirmish();
        let unit = mission.mech(0).unwrap();
        let start = unit.position;
        let facing = unit.facing;
        let goal = start + Facing::East.delta();
        if mission.grid.in_bounds(goal) && !mission.occupied(goal, Some(unit.id)) {
            let path = path_to(&mission, unit, goal);
            assert_eq!(path.first().copied(), Some(start));
            assert_eq!(path.last().copied(), Some(goal));
            assert_eq!(facing_after(&path, facing), Facing::East);
        }
        assert_eq!(facing_after(&[start], Facing::South), Facing::South);
    }

    #[test]
    fn strike_preview_matches_a_real_attack_without_mutating() {
        let mut mission = Mission::new_skirmish();
        let attacker = mission.mech(0).unwrap();
        let attacker_id = attacker.id;
        let from = attacker.position;
        let facing = attacker.facing;
        let target_id = 10;
        let preview = preview_strike(&mission, attacker_id, target_id, from, facing);
        let field_before = mission.mech(target_id).unwrap().at_field;
        let hp_before = mission.mech(target_id).unwrap().total_hp().0;
        let Some(preview) = preview else {
            panic!("opening skirmish should allow a strike preview");
        };
        let field_after_preview = mission.mech(target_id).unwrap().at_field;
        assert_eq!(field_before, field_after_preview);
        let _ = mission.apply_action(Action::Attack {
            attacker_id,
            target_id,
            limb: LimbKind::Torso,
        });
        let target = mission.mech(target_id).unwrap();
        if preview.blocked {
            assert_eq!(target.at_field + 1, field_before);
            assert!((target.total_hp().0 - hp_before).abs() < 0.01);
            assert_eq!(preview.hit_chance, 0.0);
        } else if !preview.refused {
            let dealt = (hp_before - target.total_hp().0).round() as u32;
            assert_eq!(dealt, preview.damage.round() as u32);
        }
        let shared = Mission::new_skirmish()
            .strike_outcome(attacker_id, target_id, from, facing)
            .expect("shared strike outcome");
        assert_eq!(shared.blocked, preview.blocked);
        assert_eq!(shared.damage, preview.damage);
        assert_eq!(shared.hit_chance, preview.hit_chance);
        assert_eq!(shared.crit, preview.crit);
    }

    #[test]
    fn targets_from_a_tile_use_attack_range() {
        let mission = Mission::new_skirmish();
        let unit = mission.mech(0).unwrap();
        let here = targets_from(&mission, unit, unit.position);
        for id in here {
            let enemy = mission.mech(id).unwrap();
            assert!(Grid::manhattan(unit.position, enemy.position) <= unit.attack_range());
        }
        assert!(targets_from(&mission, unit, IVec2::new(-20, -20)).is_empty());
    }

    #[test]
    fn attack_preview_uses_hovered_destination_and_facing() {
        let mission = Mission::new_skirmish();
        let unit = mission.mech(0).unwrap();
        let (stand, facing) = preview_stand(&mission, unit, None);
        assert_eq!(stand, unit.position);
        assert_eq!(facing, unit.facing);

        let tiles = reachable(&mission, unit);
        let goal = *tiles.first().expect("opening unit can move");
        let path = path_to(&mission, unit, goal);
        let planned_facing = facing_after(&path, unit.facing);
        let (stand, facing) = preview_stand(&mission, unit, Some(goal));
        assert_eq!(stand, goal);
        assert_eq!(facing, planned_facing);

        let enemy = mission
            .living_mechs(Team::Enemy)
            .next()
            .unwrap()
            .position;
        let (stand, facing) = preview_stand(&mission, unit, Some(enemy));
        assert_eq!(stand, unit.position);
        assert_eq!(facing, unit.facing);

        for id in targets_from(&mission, unit, goal) {
            let preview = preview_strike(&mission, unit.id, id, goal, planned_facing);
            let shared = mission.strike_outcome(unit.id, id, goal, planned_facing);
            assert_eq!(preview, shared);
            assert!(preview.is_some());
        }
    }
}
