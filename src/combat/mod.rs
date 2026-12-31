//! Turn manager, actions, telegraphs (optional), external support requests.

use crate::characters::{PilotDramaKind, PilotHudFlash, drama_line};
use crate::units::{
    AlienKind, Facing, HEAVY_LIMB_RATIO, LimbKind, Mech, Pilot, SYNC_CRIT_MULT, SyncBand, Team,
};
use glam::IVec2;

/// Read-only result of one strike, from the attacker's stand and facing.
#[derive(Clone, Debug, PartialEq)]
pub struct StrikeOutcome {
    /// Damage before AT Field absorption, as computed for resolution.
    pub damage: f32,
    /// Chance the order is carried out and is not absorbed, 0..1.
    pub hit_chance: f32,
    pub blocked: bool,
    pub crit: bool,
    pub crit_chance: f32,
    pub refused: bool,
    pub core_strike: bool,
    pub core_pilot_name: String,
    pub sync_tag: String,
}

#[derive(Debug)]
pub struct Grid {
    pub width: i32,
    pub height: i32,
}

impl Grid {
    pub fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }

    pub fn in_bounds(&self, pos: IVec2) -> bool {
        pos.x >= 0 && pos.y >= 0 && pos.x < self.width && pos.y < self.height
    }

    pub fn manhattan(a: IVec2, b: IVec2) -> i32 {
        (a.x - b.x).abs() + (a.y - b.y).abs()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnPhase {
    Player,
    Enemy,
}

#[derive(Debug, Clone)]
pub enum Action {
    /// One orthogonal step.
    Move {
        unit_id: u32,
        to: IVec2,
    },
    Rotate {
        unit_id: u32,
        facing: Facing,
    },
    Attack {
        attacker_id: u32,
        target_id: u32,
        limb: LimbKind,
    },
    Wait {
        unit_id: u32,
    },
}

/// Outcome of a legal order. `Skipped` is a pilot refuse (unit locks up).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyResult {
    Done,
    Skipped,
}

/// One-shot presentation hooks drained by the battle view after `apply_action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatFx {
    /// Cyan AT Field deflect on the target (no limb damage).
    AtFieldAbsorb { target_id: u32 },
    /// Last charge spent — field shatters.
    AtFieldBreak { target_id: u32 },
    /// Pilot psychology beat (stress spike / refuse / steady) for HUD flash.
    PilotDrama { unit_id: u32, kind: PilotDramaKind },
    /// High-sync pilot read an Angel core / weak point.
    CoreFlash { target_id: u32 },
    /// High-sync strike cracked a visible Angel core (sharper FX).
    CoreCrack { target_id: u32 },
    /// A strike is about to land (attack cut-in / camera push-in).
    Strike {
        attacker_id: u32,
        target_id: u32,
        limb: LimbKind,
    },
    /// What a strike did (damage numbers / result card). There is no miss
    /// roll: an AT Field absorb is the "blocked" outcome.
    Result {
        attacker_id: u32,
        target_id: u32,
        limb: LimbKind,
        dmg: u32,
        absorbed: bool,
        field_broke: bool,
        crit: bool,
        core: bool,
        destroyed: bool,
        /// Hit limb's health before / after, percent.
        limb_before: u8,
        limb_after: u8,
        /// Pilot sync before / after, percent (the target's pilot if it has
        /// one, else the attacker's).
        sync_before: u8,
        sync_after: u8,
    },
}

#[derive(Debug)]
pub struct Mission {
    pub grid: Grid,
    pub mechs: Vec<Mech>,
    pub pilots: Vec<Pilot>,
    pub phase: TurnPhase,
    pub turn: u32,
    pub city_hp: f32,
    pub log: Vec<String>,
    /// Enemy actions still to play out (one at a time for presentation).
    pub enemy_queue: Vec<Action>,
    /// Presentation FX produced by the last applied action(s).
    pub pending_fx: Vec<CombatFx>,
    /// Last pilot drama beat for a short HUD flash.
    pub pilot_flash: Option<PilotHudFlash>,
}

impl Mission {
    pub fn new_skirmish() -> Self {
        let grid = Grid::new(8, 8);
        // Opening distances keep smoke/tests able to connect: Splinter (range 5)
        // and Mass (range 2) sit on the east side facing player mechs.
        let mut mechs = vec![
            Mech::new_player(0, "Coil", IVec2::new(2, 3)),
            Mech::new_player(1, "Bastion", IVec2::new(2, 4)),
            Mech::new_alien(10, AlienKind::Splinter, IVec2::new(5, 3)),
            Mech::new_alien(11, AlienKind::Mass, IVec2::new(5, 5)),
        ];
        let pilots = vec![Pilot::new(0, "Nori"), Pilot::new(1, "Vesper")];
        mechs[0].pilot_id = Some(0);
        mechs[1].pilot_id = Some(1);

        let mut s = Self {
            grid,
            mechs,
            pilots,
            phase: TurnPhase::Player,
            turn: 1,
            city_hp: 100.0,
            log: vec!["Mission start: defend the city block.".into()],
            enemy_queue: Vec::new(),
            pending_fx: Vec::new(),
            pilot_flash: None,
        };
        // Default pilots are mid-sync — no-op unless a later setup raises sync.
        s.maybe_core_telegraph();
        s
    }

    /// Drain presentation FX produced since the last call.
    pub fn take_fx(&mut self) -> Vec<CombatFx> {
        std::mem::take(&mut self.pending_fx)
    }

    pub fn living_mechs(&self, team: Team) -> impl Iterator<Item = &Mech> {
        self.mechs
            .iter()
            .filter(move |m| m.team == team && !m.destroyed)
    }

    pub fn mech_mut(&mut self, id: u32) -> Option<&mut Mech> {
        self.mechs.iter_mut().find(|m| m.id == id)
    }

    pub fn mech(&self, id: u32) -> Option<&Mech> {
        self.mechs.iter().find(|m| m.id == id)
    }

    pub fn pilot(&self, id: u32) -> Option<&Pilot> {
        self.pilots.iter().find(|p| p.id == id)
    }

    pub fn pilot_mut(&mut self, id: u32) -> Option<&mut Pilot> {
        self.pilots.iter_mut().find(|p| p.id == id)
    }

    pub fn is_won(&self) -> bool {
        self.living_mechs(Team::Enemy).count() == 0
    }

    pub fn is_lost(&self) -> bool {
        self.living_mechs(Team::Player).count() == 0 || self.city_hp <= 0.0
    }

    pub fn occupied(&self, pos: IVec2, ignore_id: Option<u32>) -> bool {
        self.mechs
            .iter()
            .any(|m| !m.destroyed && m.position == pos && Some(m.id) != ignore_id)
    }

    fn team_of(&self, id: u32) -> Option<Team> {
        self.mech(id).map(|m| m.team)
    }

    fn phase_allows(&self, team: Team) -> bool {
        match self.phase {
            TurnPhase::Player => matches!(team, Team::Player),
            TurnPhase::Enemy => matches!(team, Team::Enemy),
        }
    }

    pub fn apply_action(&mut self, action: Action) -> Result<ApplyResult, String> {
        match action {
            Action::Move { unit_id, to } => {
                if !self.grid.in_bounds(to) {
                    return Err("Out of bounds".into());
                }
                if self.occupied(to, Some(unit_id)) {
                    return Err("Tile occupied".into());
                }
                let team = self.team_of(unit_id).ok_or("Unknown unit")?;
                if !self.phase_allows(team) {
                    return Err("Not this team's turn".into());
                }
                {
                    let mech = self.mech(unit_id).ok_or("Unknown unit")?;
                    if !mech.can_move() {
                        return Err("No move left".into());
                    }
                    let delta = to - mech.position;
                    if delta.x.abs() + delta.y.abs() != 1 {
                        return Err("Must step one tile (orthogonal)".into());
                    }
                }
                if matches!(team, Team::Player) && self.try_refuse(unit_id, "step") {
                    return Ok(ApplyResult::Skipped);
                }
                let mech = self.mech_mut(unit_id).ok_or("Unknown unit")?;
                let facing = Facing::from_delta(to - mech.position).unwrap_or(mech.facing);
                mech.position = to;
                mech.facing = facing;
                mech.move_left -= 1;
                let name = mech.name.clone();
                let face = mech.facing.label();
                let mp = mech.move_left;
                self.log.push(format!(
                    "{name} steps to ({}, {}) facing {face}  [{mp} MP]",
                    to.x, to.y
                ));
            }
            Action::Rotate { unit_id, facing } => {
                let team = self.team_of(unit_id).ok_or("Unknown unit")?;
                if !self.phase_allows(team) {
                    return Err("Not this team's turn".into());
                }
                {
                    let mech = self.mech(unit_id).ok_or("Unknown unit")?;
                    if mech.destroyed || mech.acted {
                        return Err("Cannot rotate".into());
                    }
                }
                if matches!(team, Team::Player) && self.try_refuse(unit_id, "turn") {
                    return Ok(ApplyResult::Skipped);
                }
                let mech = self.mech_mut(unit_id).ok_or("Unknown unit")?;
                mech.facing = facing;
                let name = mech.name.clone();
                let label = facing.label();
                self.log.push(format!("{name} turns {label}"));
            }
            Action::Attack {
                attacker_id,
                target_id,
                limb,
            } => {
                let team = self.team_of(attacker_id).ok_or("Unknown attacker")?;
                if !self.phase_allows(team) {
                    return Err("Not this team's turn".into());
                }

                let (attacker_pos, facing, name, range, destroyed) = {
                    let a = self.mech(attacker_id).ok_or("Unknown attacker")?;
                    (
                        a.position,
                        a.facing,
                        a.name.clone(),
                        a.attack_range(),
                        a.destroyed,
                    )
                };
                if destroyed {
                    return Err("Attacker destroyed".into());
                }
                {
                    let a = self.mech(attacker_id).ok_or("Unknown attacker")?;
                    if !a.can_act() {
                        return Err("Already acted".into());
                    }
                }

                if matches!(team, Team::Player) && self.try_refuse(attacker_id, "attack") {
                    return Ok(ApplyResult::Skipped);
                }

                let (tpos, target_destroyed) = {
                    let target = self.mech(target_id).ok_or("Unknown target")?;
                    (target.position, target.destroyed)
                };
                if target_destroyed {
                    return Err("Target already destroyed".into());
                }
                let dist = Grid::manhattan(attacker_pos, tpos);
                if dist > range {
                    return Err("Out of range".into());
                }
                let outcome = self
                    .strike_outcome(attacker_id, target_id, attacker_pos, facing)
                    .ok_or("Unknown attacker")?;
                let dmg = outcome.damage;
                let crit_hit = outcome.crit;
                let core_strike = outcome.core_strike;
                let core_pilot_name = outcome.core_pilot_name;
                let sync_tag = outcome.sync_tag;

                self.pending_fx.push(CombatFx::Strike {
                    attacker_id,
                    target_id,
                    limb,
                });
                let sync_pilot = self
                    .mech(target_id)
                    .and_then(|m| m.pilot_id)
                    .or_else(|| self.mech(attacker_id).and_then(|m| m.pilot_id));
                let sync_pct = |m: &Self| {
                    sync_pilot
                        .and_then(|id| m.pilot(id))
                        .map_or(0, |p| (p.sync * 100.0).round().clamp(0.0, 100.0) as u8)
                };
                let sync_before = sync_pct(self);
                let target = self.mech_mut(target_id).ok_or("Unknown target")?;
                let before_limb = target.limb_ratio(limb);
                let before_near = target.is_near_death();

                // AT Field: absorb before limbs (player: 1 charge; Mass: 2).
                let absorbed = target.try_absorb_at_field();
                let remaining_field = target.at_field;
                let tname = target.name.clone();
                let was_enemy = matches!(target.team, Team::Enemy);
                let mut destroyed_t = false;
                if absorbed {
                    self.pending_fx.push(CombatFx::AtFieldAbsorb { target_id });
                    if remaining_field == 0 {
                        self.pending_fx.push(CombatFx::AtFieldBreak { target_id });
                        self.log.push(format!(
                            "{name} strikes {tname} — AT Field absorbs, then SHATTERS!"
                        ));
                    } else {
                        self.log.push(format!(
                            "{name} strikes {tname} — AT Field absorbs! ({remaining_field} left)"
                        ));
                    }
                } else {
                    target.apply_damage(limb, dmg);
                    destroyed_t = target.destroyed;
                    self.log.push(format!(
                        "{name} attacked {tname} ({limb}) for {dmg:.0} dmg{sync_tag}{}",
                        if destroyed_t { " — DESTROYED" } else { "" }
                    ));
                }

                if let Some(a) = self.mech_mut(attacker_id) {
                    a.acted = true;
                    a.move_left = 0;
                    // Face the target if it was a cardinal shot.
                    if let Some(f) = Facing::from_delta(IVec2::new(
                        (tpos.x - attacker_pos.x).signum(),
                        (tpos.y - attacker_pos.y).signum(),
                    )) {
                        if (tpos.x - attacker_pos.x).abs() == 0
                            || (tpos.y - attacker_pos.y).abs() == 0
                        {
                            a.facing = f;
                        }
                    }
                }
                if destroyed_t && was_enemy {
                    self.city_hp = (self.city_hp + 2.0).min(100.0);
                }
                // Player AT Field 1→0: cockpit shock (stress spike + sync dip).
                if absorbed && remaining_field == 0 {
                    self.maybe_at_field_shatter_stress(target_id);
                }
                self.maybe_stress_spike(target_id, limb, before_limb, before_near);
                // Damaging high-sync core strike: sharper crack FX/log.
                // Absorbed hits still get the softer telegraph flash.
                if matches!(team, Team::Player) {
                    if core_strike && !absorbed {
                        self.pending_fx.push(CombatFx::CoreCrack { target_id });
                        let sync_pct = self
                            .mech(attacker_id)
                            .and_then(|m| m.pilot_id)
                            .and_then(|pid| self.pilot(pid))
                            .map(|p| (p.sync * 100.0).round())
                            .unwrap_or(0.0);
                        let line = format!(
                            "{core_pilot_name} cracks {tname}'s core! (sync {sync_pct:.0}%)"
                        );
                        log::info!("CORE_CRACK: {line}");
                        self.log.push(line);
                    } else {
                        self.maybe_core_flash_target(attacker_id, target_id);
                    }
                }
                let limb_after = self
                    .mech(target_id)
                    .map_or(0, |m| (m.limb_ratio(limb) * 100.0).round() as u8);
                self.pending_fx.push(CombatFx::Result {
                    attacker_id,
                    target_id,
                    limb,
                    dmg: if absorbed { 0 } else { dmg.round() as u32 },
                    absorbed,
                    field_broke: absorbed && remaining_field == 0,
                    crit: crit_hit && !absorbed,
                    core: core_strike && !absorbed,
                    destroyed: destroyed_t,
                    limb_before: (before_limb * 100.0).round() as u8,
                    limb_after,
                    sync_before,
                    sync_after: sync_pct(self),
                });
            }
            Action::Wait { unit_id } => {
                let team = self.team_of(unit_id).ok_or("Unknown unit")?;
                if !self.phase_allows(team) {
                    return Err("Not this team's turn".into());
                }
                {
                    let mech = self.mech(unit_id).ok_or("Unknown unit")?;
                    if mech.destroyed {
                        return Err("Destroyed".into());
                    }
                }
                if matches!(team, Team::Player) && self.try_refuse(unit_id, "wait") {
                    return Ok(ApplyResult::Skipped);
                }
                let mech = self.mech_mut(unit_id).ok_or("Unknown unit")?;
                mech.acted = true;
                mech.move_left = 0;
                let name = mech.name.clone();
                self.log.push(format!("{name} holds position."));
            }
        }
        Ok(ApplyResult::Done)
    }


    /// Pure strike calculation shared by attack resolution and the battle preview.
    ///
    /// `from` and `facing` are the attacker's stand and facing, which may be a
    /// planned tile rather than the current one. Deterministic rolls are
    /// evaluated here and nothing is mutated. Callers that resolve an attack
    /// still run the refuse check first, so `order_roll` happens before
    /// `sync_roll`, matching the previous order. After that check
    /// `pending_refuse` is already cleared, so the preview-only refuse roll
    /// below is not taken during resolution.
    pub fn strike_outcome(
        &self,
        attacker: u32,
        target: u32,
        from: IVec2,
        facing: Facing,
    ) -> Option<StrikeOutcome> {
        let attacker_unit = self.mech(attacker)?;
        let target_unit = self.mech(target)?;
        let dist = Grid::manhattan(from, target_unit.position);
        let look = facing.delta();
        let toward = IVec2::new(
            (target_unit.position.x - from.x).signum(),
            (target_unit.position.y - from.y).signum(),
        );
        let flanked = look != toward && dist > 0;
        let mut dmg = (25.0 * attacker_unit.firepower()).max(5.0);
        if !flanked {
            dmg *= 1.15;
        }

        let target_is_angel = target_unit.alien.is_some();
        let mut sync_tag = String::new();
        let mut crit_hit = false;
        let mut crit_chance = 0.0;
        let mut core_strike = false;
        let mut core_pilot_name = String::new();
        if matches!(attacker_unit.team, Team::Player) {
            if let Some(pid) = attacker_unit.pilot_id {
                if let Some(pilot) = self.pilot(pid) {
                    let mult = pilot.sync_damage_mult();
                    dmg *= mult;
                    crit_chance = pilot.sync_crit_chance();
                    let roll = Self::sync_roll(self.turn, attacker);
                    let crit = crit_chance > 0.0 && roll < crit_chance;
                    if crit {
                        crit_hit = true;
                        dmg *= SYNC_CRIT_MULT;
                    }
                    let mut core_mult = 1.0;
                    if target_is_angel && pilot.can_see_core() {
                        core_mult = pilot.core_strike_mult();
                        dmg *= core_mult;
                        core_strike = true;
                        core_pilot_name = pilot.name.clone();
                    }
                    let sync_pct = (pilot.sync * 100.0).round();
                    sync_tag = match (pilot.sync_band(), crit, core_strike) {
                        (_, true, true) => {
                            format!(
                                " — CRIT CORE STRIKE (sync {sync_pct:.0}%, ×{core_mult:.2})"
                            )
                        }
                        (_, true, false) => {
                            format!(" — CRIT (sync {sync_pct:.0}%)")
                        }
                        (SyncBand::High, false, true) => {
                            format!(
                                " (high sync ×{mult:.2}, core ×{core_mult:.2})"
                            )
                        }
                        (SyncBand::High, false, false) => {
                            format!(" (high sync ×{mult:.2})")
                        }
                        (SyncBand::Low, false, _) => {
                            format!(" (low sync ×{mult:.2})")
                        }
                        (SyncBand::Mid, false, _) => String::new(),
                    };
                }
            }
        }

        let mut refused = false;
        let mut hit_chance = 1.0;
        if matches!(attacker_unit.team, Team::Player) {
            if let Some(pilot) = attacker_unit.pilot_id.and_then(|id| self.pilot(id)) {
                if pilot.pending_refuse {
                    let chance = pilot.refuse_chance();
                    refused = chance > 0.0 && Self::order_roll(self.turn, attacker) < chance;
                    hit_chance = (1.0 - chance).clamp(0.0, 1.0);
                }
            }
        }
        let blocked = target_unit.at_field > 0;
        if blocked || refused {
            hit_chance = 0.0;
        }
        Some(StrikeOutcome {
            damage: dmg,
            hit_chance,
            blocked,
            crit: crit_hit,
            crit_chance,
            refused,
            core_strike,
            core_pilot_name,
            sync_tag,
        })
    }

    /// Deterministic 0–1 roll so tests and autoplay stay repeatable.
    fn order_roll(turn: u32, unit_id: u32) -> f32 {
        ((turn.wrapping_mul(17) + unit_id) % 100) as f32 / 100.0
    }

    /// If a trauma spike armed a refuse, consume it. Returns true when the order is skipped.
    fn try_refuse(&mut self, unit_id: u32, order: &str) -> bool {
        let Some(pid) = self.mech(unit_id).and_then(|m| m.pilot_id) else {
            return false;
        };
        let Some(idx) = self.pilots.iter().position(|p| p.id == pid) else {
            return false;
        };
        if !self.pilots[idx].pending_refuse {
            return false;
        }
        let chance = self.pilots[idx].refuse_chance();
        let mname = self
            .mech(unit_id)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        let roll = Self::order_roll(self.turn, unit_id);
        self.pilots[idx].pending_refuse = false;
        if chance > 0.0 && roll < chance {
            if let Some(m) = self.mech_mut(unit_id) {
                m.acted = true;
                m.move_left = 0;
            }
            let line = drama_line(PilotDramaKind::Refuse, &self.pilots[idx], &mname, order);
            self.pilot_flash = Some(PilotHudFlash::new(
                PilotDramaKind::Refuse,
                &self.pilots[idx],
                line.clone(),
            ));
            self.pending_fx.push(CombatFx::PilotDrama {
                unit_id,
                kind: PilotDramaKind::Refuse,
            });
            self.log.push(line);
            true
        } else {
            let line = drama_line(PilotDramaKind::Steady, &self.pilots[idx], &mname, order);
            self.pilot_flash = Some(PilotHudFlash::new(
                PilotDramaKind::Steady,
                &self.pilots[idx],
                line.clone(),
            ));
            self.pending_fx.push(CombatFx::PilotDrama {
                unit_id,
                kind: PilotDramaKind::Steady,
            });
            self.log.push(line);
            false
        }
    }

    /// When a player mech's AT Field shatters (last charge spent), spike pilot stress
    /// and dip sync — same cockpit beat as heavy trauma (reuse stress HUD / refuse arm).
    /// Mass / enemy shatter stays combat-FX only (no pilot psychology).
    fn maybe_at_field_shatter_stress(&mut self, target_id: u32) {
        let Some(mech) = self.mech(target_id) else {
            return;
        };
        if !matches!(mech.team, Team::Player) {
            return;
        }
        let Some(pid) = mech.pilot_id else {
            return;
        };
        let mech_name = mech.name.clone();
        {
            let Some(pilot) = self.pilot_mut(pid) else {
                return;
            };
            pilot.spike_from_hit();
        }
        let (line, flash) = {
            let Some(pilot) = self.pilot(pid) else {
                return;
            };
            let line = drama_line(
                PilotDramaKind::StressSpike,
                pilot,
                &mech_name,
                "AT Field shattered",
            );
            let flash = PilotHudFlash::new(PilotDramaKind::StressSpike, pilot, line.clone());
            (line, flash)
        };
        self.pilot_flash = Some(flash);
        self.pending_fx.push(CombatFx::PilotDrama {
            unit_id: target_id,
            kind: PilotDramaKind::StressSpike,
        });
        self.log.push(line);
    }

    /// Spike player-pilot stress when a limb is wrecked or the mech is near death.
    fn maybe_stress_spike(
        &mut self,
        target_id: u32,
        limb: LimbKind,
        before_limb: f32,
        before_near: bool,
    ) {
        let Some(mech) = self.mech(target_id) else {
            return;
        };
        if !matches!(mech.team, Team::Player) {
            return;
        }
        let Some(pid) = mech.pilot_id else {
            return;
        };
        let after_limb = mech.limb_ratio(limb);
        let now_near = mech.is_near_death();
        let heavy = before_limb > HEAVY_LIMB_RATIO && after_limb <= HEAVY_LIMB_RATIO;
        let near = !before_near && now_near;
        if !heavy && !near {
            return;
        }
        let mech_name = mech.name.clone();
        let reason = if near && heavy {
            format!("{limb} wrecked, near-death")
        } else if near {
            "near-death".to_string()
        } else {
            format!("{limb} wrecked")
        };
        {
            let Some(pilot) = self.pilot_mut(pid) else {
                return;
            };
            pilot.spike_from_hit();
        }
        let (line, flash) = {
            let Some(pilot) = self.pilot(pid) else {
                return;
            };
            let line = drama_line(PilotDramaKind::StressSpike, pilot, &mech_name, &reason);
            let flash = PilotHudFlash::new(PilotDramaKind::StressSpike, pilot, line.clone());
            (line, flash)
        };
        self.pilot_flash = Some(flash);
        self.pending_fx.push(CombatFx::PilotDrama {
            unit_id: target_id,
            kind: PilotDramaKind::StressSpike,
        });
        self.log.push(line);
    }

    /// Deterministic 0–1 roll for sync crits (stable in tests / autoplay).
    fn sync_roll(turn: u32, unit_id: u32) -> f32 {
        ((turn.wrapping_mul(31) + unit_id.wrapping_mul(13)) % 100) as f32 / 100.0
    }

    /// First living player whose pilot is high-sync (pattern sight).
    fn first_high_sync_viewer(&self) -> Option<(u32, String, f32)> {
        for mech in self.living_mechs(Team::Player) {
            let Some(pid) = mech.pilot_id else {
                continue;
            };
            let Some(pilot) = self.pilot(pid) else {
                continue;
            };
            if pilot.can_see_core() {
                return Some((mech.id, pilot.name.clone(), pilot.sync));
            }
        }
        None
    }

    /// Living Angel ids + names (Splinter / Mass).
    fn living_angels(&self) -> Vec<(u32, String)> {
        self.mechs
            .iter()
            .filter(|m| !m.destroyed && m.alien.is_some())
            .map(|m| (m.id, m.name.clone()))
            .collect()
    }

    /// If any living player is high-sync, flash living Angel cores + log.
    /// First pattern sight also fires a sparse CoreSight dialog / portrait flash.
    pub fn maybe_core_telegraph(&mut self) {
        let Some((viewer_id, pilot_name, sync)) = self.first_high_sync_viewer() else {
            return;
        };
        let angels = self.living_angels();
        if angels.is_empty() {
            return;
        }
        let names: Vec<&str> = angels.iter().map(|(_, n)| n.as_str()).collect();
        let list = names.join(", ");
        let cores = if angels.len() == 1 { "core" } else { "cores" };
        let first_sight = !self.log.iter().any(|l| l.contains("sees the pattern"));
        let sync_pct = (sync * 100.0).round();
        let detail = format!("{list} {cores} flash");
        let line = if first_sight {
            if let Some(pid) = self.mech(viewer_id).and_then(|m| m.pilot_id) {
                if let Some(pilot) = self.pilot(pid) {
                    let line = drama_line(
                        PilotDramaKind::CoreSight,
                        pilot,
                        "",
                        &detail,
                    );
                    self.pilot_flash = Some(PilotHudFlash::new(
                        PilotDramaKind::CoreSight,
                        pilot,
                        line.clone(),
                    ));
                    self.pending_fx.push(CombatFx::PilotDrama {
                        unit_id: viewer_id,
                        kind: PilotDramaKind::CoreSight,
                    });
                    line
                } else {
                    format!(
                        "{pilot_name} sees the pattern (sync {sync_pct:.0}%) — {detail}."
                    )
                }
            } else {
                format!(
                    "{pilot_name} sees the pattern (sync {sync_pct:.0}%) — {detail}."
                )
            }
        } else {
            format!(
                "{pilot_name} sees the pattern (sync {sync_pct:.0}%) — {detail}."
            )
        };
        for (id, _) in &angels {
            self.pending_fx.push(CombatFx::CoreFlash { target_id: *id });
        }
        log::info!("CORE_TELEGRAPH: {line}");
        self.log.push(line);
    }

    /// High-sync attacker reads the targeted Angel's core (strike lock-on).
    fn maybe_core_flash_target(&mut self, attacker_id: u32, target_id: u32) {
        let Some(attacker) = self.mech(attacker_id) else {
            return;
        };
        if !matches!(attacker.team, Team::Player) {
            return;
        }
        let Some(pid) = attacker.pilot_id else {
            return;
        };
        let Some(pilot) = self.pilot(pid) else {
            return;
        };
        if !pilot.can_see_core() {
            return;
        }
        let pilot_name = pilot.name.clone();
        let sync = pilot.sync;
        let Some(target) = self.mech(target_id) else {
            return;
        };
        if target.alien.is_none() {
            return;
        }
        let target_name = target.name.clone();
        // Skip a second log if this turn already announced the pattern.
        let already = self
            .log
            .iter()
            .any(|l| l.contains("sees the pattern"));
        self.pending_fx.push(CombatFx::CoreFlash {
            target_id,
        });
        if !already {
            let sync_pct = (sync * 100.0).round();
            let line = format!(
                "{pilot_name} sees the pattern (sync {sync_pct:.0}%) — {target_name} core flashes."
            );
            log::info!("CORE_TELEGRAPH: {line}");
            self.log.push(line);
        }
    }

    fn refresh_team(&mut self, team: Team) {
        for m in self.mechs.iter_mut().filter(|m| m.team == team) {
            m.refresh_turn();
        }
    }

    fn step_toward(&self, from: IVec2, to: IVec2, eid: u32) -> Option<IVec2> {
        let dx = (to.x - from.x).signum();
        let dy = (to.y - from.y).signum();
        let candidates = if dx != 0 && dy != 0 {
            [
                IVec2::new(from.x + dx, from.y),
                IVec2::new(from.x, from.y + dy),
            ]
        } else if dx != 0 {
            [IVec2::new(from.x + dx, from.y), IVec2::new(from.x, from.y)]
        } else {
            [IVec2::new(from.x, from.y + dy), IVec2::new(from.x, from.y)]
        };
        for next in candidates {
            if next != from && self.grid.in_bounds(next) && !self.occupied(next, Some(eid)) {
                return Some(next);
            }
        }
        None
    }

    fn step_away(&self, from: IVec2, threat: IVec2, eid: u32) -> Option<IVec2> {
        let mut best: Option<(IVec2, i32)> = None;
        for dir in [Facing::North, Facing::East, Facing::South, Facing::West] {
            let next = from + dir.delta();
            if !self.grid.in_bounds(next) || self.occupied(next, Some(eid)) {
                continue;
            }
            let dist = Grid::manhattan(next, threat);
            if best.map(|(_, d)| dist > d).unwrap_or(true) {
                best = Some((next, dist));
            }
        }
        best.map(|(p, _)| p)
    }

    fn plan_enemy_actions(
        &self,
        eid: u32,
        mut epos: IVec2,
        mut mp: i32,
        range: i32,
        kind: Option<AlienKind>,
        tid: u32,
        tpos: IVec2,
    ) -> Vec<Action> {
        let mut queue = Vec::new();
        let limb = self
            .mech(eid)
            .map(|m| m.preferred_attack_limb())
            .unwrap_or(LimbKind::Torso);

        match kind {
            Some(AlienKind::Splinter) => {
                // Kite when pressed, otherwise hold the edge of range.
                while mp > 0 {
                    let dist = Grid::manhattan(epos, tpos);
                    if dist <= 2 {
                        if let Some(next) = self.step_away(epos, tpos, eid) {
                            queue.push(Action::Move {
                                unit_id: eid,
                                to: next,
                            });
                            epos = next;
                            mp -= 1;
                            continue;
                        }
                    }
                    if dist > range {
                        if let Some(next) = self.step_toward(epos, tpos, eid) {
                            queue.push(Action::Move {
                                unit_id: eid,
                                to: next,
                            });
                            epos = next;
                            mp -= 1;
                            continue;
                        }
                    }
                    break;
                }
                let dist = Grid::manhattan(epos, tpos);
                if dist <= range {
                    queue.push(Action::Attack {
                        attacker_id: eid,
                        target_id: tid,
                        limb,
                    });
                } else {
                    queue.push(Action::Wait { unit_id: eid });
                }
            }
            Some(AlienKind::Mass) | None => {
                // Close and smash (generic enemies share Mass pressure).
                while mp > 0 && Grid::manhattan(epos, tpos) > range {
                    if let Some(next) = self.step_toward(epos, tpos, eid) {
                        queue.push(Action::Move {
                            unit_id: eid,
                            to: next,
                        });
                        epos = next;
                        mp -= 1;
                    } else {
                        break;
                    }
                }
                let dist = Grid::manhattan(epos, tpos);
                if dist <= range {
                    queue.push(Action::Attack {
                        attacker_id: eid,
                        target_id: tid,
                        limb,
                    });
                } else {
                    queue.push(Action::Wait { unit_id: eid });
                }
            }
        }
        queue
    }


    /// Restore shattered player AT Fields to one charge (End Turn). Mass keeps its own rules.
    fn recharge_player_at_fields(&mut self) {
        let mut names = Vec::new();
        for m in self.mechs.iter_mut() {
            if m.team != Team::Player || m.destroyed || m.alien.is_some() {
                continue;
            }
            if m.at_field == 0 {
                m.at_field = 1;
                names.push(m.name.clone());
            }
        }
        for name in names {
            let line = format!("{name}'s AT Field recharges.");
            log::info!("AT_FIELD_RECHARGE: {line}");
            self.log.push(line);
        }
    }

    /// Plan enemy moves into `enemy_queue`. Presentation plays them one by one.
    pub fn begin_enemy_turn(&mut self) {
        // End Turn: player AT Field recharges to 1 if shattered (max 1). Mass unchanged.
        self.recharge_player_at_fields();
        self.phase = TurnPhase::Enemy;
        self.enemy_queue.clear();
        self.refresh_team(Team::Enemy);

        let player_positions: Vec<(u32, IVec2)> = self
            .living_mechs(Team::Player)
            .map(|m| (m.id, m.position))
            .collect();
        if player_positions.is_empty() {
            return;
        }

        let enemy_ids: Vec<u32> = self.living_mechs(Team::Enemy).map(|m| m.id).collect();
        for eid in enemy_ids {
            let Some(enemy) = self.mech(eid) else {
                continue;
            };
            let epos = enemy.position;
            let mp = enemy.move_left;
            let range = enemy.attack_range();
            let kind = enemy.alien;
            let name = enemy.name.clone();
            let (tid, tpos) = player_positions
                .iter()
                .min_by_key(|(_, p)| Grid::manhattan(epos, *p))
                .copied()
                .unwrap();

            match kind {
                Some(AlienKind::Splinter) => {
                    self.log.push(format!("{name} kites and harasses."));
                }
                Some(AlienKind::Mass) => {
                    self.log.push(format!("{name} advances under pressure."));
                }
                None => {}
            }

            let planned = self.plan_enemy_actions(eid, epos, mp, range, kind, tid, tpos);
            self.enemy_queue.extend(planned);
        }
        self.log.push("Enemy phase.".into());
    }

    /// Apply the next queued enemy action. Returns it so the view can animate.
    pub fn step_enemy_queue(&mut self) -> Option<Action> {
        if self.enemy_queue.is_empty() {
            return None;
        }
        let action = self.enemy_queue.remove(0);
        let _ = self.apply_action(action.clone());
        Some(action)
    }

    pub fn finish_enemy_turn(&mut self) {
        self.phase = TurnPhase::Player;
        self.turn += 1;
        self.refresh_team(Team::Player);
        if self.living_mechs(Team::Enemy).count() > 0 {
            self.city_hp = (self.city_hp - 3.0).max(0.0);
            self.log.push(format!(
                "City took collateral damage. Protection: {:.0}%",
                self.city_hp
            ));
        }
        self.log.push(format!("Turn {} — your move.", self.turn));
        self.maybe_core_telegraph();
    }

    /// Instant full enemy resolution (smoke tests / skip anim).
    pub fn end_player_turn(&mut self) {
        self.begin_enemy_turn();
        while self.step_enemy_queue().is_some() {}
        self.finish_enemy_turn();
    }

    pub fn smoke_run(&mut self, max_turns: u32) {
        let mut player_hits = 0u32;
        for _ in 0..max_turns {
            if self.is_won() || self.is_lost() {
                break;
            }
            let enemy_ids: Vec<u32> = self.living_mechs(Team::Enemy).map(|m| m.id).collect();
            let player_ids: Vec<u32> = self.living_mechs(Team::Player).map(|m| m.id).collect();
            for pid in player_ids {
                let Some(attacker) = self.mech(pid) else {
                    continue;
                };
                let from = attacker.position;
                let Some(&eid) = enemy_ids.iter().min_by_key(|&&id| {
                    self.mech(id)
                        .map(|m| Grid::manhattan(from, m.position))
                        .unwrap_or(i32::MAX)
                }) else {
                    continue;
                };
                if matches!(
                    self.apply_action(Action::Attack {
                        attacker_id: pid,
                        target_id: eid,
                        limb: LimbKind::Torso,
                    }),
                    Ok(ApplyResult::Done)
                ) {
                    player_hits += 1;
                }
            }
            self.end_player_turn();
        }
        self.log.push(format!("SMOKE: player hits={player_hits}"));
        if self.is_won() {
            self.log.push("SMOKE: Mission won.".into());
        } else if self.is_lost() {
            self.log.push("SMOKE: Mission lost.".into());
        } else {
            self.log
                .push(format!("SMOKE: Stopped after {} turns.", self.turn));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orthogonal_step_and_action_lock() {
        let mut m = Mission::new_skirmish();
        let start = m.mech(0).unwrap().position;
        assert!(
            m.apply_action(Action::Move {
                unit_id: 0,
                to: start + IVec2::new(1, 0)
            })
            .is_ok()
        );
        assert_eq!(m.mech(0).unwrap().facing, Facing::East);
        // Diagonal illegal
        let pos = m.mech(0).unwrap().position;
        assert!(
            m.apply_action(Action::Move {
                unit_id: 0,
                to: pos + IVec2::new(1, 1)
            })
            .is_err()
        );
        assert!(
            m.apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 10,
                limb: LimbKind::Torso,
            })
            .is_ok()
        );
        // Cannot move after acting
        let pos = m.mech(0).unwrap().position;
        assert!(
            m.apply_action(Action::Move {
                unit_id: 0,
                to: pos + IVec2::new(1, 0)
            })
            .is_err()
        );
    }

    #[test]
    fn opening_attack_in_range() {
        let mut m = Mission::new_skirmish();
        let a = m.mech(0).unwrap();
        let b = m.mech(10).unwrap();
        assert!(Grid::manhattan(a.position, b.position) <= a.attack_range());
        assert!(
            m.apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 10,
                limb: LimbKind::Torso,
            })
            .is_ok()
        );
    }

    #[test]
    fn smoke_lands_a_player_attack() {
        let mut m = Mission::new_skirmish();
        m.smoke_run(6);
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("SMOKE: player hits=") && !l.ends_with("hits=0")),
            "smoke log: {:?}",
            m.log
        );
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("Coil attacked") || l.contains("Bastion attacked"))
        );
    }

    #[test]
    fn smoke_does_not_panic() {
        let mut m = Mission::new_skirmish();
        m.smoke_run(4);
        assert!(!m.log.is_empty());
    }

    #[test]
    fn skirmish_spawns_alien_archetypes() {
        let m = Mission::new_skirmish();
        let splinter = m.mech(10).unwrap();
        let mass = m.mech(11).unwrap();
        assert_eq!(splinter.alien, Some(AlienKind::Splinter));
        assert_eq!(mass.alien, Some(AlienKind::Mass));
        assert_eq!(splinter.attack_range(), 5);
        assert_eq!(mass.attack_range(), 2);
    }

    #[test]
    fn splinter_kites_when_adjacent() {
        let mut m = Mission::new_skirmish();
        // Place Splinter next to Coil.
        m.mech_mut(10).unwrap().position = IVec2::new(3, 3);
        m.mech_mut(0).unwrap().position = IVec2::new(2, 3);
        m.mech_mut(10).unwrap().refresh_turn();
        m.begin_enemy_turn();
        assert!(
            m.log.iter().any(|l| l.contains("kites")),
            "log: {:?}",
            m.log
        );
        let first_move = m.enemy_queue.iter().find_map(|a| match a {
            Action::Move { unit_id: 10, to } => Some(*to),
            _ => None,
        });
        let to = first_move.expect("Splinter should queue a retreat step");
        assert!(Grid::manhattan(to, IVec2::new(2, 3)) > 1);
    }

    #[test]
    fn mass_closes_when_out_of_range() {
        let mut m = Mission::new_skirmish();
        // Mass far from nearest player, short range 2.
        m.mech_mut(11).unwrap().position = IVec2::new(7, 7);
        m.mech_mut(0).unwrap().position = IVec2::new(1, 1);
        m.mech_mut(1).unwrap().position = IVec2::new(1, 2);
        m.mech_mut(11).unwrap().refresh_turn();
        m.begin_enemy_turn();
        assert!(
            m.log.iter().any(|l| l.contains("advances")),
            "log: {:?}",
            m.log
        );
        assert!(
            m.enemy_queue
                .iter()
                .any(|a| matches!(a, Action::Move { unit_id: 11, .. })),
            "queue: {:?}",
            m.enemy_queue
        );
    }

    #[test]
    fn strike_reports_a_result() {
        let mut m = Mission::new_skirmish();
        m.phase = TurnPhase::Enemy;
        m.mech_mut(10).unwrap().position = IVec2::new(3, 3);
        m.apply_action(Action::Attack { attacker_id: 10, target_id: 0, limb: LimbKind::Torso }).unwrap();
        let fx = m.take_fx();
        let strike = fx.iter().position(|f| matches!(f, CombatFx::Strike { .. }));
        let result = fx.iter().position(|f| matches!(f, CombatFx::Result { .. }));
        assert!(strike < result && result.is_some(), "{fx:?}");
        // Coil's single AT Field charge absorbs and breaks: no damage.
        match fx[result.unwrap()] {
            CombatFx::Result { dmg, absorbed, field_broke, .. } => {
                assert!(absorbed && field_broke && dmg == 0);
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn mass_starts_with_at_field() {
        let m = Mission::new_skirmish();
        assert_eq!(m.mech(11).unwrap().at_field, 2);
        assert_eq!(m.mech(10).unwrap().at_field, 0);
        assert_eq!(m.mech(0).unwrap().at_field, 1);
        assert_eq!(m.mech(1).unwrap().at_field, 1);
    }

    #[test]
    fn player_at_field_absorbs_then_shatters() {
        let mut m = Mission::new_skirmish();
        m.phase = TurnPhase::Enemy;
        // Pull Splinter into Coil range and strike.
        m.mech_mut(10).unwrap().position = IVec2::new(3, 3);
        let torso_before = m
            .mech(0)
            .unwrap()
            .limbs
            .iter()
            .find(|l| l.kind == LimbKind::Torso)
            .unwrap()
            .hp;
        assert!(
            m.apply_action(Action::Attack {
                attacker_id: 10,
                target_id: 0,
                limb: LimbKind::Torso,
            })
            .is_ok()
        );
        assert_eq!(m.mech(0).unwrap().at_field, 0);
        let torso_mid = m
            .mech(0)
            .unwrap()
            .limbs
            .iter()
            .find(|l| l.kind == LimbKind::Torso)
            .unwrap()
            .hp;
        assert_eq!(torso_mid, torso_before, "player AT Field should absorb first hit");
        assert!(
            m.pending_fx
                .iter()
                .any(|fx| matches!(fx, CombatFx::AtFieldAbsorb { target_id: 0 })),
            "fx: {:?}",
            m.pending_fx
        );
        assert!(
            m.pending_fx
                .iter()
                .any(|fx| matches!(fx, CombatFx::AtFieldBreak { target_id: 0 })),
            "single charge should shatter; fx={:?}",
            m.pending_fx
        );
        assert!(
            m.log.iter().any(|l| l.contains("SHATTERS")),
            "log: {:?}",
            m.log
        );

        m.take_fx();
        // Same enemy phase: refresh Splinter for a follow-up strike.
        m.mech_mut(10).unwrap().acted = false;
        m.mech_mut(10).unwrap().move_left = 5;
        assert!(
            m.apply_action(Action::Attack {
                attacker_id: 10,
                target_id: 0,
                limb: LimbKind::Torso,
            })
            .is_ok()
        );
        let torso_hurt = m
            .mech(0)
            .unwrap()
            .limbs
            .iter()
            .find(|l| l.kind == LimbKind::Torso)
            .unwrap()
            .hp;
        assert!(torso_hurt < torso_before, "second hit should wound after shatter");
    }

    #[test]
    fn player_at_field_shatter_spikes_stress_and_dips_sync() {
        let mut m = Mission::new_skirmish();
        m.phase = TurnPhase::Enemy;
        m.mech_mut(10).unwrap().position = IVec2::new(3, 3);
        let stress0 = m.pilot(0).unwrap().stress;
        let sync0 = m.pilot(0).unwrap().sync;

        assert!(
            m.apply_action(Action::Attack {
                attacker_id: 10,
                target_id: 0,
                limb: LimbKind::Torso,
            })
            .is_ok()
        );

        assert_eq!(m.mech(0).unwrap().at_field, 0);
        let p = m.pilot(0).unwrap();
        assert!(p.stress > stress0, "shatter should spike stress; {stress0} -> {}", p.stress);
        assert!(p.sync < sync0, "shatter should dip sync; {sync0} -> {}", p.sync);
        assert!(p.pending_refuse, "shatter should arm one-shot refuse");
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("AT Field shattered") && l.contains("may refuse next order")),
            "log: {:?}",
            m.log
        );
        assert!(
            m.pilot_flash.as_ref().is_some_and(|f| {
                matches!(f.kind, crate::characters::PilotDramaKind::StressSpike)
                    && f.line.contains("AT Field shattered")
            }),
            "stress HUD flash; flash={:?}",
            m.pilot_flash
        );
        assert!(
            m.pending_fx.iter().any(|fx| matches!(
                fx,
                CombatFx::PilotDrama {
                    unit_id: 0,
                    kind: crate::characters::PilotDramaKind::StressSpike
                }
            )),
            "PilotDrama fx; fx={:?}",
            m.pending_fx
        );
    }

    #[test]
    fn mass_at_field_shatter_does_not_spike_player_stress() {
        let mut m = Mission::new_skirmish();
        m.phase = TurnPhase::Player;
        // Drain Mass field to 1, then shatter — enemy only, no pilot psychology.
        m.mech_mut(11).unwrap().at_field = 1;
        m.mech_mut(0).unwrap().position = IVec2::new(4, 4);
        m.mech_mut(11).unwrap().position = IVec2::new(4, 5);
        let stress0 = m.pilot(0).unwrap().stress;
        let sync0 = m.pilot(0).unwrap().sync;

        assert!(
            m.apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 11,
                limb: LimbKind::Torso,
            })
            .is_ok()
        );
        assert_eq!(m.mech(11).unwrap().at_field, 0);
        assert!(
            m.log.iter().any(|l| l.contains("SHATTERS")),
            "Mass shatter log stays; log={:?}",
            m.log
        );
        assert_eq!(m.pilot(0).unwrap().stress, stress0);
        assert_eq!(m.pilot(0).unwrap().sync, sync0);
        assert!(
            m.pending_fx
                .iter()
                .all(|fx| !matches!(fx, CombatFx::PilotDrama { .. })),
            "no pilot drama on Mass shatter; fx={:?}",
            m.pending_fx
        );
        assert!(m.pilot_flash.is_none());
    }

    #[test]
    fn autoplay_style_still_wins_with_at_field_shatter_stress() {
        let mut m = Mission::new_skirmish();
        assert_eq!(m.mech(0).unwrap().at_field, 1);
        autoplay_loop(&mut m, 20);
        assert!(
            m.is_won(),
            "expected VICTORY with AT Field shatter stress; log={:?}",
            m.log
        );
    }

    #[test]
    fn player_at_field_recharges_on_end_turn() {
        let mut m = Mission::new_skirmish();
        m.mech_mut(0).unwrap().at_field = 0;
        m.mech_mut(1).unwrap().at_field = 1;
        // Mass shattered mid-fight — must not recharge on End Turn.
        m.mech_mut(11).unwrap().at_field = 0;

        m.begin_enemy_turn();

        assert_eq!(m.mech(0).unwrap().at_field, 1, "shattered player field recharges to 1");
        assert_eq!(m.mech(1).unwrap().at_field, 1, "intact player field stays at max 1");
        assert_eq!(m.mech(11).unwrap().at_field, 0, "Mass keeps no end-turn recharge");
        assert!(
            m.log.iter().any(|l| l.contains("Coil") && l.contains("AT Field recharges")),
            "cyan recharge log expected; log={:?}",
            m.log
        );
        assert!(
            !m.log.iter().any(|l| l.contains("Bastion") && l.contains("AT Field recharges")),
            "no recharge log when still charged; log={:?}",
            m.log
        );
        assert!(
            !m.log.iter().any(|l| l.contains("Mass") && l.contains("AT Field recharges")),
            "Mass must not log recharge; log={:?}",
            m.log
        );
    }

    #[test]
    fn player_at_field_recharge_caps_at_one() {
        let mut m = Mission::new_skirmish();
        m.mech_mut(0).unwrap().at_field = 0;
        m.begin_enemy_turn();
        assert_eq!(m.mech(0).unwrap().at_field, 1);
        // Second End Turn while already charged must not stack above max 1.
        m.phase = TurnPhase::Player;
        m.enemy_queue.clear();
        let log_len = m.log.len();
        m.begin_enemy_turn();
        assert_eq!(m.mech(0).unwrap().at_field, 1, "max 1 — no stacking");
        assert!(
            !m.log[log_len..]
                .iter()
                .any(|l| l.contains("Coil") && l.contains("AT Field recharges")),
            "no second recharge log when already charged"
        );
    }

    #[test]
    fn mass_at_field_absorbs_then_takes_damage() {
        let mut m = Mission::new_skirmish();
        // Pull Mass into Coil range (opening spawn is 5 tiles away).
        m.mech_mut(11).unwrap().position = IVec2::new(4, 3);
        let torso_before = m
            .mech(11)
            .unwrap()
            .limbs
            .iter()
            .find(|l| l.kind == LimbKind::Torso)
            .unwrap()
            .hp;
        assert!(
            m.apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 11,
                limb: LimbKind::Torso,
            })
            .is_ok()
        );
        assert_eq!(m.mech(11).unwrap().at_field, 1);
        let torso_mid = m
            .mech(11)
            .unwrap()
            .limbs
            .iter()
            .find(|l| l.kind == LimbKind::Torso)
            .unwrap()
            .hp;
        assert_eq!(torso_mid, torso_before, "first hit should be absorbed");
        assert!(
            m.pending_fx
                .iter()
                .any(|fx| matches!(fx, CombatFx::AtFieldAbsorb { target_id: 11 })),
            "fx: {:?}",
            m.pending_fx
        );
        assert!(
            m.apply_action(Action::Attack {
                attacker_id: 1,
                target_id: 11,
                limb: LimbKind::Torso,
            })
            .is_ok()
        );
        assert_eq!(m.mech(11).unwrap().at_field, 0);
        assert!(
            m.pending_fx
                .iter()
                .any(|fx| matches!(fx, CombatFx::AtFieldBreak { target_id: 11 })),
            "fx: {:?}",
            m.pending_fx
        );
        let torso_after_break = m
            .mech(11)
            .unwrap()
            .limbs
            .iter()
            .find(|l| l.kind == LimbKind::Torso)
            .unwrap()
            .hp;
        assert_eq!(
            torso_after_break, torso_before,
            "shatter absorb still blocks"
        );

        m.end_player_turn();
        m.take_fx();
        assert!(
            m.apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 11,
                limb: LimbKind::Torso,
            })
            .is_ok()
        );
        let torso_hurt = m
            .mech(11)
            .unwrap()
            .limbs
            .iter()
            .find(|l| l.kind == LimbKind::Torso)
            .unwrap()
            .hp;
        assert!(torso_hurt < torso_before, "third hit should wound");
    }

    #[test]
    fn chip_damage_does_not_spike_stress() {
        let mut m = Mission::new_skirmish();
        m.phase = TurnPhase::Enemy;
        let stress0 = m.pilot(0).unwrap().stress;
        // Splinter-sized chip on a fresh arm (~29) leaves it above 25%.
        let before = m.mech(0).unwrap().limb_ratio(LimbKind::LeftArm);
        m.mech_mut(0).unwrap().apply_damage(LimbKind::LeftArm, 20.0);
        m.maybe_stress_spike(0, LimbKind::LeftArm, before, false);
        assert_eq!(m.pilot(0).unwrap().stress, stress0);
        assert!(!m.pilot(0).unwrap().pending_refuse);
        assert!(m.log.iter().all(|l| !l.contains("reels")));
    }

    #[test]
    fn wrecked_limb_spikes_stress_and_logs() {
        let mut m = Mission::new_skirmish();
        let stress0 = m.pilot(0).unwrap().stress;
        let before = m.mech(0).unwrap().limb_ratio(LimbKind::LeftArm);
        m.mech_mut(0).unwrap().apply_damage(LimbKind::LeftArm, 50.0);
        assert!(m.mech(0).unwrap().limb_ratio(LimbKind::LeftArm) <= 0.25);
        m.maybe_stress_spike(0, LimbKind::LeftArm, before, false);
        let p = m.pilot(0).unwrap();
        assert!(p.stress > stress0);
        assert!(p.pending_refuse);
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("may refuse next order") && l.contains("L.Arm")),
            "log: {:?}",
            m.log
        );
        assert!(
            m.pilot_flash.as_ref().is_some_and(|f| {
                matches!(f.kind, crate::characters::PilotDramaKind::StressSpike)
                    && f.line.contains("may refuse next order")
            }),
            "stress spike should set HUD flash; flash={:?}",
            m.pilot_flash
        );
        assert!(
            m.pending_fx.iter().any(|fx| matches!(
                fx,
                CombatFx::PilotDrama {
                    unit_id: 0,
                    kind: crate::characters::PilotDramaKind::StressSpike
                }
            )),
            "stress spike should emit PilotDrama fx; fx={:?}",
            m.pending_fx
        );
    }

    #[test]
    fn near_death_spikes_stress() {
        let mut m = Mission::new_skirmish();
        let before = m.mech(0).unwrap().limb_ratio(LimbKind::Torso);
        m.mech_mut(0).unwrap().apply_damage(LimbKind::Torso, 75.0);
        assert!(m.mech(0).unwrap().is_near_death());
        m.maybe_stress_spike(0, LimbKind::Torso, before, false);
        assert!(m.pilot(0).unwrap().pending_refuse);
        assert!(
            m.log.iter().any(|l| l.contains("near-death")),
            "log: {:?}",
            m.log
        );
    }

    #[test]
    fn pending_refuse_skips_next_order_once() {
        let mut m = Mission::new_skirmish();
        // Turn 1 / unit 0 roll is 0.17; maxed panic clamps to 0.55 → refuse.
        {
            let p = m.pilot_mut(0).unwrap();
            p.stress = 1.0;
            p.loyalty = 0.0;
            p.sync = 0.2;
            p.pending_refuse = true;
        }
        let torso = m
            .mech(10)
            .unwrap()
            .limbs
            .iter()
            .find(|l| l.kind == LimbKind::Torso)
            .unwrap()
            .hp;
        let result = m
            .apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 10,
                limb: LimbKind::Torso,
            })
            .unwrap();
        assert_eq!(result, ApplyResult::Skipped);
        assert!(m.mech(0).unwrap().acted);
        assert!(!m.pilot(0).unwrap().pending_refuse);
        assert_eq!(
            m.mech(10)
                .unwrap()
                .limbs
                .iter()
                .find(|l| l.kind == LimbKind::Torso)
                .unwrap()
                .hp,
            torso,
            "refused attack must not deal damage"
        );
        assert!(
            m.log.iter().any(|l| l.contains("refuses the attack")),
            "log: {:?}",
            m.log
        );
        assert!(
            m.pilot_flash
                .as_ref()
                .is_some_and(|f| matches!(f.kind, crate::characters::PilotDramaKind::Refuse)),
            "refuse should set HUD flash; flash={:?}",
            m.pilot_flash
        );
        assert!(
            m.pending_fx.iter().any(|fx| matches!(
                fx,
                CombatFx::PilotDrama {
                    unit_id: 0,
                    kind: crate::characters::PilotDramaKind::Refuse
                }
            )),
            "refuse should emit PilotDrama fx; fx={:?}",
            m.pending_fx
        );

        // Flag consumed — next player turn the same unit fires.
        m.mech_mut(0).unwrap().refresh_turn();
        let result = m
            .apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 10,
                limb: LimbKind::Torso,
            })
            .unwrap();
        assert_eq!(result, ApplyResult::Done);
        assert!(
            m.mech(10)
                .unwrap()
                .limbs
                .iter()
                .find(|l| l.kind == LimbKind::Torso)
                .unwrap()
                .hp
                < torso
        );
    }

    #[test]
    fn pending_refuse_can_obey_and_still_consume() {
        let mut m = Mission::new_skirmish();
        // Turn 5 / unit 0 roll is 0.85, above any refuse chance → obey.
        m.turn = 5;
        {
            let p = m.pilot_mut(0).unwrap();
            p.spike_from_hit();
        }
        let result = m
            .apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 10,
                limb: LimbKind::Torso,
            })
            .unwrap();
        assert_eq!(result, ApplyResult::Done);
        assert!(!m.pilot(0).unwrap().pending_refuse);
        assert!(
            m.log.iter().any(|l| l.contains("steadies")),
            "log: {:?}",
            m.log
        );
        assert!(
            m.pilot_flash
                .as_ref()
                .is_some_and(|f| matches!(f.kind, crate::characters::PilotDramaKind::Steady)),
            "steady should set HUD flash"
        );
    }

    fn torso_hp(m: &Mission, id: u32) -> f32 {
        m.mech(id)
            .unwrap()
            .limbs
            .iter()
            .find(|l| l.kind == LimbKind::Torso)
            .unwrap()
            .hp
    }

    #[test]
    fn default_sync_attack_matches_baseline_damage() {
        let mut m = Mission::new_skirmish();
        let before = torso_hp(&m, 10);
        m.apply_action(Action::Attack {
            attacker_id: 0,
            target_id: 10,
            limb: LimbKind::Torso,
        })
        .unwrap();
        let dealt = before - torso_hp(&m, 10);
        // firepower 1.0, facing toward target → 25 * 1.15 = 28.75
        assert!((dealt - 28.75).abs() < 0.01, "dealt={dealt}");
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("attacked") && !l.contains("sync")),
            "default mid sync should not tag the log; {:?}",
            m.log
        );
    }

    #[test]
    fn high_sync_deals_more_damage_and_logs() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.95;
        let before = torso_hp(&m, 10);
        m.apply_action(Action::Attack {
            attacker_id: 0,
            target_id: 10,
            limb: LimbKind::Torso,
        })
        .unwrap();
        let dealt = before - torso_hp(&m, 10);
        assert!(
            dealt > 28.75 + 1.0,
            "high sync should hit harder; dealt={dealt}"
        );
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("high sync") || l.contains("CRIT (sync")),
            "log: {:?}",
            m.log
        );
    }

    #[test]
    fn low_sync_deals_less_damage_and_logs() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.30;
        let before = torso_hp(&m, 10);
        m.apply_action(Action::Attack {
            attacker_id: 0,
            target_id: 10,
            limb: LimbKind::Torso,
        })
        .unwrap();
        let dealt = before - torso_hp(&m, 10);
        assert!(
            dealt < 28.75 - 1.0,
            "low sync should hit softer; dealt={dealt}"
        );
        assert!(
            m.log.iter().any(|l| l.contains("low sync")),
            "log: {:?}",
            m.log
        );
    }

    #[test]
    fn high_sync_can_crit() {
        let mut m = Mission::new_skirmish();
        // Turn 1 / unit 0: sync_roll = (31 + 0) % 100 / 100 = 0.31
        // sync 1.0 → crit_chance 0.25 — no crit at 0.31.
        // Find a turn where roll < 0.25 with sync 1.0.
        m.pilot_mut(0).unwrap().sync = 1.0;
        let mut crit_seen = false;
        for turn in 1..40 {
            m.turn = turn;
            m.mech_mut(0).unwrap().refresh_turn();
            // Reset target torso so we can keep attacking.
            if let Some(limb) = m
                .mech_mut(10)
                .unwrap()
                .limbs
                .iter_mut()
                .find(|l| l.kind == LimbKind::Torso)
            {
                limb.hp = limb.max_hp;
            }
            m.mech_mut(10).unwrap().destroyed = false;
            m.phase = TurnPhase::Player;
            m.log.clear();
            let _ = m.apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 10,
                limb: LimbKind::Torso,
            });
            if m.log.iter().any(|l| l.contains("CRIT")) {
                crit_seen = true;
                break;
            }
        }
        assert!(
            crit_seen,
            "expected a deterministic high-sync crit within 40 turns"
        );
    }

    fn autoplay_loop(m: &mut Mission, max_turns: u32) {
        for _ in 0..max_turns {
            if m.is_won() || m.is_lost() {
                return;
            }
            let player_ids: Vec<u32> = m.living_mechs(Team::Player).map(|x| x.id).collect();
            for pid in player_ids {
                if !m.mech(pid).map(|x| x.can_act()).unwrap_or(false) {
                    continue;
                }
                let from = m.mech(pid).unwrap().position;
                let Some(eid) = m
                    .living_mechs(Team::Enemy)
                    .min_by_key(|e| Grid::manhattan(from, e.position))
                    .map(|e| e.id)
                else {
                    break;
                };
                let in_range = {
                    let a = m.mech(pid).unwrap();
                    let e = m.mech(eid).unwrap();
                    Grid::manhattan(a.position, e.position) <= a.attack_range()
                };
                if in_range {
                    let _ = m.apply_action(Action::Attack {
                        attacker_id: pid,
                        target_id: eid,
                        limb: LimbKind::Torso,
                    });
                } else {
                    let _ = m.apply_action(Action::Wait { unit_id: pid });
                }
            }
            if m.is_won() || m.is_lost() {
                return;
            }
            m.end_player_turn();
        }
    }

    #[test]
    fn refuse_drama_lines_are_eva_flavored() {
        let mut m = Mission::new_skirmish();
        {
            let p = m.pilot_mut(0).unwrap();
            p.stress = 1.0;
            p.loyalty = 0.0;
            p.sync = 0.2;
            p.pending_refuse = true;
        }
        let _ = m
            .apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 10,
                limb: LimbKind::Torso,
            })
            .unwrap();
        let refuse = m
            .log
            .iter()
            .rev()
            .find(|l| l.contains("refuses the attack"))
            .cloned()
            .expect("refuse log");
        assert!(
            refuse.contains("sync collapse") || refuse.contains("I can't"),
            "expected Eva-flavored refuse line, got {refuse}"
        );
        let flash = m.pilot_flash.as_ref().expect("flash");
        assert_eq!(flash.caption(), "ORDER REFUSED");
        assert!(flash.line.contains("refuses the attack"));
        assert!(!flash.dialog.is_empty());
        assert_eq!(flash.pilot_id, 0);
    }

    #[test]
    fn autoplay_style_still_wins_with_at_field() {
        let mut m = Mission::new_skirmish();
        assert_eq!(m.mech(0).unwrap().at_field, 1);
        assert_eq!(m.mech(11).unwrap().at_field, 2);
        autoplay_loop(&mut m, 20);
        assert!(
            m.is_won(),
            "expected victory with player AT Field recharge + Mass field; log={:?}",
            m.log
        );
    }

    #[test]
    fn autoplay_style_still_wins_with_stress_skips() {
        let mut m = Mission::new_skirmish();
        autoplay_loop(&mut m, 20);
        assert!(
            m.is_won(),
            "expected victory even if a pilot skips; log={:?}",
            m.log
        );
    }

    #[test]
    fn autoplay_style_still_wins_with_sync_buffs() {
        let mut m = Mission::new_skirmish();
        // One pilot redlined, one frayed — still a winnable skirmish.
        m.pilot_mut(0).unwrap().sync = 0.95;
        m.pilot_mut(1).unwrap().sync = 0.35;
        autoplay_loop(&mut m, 20);
        assert!(
            m.is_won(),
            "expected victory with sync buffs/penalties; log={:?}",
            m.log
        );
    }

    #[test]
    fn default_skirmish_does_not_telegraph_cores() {
        let m = Mission::new_skirmish();
        assert!(
            m.pending_fx
                .iter()
                .all(|fx| !matches!(fx, CombatFx::CoreFlash { .. })),
            "mid sync should not see cores at start; fx={:?}",
            m.pending_fx
        );
        assert!(m.log.iter().all(|l| !l.contains("sees the pattern")));
    }

    #[test]
    fn high_sync_telegraphs_angel_cores() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.95;
        m.maybe_core_telegraph();
        let flashes: Vec<u32> = m
            .pending_fx
            .iter()
            .filter_map(|fx| match fx {
                CombatFx::CoreFlash { target_id } => Some(*target_id),
                _ => None,
            })
            .collect();
        assert!(flashes.contains(&10), "Splinter core; fx={:?}", m.pending_fx);
        assert!(flashes.contains(&11), "Mass core; fx={:?}", m.pending_fx);
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("sees the pattern")
                    && l.contains("Splinter")
                    && l.contains("Mass")),
            "log: {:?}",
            m.log
        );
    }

    #[test]
    fn first_core_telegraph_sets_portrait_dialog_flash() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.95;
        m.maybe_core_telegraph();
        let flash = m.pilot_flash.as_ref().expect("CoreSight flash");
        assert_eq!(flash.kind, PilotDramaKind::CoreSight);
        assert_eq!(flash.pilot_id, 0);
        assert!(!flash.dialog.is_empty(), "dialog beat");
        assert!(flash.line.contains("sees the pattern"));
        assert!(
            m.pending_fx.iter().any(|fx| matches!(
                fx,
                CombatFx::PilotDrama {
                    kind: PilotDramaKind::CoreSight,
                    ..
                }
            )),
            "PilotDrama CoreSight fx; fx={:?}",
            m.pending_fx
        );
        // Sparse: second telegraph must not replace with another CoreSight spam flash
        // (stress/refuse can overwrite later; here we only re-call telegraph).
        m.pilot_flash = None;
        m.maybe_core_telegraph();
        assert!(
            m.pilot_flash.is_none(),
            "repeat telegraph stays sparse; flash={:?}",
            m.pilot_flash
        );
    }


    #[test]
    fn low_sync_does_not_see_cores() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.30;
        m.pilot_mut(1).unwrap().sync = 0.40;
        m.maybe_core_telegraph();
        assert!(
            m.pending_fx
                .iter()
                .all(|fx| !matches!(fx, CombatFx::CoreFlash { .. })),
            "fx: {:?}",
            m.pending_fx
        );
        assert!(m.log.iter().all(|l| !l.contains("sees the pattern")));
    }

    #[test]
    fn high_sync_attack_flashes_target_core() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.95;
        m.apply_action(Action::Attack {
            attacker_id: 0,
            target_id: 10,
            limb: LimbKind::Torso,
        })
        .unwrap();
        // Damaging high-sync hit cracks the core (sharper than telegraph flash).
        assert!(
            m.pending_fx
                .iter()
                .any(|fx| matches!(fx, CombatFx::CoreCrack { target_id: 10 })),
            "high sync strike should crack Splinter core; fx={:?}",
            m.pending_fx
        );
        assert!(
            m.log.iter().any(|l| l.contains("cracks") && l.contains("core")),
            "log: {:?}",
            m.log
        );
    }

    #[test]
    fn low_sync_attack_does_not_flash_core() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.30;
        m.apply_action(Action::Attack {
            attacker_id: 0,
            target_id: 10,
            limb: LimbKind::Torso,
        })
        .unwrap();
        assert!(
            m.pending_fx
                .iter()
                .all(|fx| !matches!(fx, CombatFx::CoreFlash { .. })),
            "fx: {:?}",
            m.pending_fx
        );
    }

    #[test]
    fn destroyed_angel_is_not_telegraphed() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.95;
        m.mech_mut(10).unwrap().destroyed = true;
        m.maybe_core_telegraph();
        let flashes: Vec<u32> = m
            .pending_fx
            .iter()
            .filter_map(|fx| match fx {
                CombatFx::CoreFlash { target_id } => Some(*target_id),
                _ => None,
            })
            .collect();
        assert!(!flashes.contains(&10));
        assert!(flashes.contains(&11));
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("Mass") && !l.contains("Splinter")),
            "log: {:?}",
            m.log
        );
    }

    #[test]
    fn autoplay_style_still_wins_with_core_telegraph() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.95;
        m.pilot_mut(1).unwrap().sync = 0.90;
        m.maybe_core_telegraph();
        autoplay_loop(&mut m, 20);
        assert!(
            m.is_won(),
            "expected victory with core telegraph; log={:?}",
            m.log
        );
        assert!(
            m.log.iter().any(|l| l.contains("sees the pattern")),
            "high sync autoplay should log pattern sight; log={:?}",
            m.log
        );
    }

    #[test]
    fn high_sync_core_strike_bonus_on_angel() {
        let mut baseline = Mission::new_skirmish();
        // Mid sync reference (no core bonus).
        let before_b = torso_hp(&baseline, 10);
        baseline
            .apply_action(Action::Attack {
                attacker_id: 0,
                target_id: 10,
                limb: LimbKind::Torso,
            })
            .unwrap();
        let mid_dealt = before_b - torso_hp(&baseline, 10);

        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.95;
        let before = torso_hp(&m, 10);
        m.apply_action(Action::Attack {
            attacker_id: 0,
            target_id: 10,
            limb: LimbKind::Torso,
        })
        .unwrap();
        let dealt = before - torso_hp(&m, 10);
        // High sync already buffs; core strike should push further past mid.
        assert!(
            dealt > mid_dealt * 1.15,
            "core strike should outpace mid sync; dealt={dealt} mid={mid_dealt}"
        );
        assert!(
            m.pending_fx
                .iter()
                .any(|fx| matches!(fx, CombatFx::CoreCrack { target_id: 10 })),
            "expected CoreCrack FX; fx={:?}",
            m.pending_fx
        );
        assert!(
            m.log.iter().any(|l| l.contains("cracks") && l.contains("core")),
            "log: {:?}",
            m.log
        );
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("core ×") || l.contains("CORE STRIKE")),
            "attack log should tag core strike; {:?}",
            m.log
        );
    }

    #[test]
    fn mid_sync_no_core_strike_bonus() {
        let mut m = Mission::new_skirmish();
        // Default mid sync.
        assert!(!m.pilot(0).unwrap().can_see_core());
        let before = torso_hp(&m, 10);
        m.apply_action(Action::Attack {
            attacker_id: 0,
            target_id: 10,
            limb: LimbKind::Torso,
        })
        .unwrap();
        let dealt = before - torso_hp(&m, 10);
        assert!((dealt - 28.75).abs() < 0.01, "dealt={dealt}");
        assert!(
            m.pending_fx
                .iter()
                .all(|fx| !matches!(fx, CombatFx::CoreCrack { .. })),
            "fx: {:?}",
            m.pending_fx
        );
        assert!(m.log.iter().all(|l| !l.contains("cracks")));
    }

    #[test]
    fn low_sync_no_core_strike_bonus() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.30;
        m.apply_action(Action::Attack {
            attacker_id: 0,
            target_id: 10,
            limb: LimbKind::Torso,
        })
        .unwrap();
        assert!(
            m.pending_fx
                .iter()
                .all(|fx| !matches!(fx, CombatFx::CoreCrack { .. })),
            "fx: {:?}",
            m.pending_fx
        );
        assert!(m.log.iter().all(|l| !l.contains("cracks")));
        assert!(m.log.iter().all(|l| !l.contains("CORE STRIKE")));
    }

    #[test]
    fn core_strike_skips_when_at_field_absorbs() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.95;
        // Move Coil in range of Mass (id 11) and strike — AT Field absorbs.
        m.mech_mut(0).unwrap().position = IVec2::new(5, 4);
        m.mech_mut(0).unwrap().facing = Facing::North;
        m.apply_action(Action::Attack {
            attacker_id: 0,
            target_id: 11,
            limb: LimbKind::Torso,
        })
        .unwrap();
        assert!(
            m.pending_fx
                .iter()
                .any(|fx| matches!(fx, CombatFx::AtFieldAbsorb { target_id: 11 })),
            "fx: {:?}",
            m.pending_fx
        );
        assert!(
            m.pending_fx
                .iter()
                .all(|fx| !matches!(fx, CombatFx::CoreCrack { .. })),
            "absorb should not crack; fx={:?}",
            m.pending_fx
        );
        // Soft telegraph flash still allowed.
        assert!(
            m.pending_fx
                .iter()
                .any(|fx| matches!(fx, CombatFx::CoreFlash { target_id: 11 })),
            "fx: {:?}",
            m.pending_fx
        );
        assert!(m.log.iter().all(|l| !l.contains("cracks")));
    }

    #[test]
    fn autoplay_style_still_wins_with_core_strike() {
        let mut m = Mission::new_skirmish();
        m.pilot_mut(0).unwrap().sync = 0.95;
        m.pilot_mut(1).unwrap().sync = 0.90;
        m.maybe_core_telegraph();
        autoplay_loop(&mut m, 20);
        assert!(
            m.is_won(),
            "expected victory with core strike bonus; log={:?}",
            m.log
        );
        assert!(
            m.log
                .iter()
                .any(|l| l.contains("cracks") && l.contains("core")),
            "high sync autoplay should crack at least one core; log={:?}",
            m.log
        );
    }
}
