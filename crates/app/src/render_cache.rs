//! Per-view memoization cache keyed by exact input snapshots so GPUI frames
//! skip recomputing `audit_tactic`, `synergy_report`, `optimize_training`, and
//! squad `best_roles` on hover, scroll, or toast ticks.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use ta_core::engine::audit::audit_tactic_with_league;
use ta_core::engine::synergy::synergy_report;
use ta_core::planning::training::{heed_feedback, TrainingFeedback};
use ta_core::planning::{best_roles, opponent_formations, optimize_training, OpponentFormation};
use ta_core::types::{
    AuditReport, FitMode, Lang, LeagueContext, LiveTacticalEffectiveness, OpponentReport,
    OptimizedTrainingPlan, Phase, Player, PosGroup, Role, ScheduleMode, SynergyReport, Tactic,
};

type RoleList = Vec<(PosGroup, &'static Role, u8)>;

struct AuditEntry {
    tactic: Tactic,
    squad: Vec<Player>,
    fit_mode: FitMode,
    league: Option<LeagueContext>,
    lang: Lang,
    report: Rc<AuditReport>,
}

struct SynergyEntry {
    tactic: Tactic,
    squad: Vec<Player>,
    lang: Lang,
    report: Rc<SynergyReport>,
}

struct TrainingEntry {
    tactic: Tactic,
    squad: Vec<Player>,
    mode: ScheduleMode,
    fit_mode: FitMode,
    league: Option<LeagueContext>,
    live_te: Option<LiveTacticalEffectiveness>,
    feedback: TrainingFeedback,
    lang: Lang,
    audit: Rc<AuditReport>,
    plan: Rc<OptimizedTrainingPlan>,
}

struct FormationsEntry {
    tactic: Tactic,
    squad: Vec<Player>,
    opponent: OpponentReport,
    fit_mode: FitMode,
    lang: Lang,
    formations: Rc<Vec<OpponentFormation>>,
}

struct SquadRolesEntry {
    squad: Vec<Player>,
    fit_mode: FitMode,
    by_player: HashMap<String, (RoleList, RoleList)>,
}

/// Non-persisted memoization cache owned by [`crate::ArchitectApp`].
#[derive(Default)]
pub struct RenderCache {
    audit: RefCell<Option<AuditEntry>>,
    synergy: RefCell<Option<SynergyEntry>>,
    training: RefCell<Option<TrainingEntry>>,
    squad_roles: RefCell<Option<SquadRolesEntry>>,
    formations: RefCell<Option<FormationsEntry>>,
}

impl RenderCache {
    pub fn audit(
        &self,
        tactic: &Tactic,
        squad: &[Player],
        fit_mode: FitMode,
        league: Option<&LeagueContext>,
        lang: Lang,
    ) -> Rc<AuditReport> {
        {
            let guard = self.audit.borrow();
            if let Some(e) = guard.as_ref() {
                if e.fit_mode == fit_mode
                    && e.lang == lang
                    && e.league.as_ref() == league
                    && e.tactic == *tactic
                    && e.squad.as_slice() == squad
                {
                    return Rc::clone(&e.report);
                }
            }
        }
        let report = Rc::new(audit_tactic_with_league(tactic, squad, fit_mode, league, lang));
        *self.audit.borrow_mut() = Some(AuditEntry {
            tactic: tactic.clone(),
            squad: squad.to_vec(),
            fit_mode,
            league: league.cloned(),
            lang,
            report: Rc::clone(&report),
        });
        report
    }

    pub fn synergy(&self, tactic: &Tactic, squad: &[Player], lang: Lang) -> Rc<SynergyReport> {
        {
            let guard = self.synergy.borrow();
            if let Some(e) = guard.as_ref() {
                if e.lang == lang && e.tactic == *tactic && e.squad.as_slice() == squad {
                    return Rc::clone(&e.report);
                }
            }
        }
        let report = Rc::new(synergy_report(tactic, squad, lang));
        *self.synergy.borrow_mut() = Some(SynergyEntry {
            tactic: tactic.clone(),
            squad: squad.to_vec(),
            lang,
            report: Rc::clone(&report),
        });
        report
    }

    #[allow(clippy::too_many_arguments)]
    pub fn training(
        &self,
        tactic: &Tactic,
        squad: &[Player],
        mode: ScheduleMode,
        fit_mode: FitMode,
        league: Option<&LeagueContext>,
        live_te: Option<&LiveTacticalEffectiveness>,
        feedback: &TrainingFeedback,
        lang: Lang,
    ) -> (Rc<AuditReport>, Rc<OptimizedTrainingPlan>) {
        {
            let guard = self.training.borrow();
            if let Some(e) = guard.as_ref() {
                if e.mode == mode
                    && e.fit_mode == fit_mode
                    && e.lang == lang
                    && e.league.as_ref() == league
                    && e.live_te.as_ref() == live_te
                    && e.feedback == *feedback
                    && e.tactic == *tactic
                    && e.squad.as_slice() == squad
                {
                    return (Rc::clone(&e.audit), Rc::clone(&e.plan));
                }
            }
        }
        let audit = self.audit(tactic, squad, fit_mode, league, lang);
        let mut plan = optimize_training(tactic, squad, &audit, mode, fit_mode, live_te, lang);
        heed_feedback(&mut plan.individual, squad, feedback, lang);
        let plan = Rc::new(plan);
        *self.training.borrow_mut() = Some(TrainingEntry {
            tactic: tactic.clone(),
            squad: squad.to_vec(),
            mode,
            fit_mode,
            league: league.cloned(),
            live_te: live_te.cloned(),
            feedback: feedback.clone(),
            lang,
            audit: Rc::clone(&audit),
            plan: Rc::clone(&plan),
        });
        (audit, plan)
    }

    pub fn opponent_formations(
        &self,
        tactic: &Tactic,
        squad: &[Player],
        opponent: &OpponentReport,
        fit_mode: FitMode,
        lang: Lang,
    ) -> Rc<Vec<OpponentFormation>> {
        if let Some(e) = self.formations.borrow().as_ref() {
            if e.fit_mode == fit_mode
                && e.lang == lang
                && e.tactic == *tactic
                && e.opponent == *opponent
                && e.squad.as_slice() == squad
            {
                return Rc::clone(&e.formations);
            }
        }
        let formations = Rc::new(opponent_formations(tactic, squad, opponent, fit_mode, lang));
        *self.formations.borrow_mut() = Some(FormationsEntry {
            tactic: tactic.clone(),
            squad: squad.to_vec(),
            opponent: opponent.clone(),
            fit_mode,
            lang,
            formations: Rc::clone(&formations),
        });
        formations
    }

    /// Returns cached top-3 `(IP, OOP)` roles for every player in `squad`.
    pub fn squad_top3_roles(&self, squad: &[Player], fit_mode: FitMode) -> impl Fn(&str) -> (RoleList, RoleList) + '_ {
        {
            let guard = self.squad_roles.borrow();
            let hit = guard
                .as_ref()
                .is_some_and(|e| e.fit_mode == fit_mode && e.squad.as_slice() == squad);
            if !hit {
                drop(guard);
                let mut by_player = HashMap::with_capacity(squad.len());
                for p in squad {
                    by_player.insert(
                        p.id.clone(),
                        (
                            best_roles(p, Phase::Ip, 3, fit_mode),
                            best_roles(p, Phase::Oop, 3, fit_mode),
                        ),
                    );
                }
                *self.squad_roles.borrow_mut() = Some(SquadRolesEntry {
                    squad: squad.to_vec(),
                    fit_mode,
                    by_player,
                });
            }
        }
        move |pid: &str| {
            self.squad_roles
                .borrow()
                .as_ref()
                .and_then(|e| e.by_player.get(pid).cloned())
                .unwrap_or_default()
        }
    }
}
