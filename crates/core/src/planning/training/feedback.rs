//! Keeps individual training in line with what players complain about in FM: a focus or
//! out-of-possession role they reject is not recommended again until they are a year older.

use super::additional_focus;
use super::optimizer::pick_additional_focus;
use crate::data::{l, role_by_id};
use crate::types::{
    IndividualTrainingRec, Lang, LivePlayerTraining, LiveTraining, Player, TrainingComplaint,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// FM's id for "None" in out-of-possession role training.
pub const NO_OOP_TRAINING: i32 = 50;
/// FM's id for "None" in Additional Focus.
const NO_FOCUS: i32 = -1;
/// FM may keep showing a complaint after the training changes, so a setting is only blamed once it
/// has been in place this long. Two weeks is this app's own choice.
const SETTLE_DAYS: i64 = 14;

/// A training setting and the game day it was first seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Held {
    id: i32,
    since: i64,
}

impl Held {
    /// Updates `held` with what FM holds on `day`; true when it has been in place long enough to
    /// be what the player complains about. A first sight counts as long-standing, and so does a
    /// date before the last one (another save).
    fn settled(held: &mut Option<Self>, id: i32, day: i64) -> bool {
        let since = match *held {
            Some(h) if day < h.since => day - SETTLE_DAYS,
            Some(h) if h.id == id => h.since,
            Some(_) => day,
            None => day - SETTLE_DAYS,
        };
        *held = Some(Self { id, since });
        day - since >= SETTLE_DAYS
    }
}

/// What one player has rejected so far.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlayerFeedback {
    /// Age when this was recorded; a birthday gives every option another chance.
    age: u8,
    focus: Option<Held>,
    oop: Option<Held>,
    rejected_focuses: BTreeSet<i32>,
    rejected_oop: BTreeSet<i32>,
    /// Too much extra training: first the out-of-possession role goes, then the focus.
    drop_oop: bool,
    drop_focus: bool,
    /// Complains about the team's fitness sessions, which individual training cannot fix.
    fitness_load: bool,
}

impl PlayerFeedback {
    fn learn(
        &mut self,
        live: &LivePlayerTraining,
        complaints: &BTreeSet<TrainingComplaint>,
        day: i64,
    ) {
        let focus_settled = Held::settled(&mut self.focus, live.focus_id, day);
        let oop_settled = live
            .oop_id
            .is_some_and(|id| Held::settled(&mut self.oop, id, day));
        let oop = live.oop_id.filter(|&id| id != NO_OOP_TRAINING);

        self.fitness_load = complaints.contains(&TrainingComplaint::FitnessLoad);
        if complaints.contains(&TrainingComplaint::Focus)
            && focus_settled
            && live.focus_id != NO_FOCUS
        {
            self.rejected_focuses.insert(live.focus_id);
        }
        if complaints.contains(&TrainingComplaint::OopRole) && oop_settled {
            self.rejected_oop.extend(oop);
        }
        if complaints.contains(&TrainingComplaint::ExtraLoad) && oop_settled {
            self.drop_oop = true;
            self.drop_focus |= oop.is_none() && focus_settled;
        }
    }

    fn start_new_year(&mut self, age: u8) {
        *self = Self {
            age,
            focus: self.focus,
            oop: self.oop,
            ..Self::default()
        };
    }

    fn rejects_oop(&self, id: i32) -> bool {
        self.drop_oop || self.rejected_oop.contains(&id)
    }
}

/// Training feedback per player id, kept between sessions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TrainingFeedback(BTreeMap<String, PlayerFeedback>);

impl TrainingFeedback {
    /// Learns from a fresh FM read. Without a game date nothing can be blamed, so nothing changes;
    /// players whose happiness FM did not return are left as they were.
    pub fn learn(&mut self, squad: &[Player], live: &LiveTraining) {
        let Some(day) = live.day else { return };
        for player in squad {
            let Some(now) = live.players.get(&player.id) else {
                continue;
            };
            let Some(complaints) = &now.complaints else {
                continue;
            };
            let entry = self.0.entry(player.id.clone()).or_default();
            let age = player.age.map_or(entry.age, |a| a as u8);
            if age != entry.age {
                entry.start_new_year(age);
            }
            entry.learn(now, complaints, day);
        }
    }
}

/// Replaces what players rejected in `recs` and notes why.
pub fn heed_feedback(
    recs: &mut [IndividualTrainingRec],
    players: &[Player],
    feedback: &TrainingFeedback,
    lang: Lang,
) {
    let by_id: HashMap<&str, &Player> = players.iter().map(|p| (p.id.as_str(), p)).collect();
    for rec in recs {
        let (Some(&player), Some(said)) = (
            by_id.get(rec.player_id.as_str()),
            feedback.0.get(&rec.player_id),
        ) else {
            continue;
        };
        rec.feedback_note = note(said, rec.oop_training_id, lang);
        replace_focus(rec, player, said, lang);
        if said.rejects_oop(rec.oop_training_id) {
            rec.oop_training_id = NO_OOP_TRAINING;
            rec.oop_training_label = "None";
        }
    }
}

fn replace_focus(
    rec: &mut IndividualTrainingRec,
    player: &Player,
    said: &PlayerFeedback,
    lang: Lang,
) {
    let Some(ip_role) = role_by_id(rec.ip_role_id) else {
        return;
    };
    let picked = (!said.drop_focus)
        .then(|| pick_additional_focus(player, ip_role, &said.rejected_focuses, lang))
        .flatten();
    if let Some(focus) = picked {
        rec.set_focus(focus.spec, focus.attrs, focus.reason);
        return;
    }
    let none = additional_focus(NO_FOCUS).expect("ADDITIONAL_FOCUSES lists None");
    let why = l(lang, "Sem foco extra por agora.", "No extra focus for now.");
    rec.set_focus(none, Vec::new(), why.to_string());
}

/// What the player said and what changed because of it.
fn note(said: &PlayerFeedback, oop_id: i32, lang: Lang) -> Option<String> {
    let fitness = said.fitness_load.then(|| {
        l(
            lang,
            "Queixa-se do treino físico da equipa: mudar o foco não resolve.",
            "Complains about the team's fitness sessions: changing the focus won't help.",
        )
    });
    let parts: Vec<String> = [
        rejected_note(said, lang),
        oop_note(said, oop_id, lang).map(str::to_string),
        fitness.map(str::to_string),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn rejected_note(said: &PlayerFeedback, lang: Lang) -> Option<String> {
    let names: Vec<&str> = said
        .rejected_focuses
        .iter()
        .filter_map(|&id| additional_focus(id))
        .map(|f| lang.pick(f.pt, f.en))
        .collect();
    let label = l(lang, "O jogador rejeitou:", "The player rejected:");
    (!names.is_empty()).then(|| format!("{label} {}.", names.join(", ")))
}

fn oop_note(said: &PlayerFeedback, oop_id: i32, lang: Lang) -> Option<&'static str> {
    if said.drop_oop {
        return Some(l(
            lang,
            "Queixou-se de demasiado treino extra: carga reduzida.",
            "Complained about too much extra training: load reduced.",
        ));
    }
    said.rejects_oop(oop_id).then(|| {
        l(
            lang,
            "O treino do papel sem bola já não dá resultados: retirado.",
            "Out-of-possession role training gives no more results: removed.",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::audit::audit_tactic;
    use crate::engine::scoring::FitMode;
    use crate::types::{ScheduleMode, Tactic};
    use TrainingComplaint::{ExtraLoad, FitnessLoad, Focus, OopRole};

    struct Save {
        tactic: Tactic,
        squad: Vec<Player>,
        feedback: TrainingFeedback,
        who: String,
        day: i64,
    }

    impl Save {
        fn new() -> Self {
            let (tactic, squad) = super::super::tests::test_squad_and_tactic();
            let who = tactic.slots.last().unwrap().pid.clone().unwrap();
            let feedback = TrainingFeedback::default();
            Self {
                tactic,
                squad,
                feedback,
                who,
                day: 1_000,
            }
        }

        fn rec(&self) -> IndividualTrainingRec {
            let (t, ps, mode) = (&self.tactic, &self.squad, FitMode::Pure);
            let audit = audit_tactic(t, ps, mode, Lang::En);
            let schedule = ScheduleMode::OneMatch;
            let mut plan =
                super::super::optimize_training(t, ps, &audit, schedule, mode, None, Lang::En);
            heed_feedback(&mut plan.individual, ps, &self.feedback, Lang::En);
            plan.individual
                .into_iter()
                .find(|r| r.player_id == self.who)
                .unwrap()
        }

        /// `days` later, FM reports `complaints` while the player trains what `rec` says.
        fn read(
            &mut self,
            days: i64,
            rec: &IndividualTrainingRec,
            complaints: &[TrainingComplaint],
        ) {
            self.day += days;
            let player = LivePlayerTraining {
                focus_id: rec.focus_id,
                oop_id: Some(rec.oop_training_id),
                complaints: Some(complaints.iter().copied().collect()),
            };
            let live = LiveTraining {
                day: Some(self.day),
                players: HashMap::from([(self.who.clone(), player)]),
            };
            self.feedback.learn(&self.squad, &live);
        }
    }

    #[test]
    fn a_new_focus_is_only_rejected_once_it_has_settled() {
        let mut save = Save::new();
        let first = save.rec();
        save.read(0, &first, &[Focus]);
        let second = save.rec();
        assert_ne!(second.focus_id, first.focus_id);
        assert_eq!(
            second.oop_training_id, first.oop_training_id,
            "only the focus was rejected"
        );

        // Applied: FM still shows the old complaint, which is not about the second focus.
        save.read(0, &second, &[Focus]);
        save.read(7, &second, &[Focus]);
        assert_eq!(save.rec().focus_id, second.focus_id);

        // Months later he complains again, with no quiet read in between.
        save.read(90, &second, &[Focus]);
        let third = save.rec().focus_id;
        assert!(third != first.focus_id && third != second.focus_id);
    }

    #[test]
    fn each_complaint_changes_only_its_cause() {
        let mut save = Save::new();
        let plan = save.rec();
        save.read(0, &plan, &[FitnessLoad]);
        let same = save.rec();
        assert_eq!(
            (same.focus_id, same.oop_training_id),
            (plan.focus_id, plan.oop_training_id)
        );
        assert!(same.feedback_note.is_some());

        save.read(7, &plan, &[OopRole]);
        let no_oop = save.rec();
        assert_eq!(
            (no_oop.focus_id, no_oop.oop_training_id),
            (plan.focus_id, NO_OOP_TRAINING)
        );
    }

    #[test]
    fn too_much_extra_training_drops_the_role_first_and_then_the_focus() {
        let mut save = Save::new();
        let plan = save.rec();
        save.read(0, &plan, &[ExtraLoad]);
        let lighter = save.rec();
        assert_eq!(
            (lighter.focus_id, lighter.oop_training_id),
            (plan.focus_id, NO_OOP_TRAINING)
        );

        save.read(0, &lighter, &[ExtraLoad]);
        assert_eq!(save.rec().focus_id, plan.focus_id);
        save.read(30, &lighter, &[ExtraLoad]);
        assert_eq!(save.rec().focus_id, NO_FOCUS);
    }

    #[test]
    fn overload_without_a_role_in_fm_never_adds_one() {
        let mut save = Save::new();
        let mut in_fm = save.rec();
        in_fm.oop_training_id = NO_OOP_TRAINING;
        save.read(0, &in_fm, &[ExtraLoad]);
        let next = save.rec();
        assert_eq!(
            (next.focus_id, next.oop_training_id),
            (NO_FOCUS, NO_OOP_TRAINING)
        );
    }

    #[test]
    fn a_birthday_forgives_only_what_he_no_longer_complains_about() {
        let mut save = Save::new();
        let first = save.rec();
        save.read(0, &first, &[Focus]);
        for (complaints, forgiven) in [(&[Focus][..], false), (&[][..], true)] {
            for p in &mut save.squad {
                p.age = p.age.map(|a| a + 1.0);
            }
            save.read(30, &first, complaints);
            assert_eq!(save.rec().feedback_note.is_none(), forgiven);
        }
    }

    #[test]
    fn an_older_date_from_another_save_does_not_block_learning() {
        let mut save = Save::new();
        let first = save.rec();
        save.read(0, &first, &[]);
        save.read(-900, &first, &[Focus]);
        assert_ne!(save.rec().focus_id, first.focus_id);
    }
}
