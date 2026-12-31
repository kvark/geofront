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

/// How long the pointer may cross or rest on other tiles before the plan clears.
/// A short grace period lets the pointer travel from a destination to an Angel
/// across unreachable ground.
const TRANSIT_GRACE_SECS: f32 = 0.75;

#[derive(Clone, Debug)]
struct Plan {
    unit: u32,
    destination: IVec2,
    origin: IVec2,
    facing: Facing,
    move_left: i32,
    turn: u32,
    phase: TurnPhase,
}

/// Display-only planned destination shared by the MAGI panel and field preview.
///
/// Rule: hovering a reachable destination records it for the selected unit and
/// replaces any earlier plan. Hovering a living Angel keeps the plan. The plan
/// is cleared immediately when the selected unit changes, moves, turns, or
/// finishes acting; when the turn or phase changes; when the unit can no longer
/// reach the destination; and when the pointer hovers the selected unit itself.
/// Hovering any other non-reachable, non-target tile clears it after 0.75 s.
/// The pointer leaving the board (side panel or outside the window) keeps it.
#[derive(Default, Debug)]
pub struct PlannedMove {
    plan: Option<Plan>,
    away: f32,
    last_pointer: Option<Pos2>,
    wait_for_motion: bool,
}

pub enum PlanHover {
    /// The pointer is not over the battlefield, so it does not change the plan.
    Ignore,
    Tile(Option<IVec2>),
}

impl PlannedMove {
    pub fn clear(&mut self) {
        self.plan = None;
        self.away = 0.0;
        self.wait_for_motion = true;
    }

    fn invalidate(&mut self, mission: &Mission, selected: u32) {
        let Some(plan) = &self.plan else { return };
        let valid = mission.mech(selected).is_some_and(|u| {
            u.id == plan.unit
                && !u.destroyed
                && u.can_act()
                && u.team == Team::Player
                && u.position == plan.origin
                && u.facing == plan.facing
                && u.move_left == plan.move_left
                && mission.phase == TurnPhase::Player
                && mission.phase == plan.phase
                && mission.turn == plan.turn
                && !mission.is_won()
                && !mission.is_lost()
                && !path_to(mission, u, plan.destination).is_empty()
        });
        if !valid {
            self.clear();
        }
    }

    pub fn update(
        &mut self,
        mission: &Mission,
        selected: u32,
        pointer: Option<Pos2>,
        hover: PlanHover,
        dt: f32,
    ) {
        let was_invalidating = self.plan.is_some();
        self.invalidate(mission, selected);
        let invalidated = was_invalidating && self.plan.is_none();
        let moved = pointer != self.last_pointer;
        self.last_pointer = pointer;
        if invalidated {
            return;
        }
        if moved {
            self.wait_for_motion = false;
        }

        let PlanHover::Tile(tile) = hover else { return };
        let Some(unit) = mission
            .mech(selected)
            .filter(|u| !u.destroyed && u.team == Team::Player && u.can_act())
        else {
            return;
        };
        if mission.phase != TurnPhase::Player || mission.is_won() || mission.is_lost() {
            return;
        }

        if let Some(cell) = tile {
            if mission
                .living_mechs(Team::Enemy)
                .any(|e| e.position == cell)
            {
                self.away = 0.0;
                return;
            }
            if cell == unit.position {
                self.plan = None;
                self.away = 0.0;
                return;
            }
            if !path_to(mission, unit, cell).is_empty() {
                if self.wait_for_motion {
                    return;
                }
                self.plan = Some(Plan {
                    unit: selected,
                    destination: cell,
                    origin: unit.position,
                    facing: unit.facing,
                    move_left: unit.move_left,
                    turn: mission.turn,
                    phase: mission.phase,
                });
                self.away = 0.0;
                return;
            }
        }

        if self.plan.is_some() {
            self.away += dt.max(0.0);
            if self.away >= TRANSIT_GRACE_SECS {
                self.plan = None;
                self.away = 0.0;
            }
        }
    }

    pub fn destination(&self) -> Option<IVec2> {
        self.plan.as_ref().map(|p| p.destination)
    }

    pub fn stand(&self, mission: &Mission, unit: &Mech) -> (IVec2, Facing) {
        if let Some(plan) = self.plan.as_ref().filter(|p| p.unit == unit.id) {
            let path = path_to(mission, unit, plan.destination);
            if path.len() >= 2 {
                return (plan.destination, facing_after(&path, unit.facing));
            }
        }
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

/// Approximate screen bounds of every living unit, including its body and weapons.
fn unit_screen_footprints(
    mission: &Mission,
    project: &dyn Fn(Vec3) -> Option<Pos2>,
) -> Vec<Rect> {
    mission
        .mechs
        .iter()
        .filter(|m| !m.destroyed)
        .filter_map(|m| {
            let base = cell_to_world(m.position);
            let radius = CELL * 0.55;
            let mut points = Vec::new();
            for dx in [-radius, radius] {
                for dz in [-radius, radius] {
                    for height in [0.0, 6.0] {
                        if let Some(p) = project(base + Vec3::new(dx, height, dz)) {
                            points.push(p);
                        }
                    }
                }
            }
            (!points.is_empty()).then(|| Rect::from_points(&points))
        })
        .collect()
}

/// Place the planned-destination label beyond the facing arrow or around the
/// tile, choosing the nearest preferred spot that avoids units and HUD panels.
fn planned_label_rect(
    mission: &Mission,
    project: &dyn Fn(Vec3) -> Option<Pos2>,
    view: Rect,
    s: f32,
    stand: IVec2,
    facing: Facing,
    size: Vec2,
) -> Option<Rect> {
    let center = project(cell_to_world(stand) + Vec3::Y * 0.1)?;
    let d = facing.delta();
    let tip = project(
        cell_to_world(stand) + Vec3::new(d.x as f32, 0.2, d.y as f32) * (CELL * 0.7),
    );
    let mut candidates = Vec::new();
    let along = |origin: Pos2, dir: Vec2, gap: f32| {
        let extent = dir.x.abs() * size.x * 0.5 + dir.y.abs() * size.y * 0.5;
        Rect::from_center_size(origin + dir * (extent + gap), size)
    };
    if let Some(tip) = tip {
        let delta = tip - center;
        if delta.length_sq() > 0.01 {
            candidates.push(along(tip, delta.normalized(), 8.0 * s));
        }
    }
    if let Some(corners) = project_tile(project, stand) {
        let tile = Rect::from_points(&corners);
        candidates.push(Rect::from_center_size(
            Pos2::new(tile.center().x, tile.max.y + size.y * 0.5 + 6.0 * s),
            size,
        ));
        candidates.push(Rect::from_center_size(
            Pos2::new(tile.max.x + size.x * 0.5 + 6.0 * s, tile.center().y),
            size,
        ));
        candidates.push(Rect::from_center_size(
            Pos2::new(tile.min.x - size.x * 0.5 - 6.0 * s, tile.center().y),
            size,
        ));
        candidates.push(Rect::from_center_size(
            Pos2::new(tile.center().x, tile.min.y - size.y * 0.5 - 6.0 * s),
            size,
        ));
    }
    for ring in 1..=8 {
        let radius = (45.0 + 30.0 * ring as f32) * s;
        for step in 0..16 {
            let angle = step as f32 * std::f32::consts::TAU / 16.0;
            candidates.push(Rect::from_center_size(
                center + Vec2::new(angle.cos(), angle.sin()) * radius,
                size,
            ));
        }
    }

    let mut obstacles = unit_screen_footprints(mission, project);
    // MAGI panel and the gauges along the bottom of the battlefield.
    obstacles.push(Rect::from_min_size(view.min, Vec2::new(215.0, 155.0) * s));
    obstacles.push(Rect::from_min_max(
        Pos2::new(view.min.x, view.max.y - 135.0 * s),
        Pos2::new(view.min.x + 300.0 * s, view.max.y),
    ));
    let bounds = view.shrink(4.0);
    let mut best: Option<(f32, Rect)> = None;
    for rect in candidates {
        if !bounds.contains_rect(rect) {
            continue;
        }
        let overlap: f32 = obstacles
            .iter()
            .map(|o| {
                let i = rect.intersect(o.expand(3.0 * s));
                if i.width() > 0.0 && i.height() > 0.0 {
                    i.width() * i.height()
                } else {
                    0.0
                }
            })
            .sum();
        if overlap == 0.0 {
            return Some(rect);
        }
        if best.map_or(true, |(score, _)| overlap < score) {
            best = Some((overlap, rect));
        }
    }
    best.map(|(_, rect)| rect)
}

pub struct FeelView<'a> {
    pub mission: &'a Mission,
    pub selected: u32,
    pub hover: Option<IVec2>,
    pub plan: &'a PlannedMove,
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

    let hover_goal = feel
        .plan
        .destination()
        .filter(|c| reach.contains(c))
        .or_else(|| hover.filter(|c| *c == unit.position));
    let (stand, facing) = feel.plan.stand(mission, unit);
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
        if feel.plan.destination().is_some() {
            if let Some(at) = project(cell_to_world(stand) + Vec3::Y * 0.1) {
                let label = format!("PLANNED {}", facing.label());
                let galley = p.layout_no_wrap(
                    label,
                    FontId::monospace(11.0 * s),
                    Color32::from_rgb(255, 220, 130),
                );
                let size = galley.size() + Vec2::new(10.0, 4.0) * s;
                if let Some(rect) = planned_label_rect(mission, project, view, s, stand, facing, size) {
                let anchor = rect.clamp(at);
                p.line_segment(
                    [at, anchor],
                    Stroke::new(1.2 * s, AMBER),
                );
                p.rect_filled(rect, 3.0 * s, Color32::from_rgba_unmultiplied(20, 12, 4, 225));
                p.rect_stroke(rect, 3.0 * s, Stroke::new(1.2_f32, AMBER), egui::StrokeKind::Inside);
                p.galley(
                    rect.center() - galley.size() * 0.5,
                    galley,
                    Color32::from_rgb(255, 220, 130),
                );
                }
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
    } else if hover_goal.is_some() && hover == hover_goal {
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


    fn hover_tile(plan: &mut PlannedMove, mission: &Mission, selected: u32, cell: IVec2) {
        // A distinct pointer position represents moving onto the tile.
        let pointer = Pos2::new(cell.x as f32 * 10.0 + 1.0, cell.y as f32 * 10.0 + 1.0);
        plan.update(mission, selected, Some(pointer), PlanHover::Tile(Some(cell)), 0.1);
    }

    #[test]
    fn magi_and_card_use_remembered_destination_while_hovering_enemy() {
        let mission = Mission::new_skirmish();
        let unit = mission.mech(0).unwrap();
        let goal = IVec2::new(4, 3);
        assert!(reachable(&mission, unit).contains(&goal));
        let enemy = mission.mech(10).unwrap().position;
        let mut plan = PlannedMove::default();
        hover_tile(&mut plan, &mission, 0, goal);
        hover_tile(&mut plan, &mission, 0, enemy);
        assert_eq!(plan.destination(), Some(goal));

        let (from, facing) = plan.stand(&mission, unit);
        assert_eq!((from, facing), (goal, Facing::East));
        let card = preview_strike(&mission, 0, 10, from, facing).unwrap();
        let shared = mission.strike_outcome(0, 10, goal, Facing::East).unwrap();
        assert_eq!(card, shared);
        let v = super::super::votes(&mission, 0, 10, LimbKind::Torso, &plan);
        assert_eq!(v[0].line, "RANGE 1/4");
        assert_eq!(v[0].ok, Some(true));
        assert_eq!(v[2].line, format!("DMG {} · TORSO", card.damage.round() as u32));

        // A different facing changes the damage shown by both displays.
        let south = IVec2::new(3, 2);
        assert!(reachable(&mission, unit).contains(&south));
        hover_tile(&mut plan, &mission, 0, south);
        let path = path_to(&mission, unit, south);
        let south_facing = facing_after(&path, unit.facing);
        hover_tile(&mut plan, &mission, 0, enemy);
        let (from, facing) = plan.stand(&mission, unit);
        assert_eq!((from, facing), (south, south_facing));
        let card = preview_strike(&mission, 0, 10, from, facing).unwrap();
        assert!(card != mission.strike_outcome(0, 10, unit.position, unit.facing).unwrap());
        let v = super::super::votes(&mission, 0, 10, LimbKind::Torso, &plan);
        assert_eq!(v[0].line, "RANGE 3/4");
        assert_eq!(v[2].line, format!("DMG {} · TORSO", card.damage.round() as u32));

        // Mass is out of range from the current tile and in range from (3, 4).
        let current = PlannedMove::default();
        let v = super::super::votes(&mission, 0, 11, LimbKind::Torso, &current);
        assert_eq!(v[0].line, "RANGE 5/4");
        assert_eq!(v[0].ok, Some(false));
        hover_tile(&mut plan, &mission, 0, IVec2::new(3, 4));
        hover_tile(&mut plan, &mission, 0, mission.mech(11).unwrap().position);
        let (from, facing) = plan.stand(&mission, unit);
        assert_eq!(from, IVec2::new(3, 4));
        let card = preview_strike(&mission, 0, 11, from, facing).unwrap();
        assert_eq!(Some(card), mission.strike_outcome(0, 11, from, facing));
        let v = super::super::votes(&mission, 0, 11, LimbKind::Torso, &plan);
        assert_eq!(v[0].line, "RANGE 3/4");
        assert_eq!(v[0].ok, Some(true));
    }

    #[test]
    fn magi_and_card_fall_back_to_current_tile_without_a_plan() {
        let mission = Mission::new_skirmish();
        let mut plan = PlannedMove::default();
        let unit = mission.mech(0).unwrap();
        hover_tile(&mut plan, &mission, 0, IVec2::new(5, 3));
        assert_eq!(plan.destination(), None);

        hover_tile(&mut plan, &mission, 0, IVec2::new(3, 2));
        hover_tile(&mut plan, &mission, 0, unit.position);
        assert_eq!(plan.destination(), None);
        hover_tile(&mut plan, &mission, 0, IVec2::new(5, 3));

        let (from, facing) = plan.stand(&mission, unit);
        assert_eq!((from, facing), (unit.position, unit.facing));
        let card = preview_strike(&mission, 0, 10, from, facing).unwrap();
        let v = super::super::votes(&mission, 0, 10, LimbKind::Torso, &plan);
        assert_eq!(v[0].line, "RANGE 3/4");
        assert_eq!(v[2].line, format!("DMG {} · TORSO", card.damage.round() as u32));
    }

    #[test]
    fn planned_destination_clears_on_context_changes() {
        let base = Mission::new_skirmish();
        let goal = IVec2::new(4, 3);
        let enemy = IVec2::new(5, 3);
        let planned = |m: &Mission| {
            let mut p = PlannedMove::default();
            hover_tile(&mut p, m, 0, goal);
            assert_eq!(p.destination(), Some(goal));
            p
        };

        let mut p = planned(&base);
        hover_tile(&mut p, &base, 1, enemy);
        assert_eq!(p.destination(), None);

        let mut moved = Mission::new_skirmish();
        let mut p = planned(&moved);
        moved.apply_action(Action::Move { unit_id: 0, to: IVec2::new(3, 3) }).unwrap();
        hover_tile(&mut p, &moved, 0, enemy);
        assert_eq!(p.destination(), None);

        let mut m = Mission::new_skirmish();
        let mut p = planned(&m);
        m.phase = TurnPhase::Enemy;
        hover_tile(&mut p, &m, 0, enemy);
        assert_eq!(p.destination(), None);

        let mut m = Mission::new_skirmish();
        let mut p = planned(&m);
        m.turn += 1;
        hover_tile(&mut p, &m, 0, enemy);
        assert_eq!(p.destination(), None);

        // Crossing another tile briefly keeps the plan; resting there clears it.
        let mut p = planned(&base);
        let other = IVec2::new(7, 7);
        hover_tile(&mut p, &base, 0, other);
        assert_eq!(p.destination(), Some(goal));
        hover_tile(&mut p, &base, 0, enemy);
        assert_eq!(p.destination(), Some(goal));
        let pointer = Pos2::new(200.0, 200.0);
        p.update(&base, 0, Some(pointer), PlanHover::Tile(Some(other)), 0.8);
        assert_eq!(p.destination(), None);
    }

    #[test]
    fn cleared_plan_waits_for_pointer_motion() {
        let mut mission = Mission::new_skirmish();
        let mut p = PlannedMove::default();
        let goal = IVec2::new(4, 3);
        hover_tile(&mut p, &mission, 0, goal);
        mission.turn += 1;
        let pointer = p.last_pointer;
        p.update(&mission, 0, pointer, PlanHover::Tile(Some(goal)), 0.1);
        p.update(&mission, 0, pointer, PlanHover::Tile(Some(goal)), 0.1);
        assert_eq!(p.destination(), None);
        let moved = Some(Pos2::new(300.0, 300.0));
        p.update(&mission, 0, moved, PlanHover::Tile(Some(goal)), 0.1);
        assert_eq!(p.destination(), Some(goal));
    }

    #[test]
    fn magi_follows_hovered_angel_and_falls_back_to_selected_target() {
        let mut mission = Mission::new_skirmish();
        let selected = 10;
        let mut plan = PlannedMove::default();
        let goal = IVec2::new(3, 4);
        hover_tile(&mut plan, &mission, 0, goal);
        let mass = mission.mech(11).unwrap().position;
        hover_tile(&mut plan, &mission, 0, mass);

        let target = super::super::magi_target(&mission, selected, Some(mass));
        assert_eq!(target, 11);
        assert_eq!(super::super::magi_target_name(&mission, target), "TARGET  MASS");
        let v = super::super::votes(&mission, 0, target, LimbKind::Torso, &plan);
        assert_eq!(v[0].line, "RANGE 3/4");
        assert_eq!(v[0].ok, Some(true));
        assert_eq!(v[2].ok, Some(false));
        assert_eq!(v[2].line, "AT 2/2 · NEUTRALIZE");

        // Without an AT Field, MAGI damage matches the shared strike outcome.
        mission.mech_mut(11).unwrap().at_field = 0;
        let unit = mission.mech(0).unwrap();
        let (from, facing) = plan.stand(&mission, unit);
        let outcome = mission.strike_outcome(0, 11, from, facing).unwrap();
        let v = super::super::votes(&mission, 0, target, LimbKind::Torso, &plan);
        assert_eq!(v[2].line, format!("DMG {} · TORSO", outcome.damage.round() as u32));
        assert_eq!(v[2].ok, Some(true));

        // With no plan, the hovered Angel is evaluated from the current tile.
        let current = PlannedMove::default();
        let v = super::super::votes(&mission, 0, target, LimbKind::Torso, &current);
        assert_eq!(v[0].line, "RANGE 5/4");
        assert_eq!(v[0].ok, Some(false));
        let unit = mission.mech(0).unwrap();
        let outcome = mission
            .strike_outcome(0, 11, unit.position, unit.facing)
            .unwrap();
        assert_eq!(v[2].line, format!("DMG {} · TORSO", outcome.damage.round() as u32));

        for hover in [None, Some(goal), Some(IVec2::new(2, 4))] {
            let target = super::super::magi_target(&mission, selected, hover);
            assert_eq!(target, selected);
            assert_eq!(
                super::super::magi_target_name(&mission, target),
                "TARGET  SPLINTER"
            );
        }
        let v = super::super::votes(&mission, 0, selected, LimbKind::Torso, &current);
        assert_eq!(v[0].line, "RANGE 3/4");

        mission.mech_mut(11).unwrap().destroyed = true;
        assert_eq!(super::super::magi_target(&mission, selected, Some(mass)), selected);
    }

    #[test]
    fn planned_label_avoids_unit_footprints_and_stays_in_view() {
        let mission = Mission::new_skirmish();
        let project = |w: Vec3| Some(Pos2::new(370.0 + w.x * 30.0, 450.0 + w.z * 15.0 - w.y * 35.0));
        let view = Rect::from_min_size(Pos2::ZERO, Vec2::new(740.0, 800.0));
        let stand = IVec2::new(3, 4);
        let size = Vec2::new(90.0, 20.0);
        let rect = planned_label_rect(&mission, &project, view, 1.0, stand, Facing::East, size)
            .expect("label position");
        assert!(view.contains_rect(rect));
        for footprint in unit_screen_footprints(&mission, &project) {
            assert!(!rect.intersects(footprint));
        }
    }

    #[test]
    fn casper_asks_to_neutralize_a_blocking_at_field() {
        let mut mission = Mission::new_skirmish();
        let plan = PlannedMove::default();
        let outcome = {
            let unit = mission.mech(0).unwrap();
            mission.strike_outcome(0, 11, unit.position, unit.facing).unwrap()
        };
        assert!(outcome.blocked);
        assert_eq!(outcome.hit_chance, 0.0);

        let v = super::super::votes(&mission, 0, 11, LimbKind::Torso, &plan);
        assert_eq!(v[2].name, "CASPER");
        assert_eq!(v[2].ok, Some(false));
        assert_eq!(v[2].line, "AT 2/2 · NEUTRALIZE");

        mission.mech_mut(11).unwrap().at_field = 1;
        let v = super::super::votes(&mission, 0, 11, LimbKind::Torso, &plan);
        assert_eq!(v[2].ok, Some(false));
        assert_eq!(v[2].line, "AT 1/2 · NEUTRALIZE");

        mission.mech_mut(11).unwrap().at_field = 0;
        let v = super::super::votes(&mission, 0, 11, LimbKind::Torso, &plan);
        assert_eq!(v[2].ok, Some(true));
        assert!(v[2].line.starts_with("DMG "));
        assert_eq!(v.iter().filter(|vote| vote.ok == Some(true)).count(), 2);
    }

}
