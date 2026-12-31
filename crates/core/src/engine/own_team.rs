//! What the user's XI and formation can carry out, so opponent advice never asks for more.

use super::insights::{avg_players, XiSlotRef};
use crate::data::slot_info;
use crate::data::tested::costs_points;
use crate::types::{Attr, OpponentSector, OwnFlank, OwnTeam, PosGroup, Side, Tactic};

/// A flank this much weaker than the other one is not worth forcing the attack through.
const FLANK_GAP: f32 = 1.3;

pub(super) fn own_team(t: &Tactic, us: &[XiSlotRef<'_>], sectors: &[OpponentSector]) -> OwnTeam {
    let avg = |groups: &[PosGroup], attrs: &[Attr]| {
        let picked: Vec<_> = us
            .iter()
            .filter(|x| groups.contains(&x.group))
            .map(|x| x.p)
            .collect();
        avg_players(&picked, attrs)
    };
    let diff = |key: &str| sectors.iter().find(|s| s.key == key).and_then(|s| s.diff);
    let outfield = [
        PosGroup::Dc,
        PosGroup::DLr,
        PosGroup::WbLr,
        PosGroup::Dm,
        PosGroup::Mc,
        PosGroup::MLr,
        PosGroup::AmLr,
        PosGroup::Amc,
        PosGroup::St,
    ];
    let edge = |key: &str| diff(key).map(|d| d >= 0.0);
    OwnTeam {
        back_passing: avg(
            &[PosGroup::Gk, PosGroup::Dc],
            &[Attr::Pas, Attr::Cmp, Attr::Fir],
        ),
        long_shots: avg(
            &[PosGroup::Mc, PosGroup::Amc, PosGroup::AmLr, PosGroup::St],
            &[Attr::Lon],
        ),
        energy: avg(&outfield, &[Attr::Wor, Attr::Sta, Attr::Acc, Attr::Agg]),
        cb_pace: avg(&[PosGroup::Dc], &[Attr::Pac, Attr::Acc]),
        beats_cbs: edge("cb_pace")
            .zip(edge("cb_air"))
            .map(|(pace, air)| pace || air),
        beats_fbs: edge("fb_def"),
        left: own_flank(t, us, Side::L),
        right: own_flank(t, us, Side::R),
    }
}

fn own_flank(t: &Tactic, us: &[XiSlotRef<'_>], side: Side) -> OwnFlank {
    const ATTACK: [Attr; 5] = [Attr::Dri, Attr::Cro, Attr::Pas, Attr::Acc, Attr::Otb];
    let is_wide = |group: PosGroup| {
        matches!(
            group,
            PosGroup::DLr | PosGroup::WbLr | PosGroup::MLr | PosGroup::AmLr
        )
    };
    let wide: Vec<_> = us
        .iter()
        .filter(|x| x.side == side && is_wide(x.group))
        .map(|x| x.p)
        .collect();
    let rating = |p| avg_players(&[p], &ATTACK).unwrap_or(0.0);
    OwnFlank {
        players: t
            .slots
            .iter()
            .filter_map(|s| slot_info(&t.ip_form, &s.ip_code))
            .filter(|m| m.side == side && is_wide(m.group))
            .count(),
        attack: avg_players(&wide, &ATTACK),
        best: wide
            .iter()
            .max_by(|a, b| rating(a).total_cmp(&rating(b)))
            .map(|p| p.name.clone()),
    }
}

impl OwnTeam {
    /// Whether this XI and shape can carry out a team instruction. What isn't known (no squad
    /// loaded, missing attributes) never blocks it.
    pub fn can_do(&self, key: &str, value: usize) -> bool {
        let at_least = |v: Option<f32>, min: f32| v.is_none_or(|v| v >= min);
        if costs_points(key, value) {
            return false;
        }
        match (key, value) {
            ("buildup" | "goal_kicks", 2) | ("gk_target", 4) => self.beats_cbs != Some(false),
            ("buildup" | "goal_kicks" | "gk_target", 0) => at_least(self.back_passing, 11.0),
            ("width", 3..) => {
                self.left.players > 0 && self.right.players > 0 && self.beats_fbs != Some(false)
            }
            ("crossing", 2..) => self.left.players + self.right.players > 0,
            ("long_shots", 2) => at_least(self.long_shots, 13.0),
            ("trigger", 3..) | ("def_trans", 2) => at_least(self.energy, 12.0),
            ("dline", 3..) => at_least(self.cb_pace, 12.0),
            ("progress", 0) => can_attack_down(&self.left, &self.right),
            ("progress", 3) => can_attack_down(&self.right, &self.left),
            _ => true,
        }
    }
}

fn can_attack_down(flank: &OwnFlank, other: &OwnFlank) -> bool {
    flank.players > 0
        && flank
            .attack
            .zip(other.attack)
            .is_none_or(|(a, b)| a > b - FLANK_GAP)
}
