//! In-memory command records, owned by the app. These survive a mission
//! reset and are never written back into a mission.
// facility blocks, research progress and manufacturing queues are not implemented yet.

use crate::combat::Mission;

const FUNDS_S: u32 = 1000;
const FUNDS_A: u32 = 800;
const FUNDS_B: u32 = 600;
const FUNDS_C: u32 = 400;
const FREE_TURNS: u32 = 3;
const COST_PER_TURN: u32 = 25;
const COST_PER_CITY_DAMAGE: u32 = 2;
const COST_PER_EVA_LOST: u32 = 100;
const MIN_MISSION_FUNDS: u32 = 100;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MissionResult {
    pub won: bool,
    pub rank: char,
    pub turns: u32,
    pub city_damage: f32,
    pub evas_lost: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PilotRecord {
    pub name: String,
    pub sync: f32,
    pub stress: f32,
    pub loyalty: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Base {
    pub(crate) funds: u32,
    /// All ended missions, including defeats.
    pub(crate) missions_completed: u32,
    pub(crate) last_result: Option<MissionResult>,
    pub(crate) city_integrity: f32,
    pub(crate) pilots: Vec<PilotRecord>,
    recorded: bool,
    // facility blocks, research progress
}

/// Funds awarded for one ended mission.
pub(crate) fn mission_funds(
    won: bool,
    rank: char,
    turns: u32,
    city_damage: f32,
    evas_lost: u32,
) -> u32 {
    if !won {
        return 0;
    }
    let reward = match rank {
        'S' => FUNDS_S,
        'A' => FUNDS_A,
        'B' => FUNDS_B,
        _ => FUNDS_C,
    };
    let cost = turns
        .saturating_sub(FREE_TURNS)
        .saturating_mul(COST_PER_TURN)
        .saturating_add(
            (city_damage.clamp(0.0, 100.0).round() as u32).saturating_mul(COST_PER_CITY_DAMAGE),
        )
        .saturating_add(evas_lost.saturating_mul(COST_PER_EVA_LOST));
    reward.saturating_sub(cost).max(MIN_MISSION_FUNDS)
}

impl Base {
    pub fn new() -> Self {
        Self {
            funds: 0,
            missions_completed: 0,
            last_result: None,
            city_integrity: 100.0,
            pilots: Vec::new(),
            recorded: false,
        }
    }

    /// Record the current mission's result once.
    pub(crate) fn record(&mut self, mission: &Mission, result: MissionResult) -> bool {
        if self.recorded || !(mission.is_won() || mission.is_lost()) {
            return false;
        }
        let awarded = mission_funds(
            result.won,
            result.rank,
            result.turns,
            result.city_damage,
            result.evas_lost,
        );
        self.funds = self.funds.saturating_add(awarded);
        self.missions_completed = self.missions_completed.saturating_add(1);
        self.last_result = Some(result);
        self.city_integrity = mission.city_hp;
        self.pilots = mission
            .pilots
            .iter()
            .map(|p| PilotRecord {
                name: p.name.clone(),
                sync: p.sync,
                stress: p.stress,
                loyalty: p.loyalty,
            })
            .collect();
        self.recorded = true;
        true
    }

    /// Last recorded mission's damage, for the surface view. None if no
    /// mission has ended. Does not modify the record.
    pub(crate) fn surface_scars(&self) -> Option<(u32, f32)> {
        self.last_result.as_ref()?;
        Some((
            self.missions_completed,
            (100.0 - self.city_integrity).clamp(0.0, 100.0),
        ))
    }

    /// Allow the next mission to be recorded, keeping all previous records.
    pub(crate) fn begin_mission(&mut self) {
        self.recorded = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::Team;

    fn won_mission() -> Mission {
        let mut m = Mission::new_skirmish();
        for mech in &mut m.mechs {
            if mech.team == Team::Enemy {
                mech.destroyed = true;
            }
        }
        m
    }

    #[test]
    fn mission_funds_depend_on_rank_and_costs() {
        assert_eq!(mission_funds(true, 'S', 3, 0.0, 0), 1000);
        assert_eq!(mission_funds(true, 'A', 3, 0.0, 0), 800);
        assert_eq!(mission_funds(true, 'B', 6, 11.0, 0), 600 - 75 - 22);
        assert_eq!(mission_funds(true, 'C', 4, 10.0, 1), 400 - 25 - 20 - 100);
        assert_eq!(
            mission_funds(true, 'C', u32::MAX, 100.0, u32::MAX),
            MIN_MISSION_FUNDS
        );
    }

    #[test]
    fn recording_is_idempotent_until_the_next_mission() {
        let mut base = Base::new();
        let result = MissionResult {
            won: true,
            rank: 'B',
            turns: 6,
            city_damage: 11.0,
            evas_lost: 0,
        };
        assert!(!base.record(&Mission::new_skirmish(), result.clone()));
        assert_eq!(base, Base::new());

        let mut m = won_mission();
        m.city_hp = 89.0;
        m.pilots[0].sync = 0.82;
        m.pilots[0].stress = 0.35;
        m.pilots[0].loyalty = 0.75;
        assert!(base.record(&m, result.clone()));
        assert_eq!(base.funds, 503);
        assert_eq!(base.missions_completed, 1);
        assert_eq!(base.last_result, Some(result.clone()));
        assert_eq!(base.city_integrity, 89.0);
        assert_eq!(
            base.pilots[0],
            PilotRecord {
                name: "Nori".into(),
                sync: 0.82,
                stress: 0.35,
                loyalty: 0.75
            }
        );

        let saved = base.clone();
        m.city_hp = 50.0;
        assert!(!base.record(&m, result.clone()));
        assert_eq!(base, saved);

        base.begin_mission();
        let mut expected = saved;
        expected.recorded = false;
        assert_eq!(base, expected);
        assert!(base.record(&m, result));
        assert_eq!(base.missions_completed, 2);
        assert_eq!(base.funds, 1006);
        assert_eq!(base.city_integrity, 50.0);
    }

    #[test]
    fn lost_missions_are_recorded_too() {
        let mut base = Base::new();
        let mut m = Mission::new_skirmish();
        m.city_hp = 0.0;
        let result = MissionResult {
            won: false,
            rank: 'C',
            turns: 34,
            city_damage: 100.0,
            evas_lost: 0,
        };
        assert!(base.record(&m, result));
        assert_eq!(base.city_integrity, 0.0);
        assert_eq!(base.funds, 0);
    }

    #[test]
    fn defeat_is_recorded_without_changing_funds() {
        for rank in ['S', 'A', 'B', 'C'] {
            assert_eq!(mission_funds(false, rank, 1, 0.0, 0), 0);
        }
        // A victory with the same C rank still earns funds.
        assert_eq!(mission_funds(true, 'C', 3, 0.0, 0), FUNDS_C);

        let mut base = Base::new();
        assert!(base.record(
            &won_mission(),
            MissionResult {
                won: true,
                rank: 'S',
                turns: 3,
                city_damage: 0.0,
                evas_lost: 0,
            }
        ));
        base.begin_mission();

        let mut lost = Mission::new_skirmish();
        for mech in &mut lost.mechs {
            if mech.team == Team::Player {
                mech.destroyed = true;
            }
        }
        let result = MissionResult {
            won: false,
            rank: 'C',
            turns: 4,
            city_damage: 0.0,
            evas_lost: 2,
        };
        assert!(base.record(&lost, result.clone()));
        assert_eq!(base.last_result, Some(result));
        assert_eq!(base.funds, 1000);
        assert_eq!(base.missions_completed, 2);
    }
}
