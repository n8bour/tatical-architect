//! Next-match plan: team-instruction overrides on top of the base tactic, grouped by section.

use crate::data::{ti_by_key, ti_val};
use crate::types::{MatchPlan, Phase, Tactic, TeamInstructionDef};

/// Section of the Team Instructions screen a team instruction belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TiSection {
    InPossession,
    Transition,
    OutOfPossession,
}

impl TiSection {
    pub const ALL: [TiSection; 3] = [Self::InPossession, Self::Transition, Self::OutOfPossession];

    pub fn of(def: &TeamInstructionDef) -> Self {
        match def.phase {
            _ if def.area_pt == "Transição" => Self::Transition,
            Phase::Ip => Self::InPossession,
            Phase::Oop => Self::OutOfPossession,
        }
    }

    /// Section of the instruction `key`; `None` for an unknown key.
    pub fn of_key(key: &str) -> Option<Self> {
        ti_by_key(key).map(Self::of)
    }
}

impl MatchPlan {
    /// Whether this plan was made against `opponent` and changes anything.
    pub fn is_active_for(&self, opponent: &str) -> bool {
        !opponent.is_empty() && self.opponent == opponent && !self.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.ti.is_empty() && self.ois_done.is_empty()
    }

    /// Number of planned team instructions whose value actually differs from `base`.
    pub fn diff_count(&self, base: &Tactic) -> usize {
        self.ti
            .iter()
            .filter(|(k, &v)| ti_val(base, k) != v)
            .count()
    }

    /// Key of an opposition instruction in `ois_done`.
    pub fn oi_key(player_id: &str, oi: &str) -> String {
        format!("{player_id}|{oi}")
    }

    /// `base` with the plan's team instructions on top. A value equal to the instruction's
    /// default is stored as absent, as everywhere else in the app.
    pub fn tactic(&self, base: &Tactic) -> Tactic {
        let mut t = base.clone();
        for (key, &value) in &self.ti {
            match ti_by_key(key) {
                Some(def) if def.def == value => {
                    t.ti.remove(key);
                }
                _ => {
                    t.ti.insert(key.clone(), value);
                }
            }
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::ti_val;

    #[test]
    fn plan_overrides_the_base_and_normalises_defaults() {
        let def = |k| ti_by_key(k).unwrap().def;
        let mut base = Tactic::default();
        base.ti.insert("tempo".into(), 4);
        base.ti.insert("width".into(), 0);
        let mut plan = MatchPlan::default();
        plan.ti.insert("tempo".into(), 0);
        plan.ti.insert("width".into(), def("width"));
        let t = plan.tactic(&base);
        assert_eq!(ti_val(&t, "tempo"), 0);
        assert!(
            !t.ti.contains_key("width"),
            "a default value is stored as absent"
        );
        assert_eq!(
            base.ti.get("tempo"),
            Some(&4),
            "the base tactic is untouched"
        );
    }

    #[test]
    fn sections_split_transitions_from_their_phase() {
        let section = |k| TiSection::of_key(k).unwrap();
        assert_eq!(section("tempo"), TiSection::InPossession);
        assert_eq!(section("att_trans"), TiSection::Transition);
        assert_eq!(section("def_trans"), TiSection::Transition);
        assert_eq!(section("dline"), TiSection::OutOfPossession);
        assert_eq!(TiSection::of_key("nope"), None);
    }

    #[test]
    fn a_plan_is_active_only_for_its_own_opponent() {
        let mut plan = MatchPlan {
            opponent: "Ac. Viseu".into(),
            ..MatchPlan::default()
        };
        assert!(
            !plan.is_active_for("Ac. Viseu"),
            "an empty plan changes nothing"
        );
        plan.ti.insert("tempo".into(), 0);
        assert!(plan.is_active_for("Ac. Viseu"));
        assert!(!plan.is_active_for("Benfica"));
        assert!(!plan.is_active_for(""));
    }
}
