use super::*;
use crate::types::{
    AttrLookup, BridgeContext, BridgeError, BridgeRoutine, BridgeRoutineOption, BridgeRoutineSlot, BridgeTransport,
    Foot, Player, PosGroup, SetPiecePlan,
};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

impl<T: BridgeTransport> FmbClient<T> {
    // ---- Set Pieces ----

    /// Replace FM's left-foot and right-foot taker lists for one set-piece kind.
    pub fn set_takers(
        &mut self,
        c: BridgeContext,
        kind: i32,
        left: &[i64],
        right: &[i64],
    ) -> Result<(), BridgeError> {
        let pairs = FmbIds::sp_pairs(c);
        let any = left.first().or_else(|| right.first()).copied().unwrap_or(0);
        let entry = |list: i32, index: i64, person: i64| {
            dyn_ref(vec![
                dyn_num(FmbIds::SP_KEY_KIND, kind),
                dyn_num(FmbIds::SP_KEY_LIST, list),
                dyn_num(FmbIds::KEY_SEL, index),
                dyn_entry(FmbIds::KEY_PERSON, FmbIds::REF_PERSON, person_ref(person)),
            ])
        };
        for list in 0..2 {
            for _ in 0..8 {
                self.send(
                    FmbIds::SP_EV_REMOVE,
                    "SetPieceReference",
                    &pairs,
                    &entry(list, 0, any),
                )?;
            }
        }
        let as_list = |ps: &[i64]| -> Value {
            Value::Array(
                ps.iter()
                    .map(|&x| json!(["SI.Bindable.DynamicReference", entry(2, x & 0xFF_FFFF, x)]))
                    .collect(),
            )
        };
        if !left.is_empty() {
            self.send(FmbIds::SP_EV_ADD_LEFT, "SetPieceReference", &pairs, &as_list(left))?;
        }
        if !right.is_empty() {
            self.send(FmbIds::SP_EV_ADD_RIGHT, "SetPieceReference", &pairs, &as_list(right))?;
        }
        Ok(())
    }

    /// Apply corner & direct free-kick takers per foot, corner technique (inswing/outswing),
    /// and corner aim target (far post / short).
    pub fn apply_takers(
        &mut self,
        c: BridgeContext,
        plan: &SetPiecePlan,
        squad: &[Player],
        person_of: &HashMap<String, i64>,
    ) -> Result<Vec<String>, BridgeError> {
        let mut field: Vec<(&Player, i64)> = Vec::new();
        for x in &plan.xi {
            if x.group == PosGroup::Gk {
                continue;
            }
            let Some(p) = squad.iter().find(|p| p.id == x.player_id) else {
                continue;
            };
            let Some(uid) = p.meta.uid.as_deref() else {
                continue;
            };
            let Some(&person) = person_of.get(uid) else {
                continue;
            };
            field.push((p, person));
        }
        if field.is_empty() {
            return Err(BridgeError::State(
                self.l(
                    "Nenhum jogador do XI encontrado no FM: o plantel tem de vir do save do clube que treina.",
                    "No XI player found in FM: the squad must come from the save of the club you manage.",
                )
                .to_string(),
            ));
        }

        let pick = |score: fn(&Player) -> f32, foot: Foot| -> Vec<(&Player, i64)> {
            let mut sorted = field.clone();
            sorted.sort_by(|a, b| {
                score(b.0)
                    .partial_cmp(&score(a.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let with_foot: Vec<(&Player, i64)> = sorted
                .iter()
                .copied()
                .filter(|(p, _)| matches!(p.foot_side(), Some(f) if f == foot || f == Foot::B))
                .collect();
            let chosen = if with_foot.is_empty() {
                sorted
            } else {
                with_foot
            };
            chosen.into_iter().take(2).collect()
        };

        type TakerScoreFn = fn(&Player) -> f32;
        let mut done = Vec::new();
        let kinds: [(i32, TakerScoreFn, &str); 2] = [
            (
                FmbIds::SP_KIND_CORNER,
                sp_corner_score,
                self.l("Cantos", "Corners"),
            ),
            (
                FmbIds::SP_KIND_FREE_KICK,
                sp_fk_direct_score,
                self.l("Livres directos", "Direct free kicks"),
            ),
        ];
        for (kind, score, label) in kinds {
            let l = pick(score, Foot::L);
            let r = pick(score, Foot::R);
            let l_ids: Vec<i64> = l.iter().map(|&(_, id)| id).collect();
            let r_ids: Vec<i64> = r.iter().map(|&(_, id)| id).collect();
            self.set_takers(c, kind, &l_ids, &r_ids)?;
            let l_names = l
                .iter()
                .map(|(p, _)| short_name(&p.name))
                .collect::<Vec<_>>()
                .join(", ");
            let r_names = r
                .iter()
                .map(|(p, _)| short_name(&p.name))
                .collect::<Vec<_>>()
                .join(", ");
            done.push(format!(
                "{label}: {l_names} ({}) · {r_names} ({})",
                self.l("pé esquerdo", "left foot"),
                self.l("pé direito", "right foot"),
            ));
        }

        let pairs = FmbIds::sp_pairs(c);
        let air = plan.air_top >= 14.0;
        let tab_rec = dyn_ref(vec![
            dyn_num(FmbIds::KEY_NUMBER, 0),
            dyn_str(FmbIds::KEY_PAYLOAD, "Corners"),
        ]);
        self.write("SetPieceReference", &pairs, FmbIds::SP_PROP_TYPE, &tab_rec)?;
        self.transport.sleep_ms(500);
        let tech = if air {
            FmbIds::SP_TECH_INSWING
        } else {
            FmbIds::SP_TECH_OUTSWING
        };
        self.send(
            FmbIds::SP_EV_TECHNIQUE,
            "SetPieceReference",
            &pairs,
            &json!(["SI.Core.DynamicNumber", tech.to_string()]),
        )?;
        done.push(
            if air {
                self.l("Cantos: em curva para dentro", "Corners: inswinging")
            } else {
                self.l("Cantos: em curva para fora", "Corners: outswinging")
            }
            .to_string(),
        );

        let tz = if air {
            FmbIds::SP_TARGET_FAR_POST
        } else {
            FmbIds::SP_TARGET_SHORT
        };
        let target_rec = dyn_ref(vec![
            dyn_str(FmbIds::KEY_PAYLOAD, FmbIds::sp_target_label(tz)),
            dyn_num(FmbIds::KEY_NUMBER, tz),
        ]);
        self.send(FmbIds::SP_EV_TARGET, "SetPieceReference", &pairs, &target_rec)?;
        done.push(
            if air {
                self.l("Cantos: procurar o 2.º poste", "Corners: aim for the far post")
            } else {
                self.l("Cantos: curtos", "Corners: short")
            }
            .to_string(),
        );
        Ok(done)
    }

    /// Routines need `READAT` (plugin >= 0.3).
    pub fn can_routines(&self) -> bool {
        self.state
            .as_ref()
            .map(|st| version_at_least(&st.version, 0, 3, 0))
            .unwrap_or(false)
    }

    /// Read the set-piece routine currently shown on FM's Set Pieces screen (`READAT auto`).
    /// Returns `Ok(None)` when the screen is not open (`kind < 0`).
    pub fn read_routine(&mut self, c: BridgeContext) -> Result<Option<BridgeRoutine>, BridgeError> {
        let pairs = FmbIds::sp_pairs(c);
        let res = self.read_at(
            &[("SetPieceReference", &pairs, FmbIds::SP_ROUTINE_PROP)],
            Some("auto"),
        )?;
        let Some(r) = res.first().and_then(|v| v.as_ref()) else {
            return Ok(None);
        };
        let kind = Self::num_i32(Self::field(Some(r), FmbIds::SP_ROUTINE_KIND), -1);
        if kind < 0 {
            return Ok(None);
        }
        let opt_of = |rec: Option<&Value>| -> BridgeRoutineOption {
            let inner = Self::field(rec, FmbIds::KEY_NUMBER);
            BridgeRoutineOption {
                id: Self::num_i32(Self::field(inner, FmbIds::SP_ROUTINE_OPTION), -1),
                label: Self::field(rec, FmbIds::KEY_PAYLOAD)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            }
        };
        let mut slots = Vec::new();
        for box_key in [FmbIds::SP_ROUTINE_IN_BOX, FmbIds::SP_ROUTINE_OUT_BOX] {
            for g in Self::items(Self::field(Some(r), box_key)) {
                let group = Self::num_i32(Self::field(Some(g), FmbIds::SP_ROUTINE_GROUP), -1);
                for s in Self::items(Self::field(Some(g), FmbIds::SP_ROUTINE_SLOTS)) {
                    let cur = opt_of(Self::field(Some(s), FmbIds::SP_ROUTINE_CURRENT));
                    let options = Self::items(Self::field(Some(s), FmbIds::SP_ROUTINE_OPTIONS))
                        .into_iter()
                        .map(|o| opt_of(Self::field(Some(o), FmbIds::SP_ROUTINE_OPT_ITEM)))
                        .filter(|o| o.id >= 0)
                        .collect();
                    slots.push(BridgeRoutineSlot {
                        group,
                        slot: Self::num_i32(Self::field(Some(s), FmbIds::SP_ROUTINE_SLOT), -1),
                        name: Self::field(Some(s), FmbIds::SP_ROUTINE_NAME)
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        person: Self::pair(
                            Self::field(Some(s), FmbIds::SP_ROUTINE_PERSON),
                            FmbIds::KEY_PERSON_ID,
                        ),
                        option: cur.id,
                        label: cur.label,
                        options,
                    });
                }
            }
        }
        let side = Self::num_i32(Self::field(Some(r), FmbIds::SP_ROUTINE_SIDE), 0);
        Ok(Some(BridgeRoutine { kind, side, slots }))
    }

    /// Set a single set-piece routine slot's instruction.
    pub fn set_instruction(
        &mut self,
        c: BridgeContext,
        kind: i32,
        slot: &BridgeRoutineSlot,
        opt: &BridgeRoutineOption,
    ) -> Result<String, BridgeError> {
        let pairs = FmbIds::sp_pairs(c);
        let rec = dyn_ref(vec![
            dyn_str(FmbIds::KEY_PAYLOAD, &opt.label),
            dyn_entry(
                FmbIds::KEY_NUMBER,
                "SI.Bindable.DynamicReference",
                dyn_ref(vec![
                    dyn_num(FmbIds::SP_ROUTINE_GROUP, slot.group),
                    dyn_num(FmbIds::SP_ROUTINE_SLOT, slot.slot),
                    dyn_num(FmbIds::SP_ROUTINE_OPTION, opt.id),
                    dyn_num(FmbIds::SP_ROUTINE_KIND, kind),
                    dyn_num(FmbIds::SP_ROUTINE_FLAG, 0),
                ]),
            ),
        ]);
        self.send(FmbIds::SP_ROUTINE_EV, "SetPieceReference", &pairs, &rec)
    }

    /// Apply the app's corner plan to one FM routine (attacking or defending), slot by slot.
    pub fn apply_routine(
        &mut self,
        c: BridgeContext,
        plan: &SetPiecePlan,
        routine: &BridgeRoutine,
        squad: &[Player],
        person_of: &HashMap<String, i64>,
    ) -> Result<Vec<String>, BridgeError> {
        let att = routine.kind == FmbIds::SP_KIND_ATT_CORNER;
        let rows = if att { &plan.attack } else { &plan.defend };
        // Preserve insertion order for missing-player reporting.
        let mut role_of: HashMap<i64, (&[i32], &str, &str)> = HashMap::new();
        let mut role_order: Vec<i64> = Vec::new();
        for r in rows {
            if r.key == "taker" {
                continue;
            }
            let Some(p) = squad.iter().find(|p| p.id == r.player_id) else {
                continue;
            };
            let Some(uid) = p.meta.uid.as_deref() else {
                continue;
            };
            let Some(&person) = person_of.get(uid) else {
                continue;
            };
            let norm_key = normalize_sp_role_key(&r.key);
            if let Some(prefs) = FmbIds::sp_role_prefs(att, norm_key) {
                if !role_of.contains_key(&person) {
                    role_order.push(person);
                }
                role_of.insert(person, (prefs, p.name.as_str(), r.label.as_str()));
            }
        }

        let mut done: Vec<String> = Vec::new();
        let mut kept: Vec<String> = Vec::new();
        for s in &routine.slots {
            let Some((prefs, player_name, role_label)) = role_of.remove(&s.person) else {
                continue;
            };
            let opt = prefs
                .iter()
                .find_map(|&id| s.options.iter().find(|o| o.id == id));
            let who = short_name(player_name);
            let Some(opt) = opt else {
                kept.push(format!("{who} ({role_label})"));
                continue;
            };
            if opt.id != s.option {
                self.set_instruction(c, routine.kind, s, opt)?;
            }
            done.push(format!("{who}: {}", opt.label));
        }

        let title = if att {
            self.l("Canto ofensivo", "Attacking corner")
        } else {
            self.l("Canto defensivo", "Defending corner")
        };
        let summary = if done.is_empty() {
            self.l("nada a mudar", "nothing to change").to_string()
        } else {
            done.join(" · ")
        };
        let mut out = vec![format!("{title}: {summary}")];
        if !kept.is_empty() {
            out.push(format!(
                "{}{}",
                self.lang.pick(
                    &format!("{title}: sem instrução compatível na categoria do FM para "),
                    &format!("{title}: no matching instruction in FM's category for "),
                ),
                kept.join(", ")
            ));
        }
        let missing: Vec<String> = role_order
            .into_iter()
            .filter_map(|pid| role_of.get(&pid).map(|&(_, name, _)| short_name(name)))
            .collect();
        if !missing.is_empty() {
            out.push(format!(
                "{}{}{}",
                self.lang.pick(
                    &format!("{title}: o FM não escalou "),
                    &format!("{title}: FM didn't put "),
                ),
                missing.join(", "),
                self.l(
                    " nesta rotina (escolhe pelos seus rankings)",
                    " in this routine (it picks from its own rankings)",
                )
            ));
        }
        Ok(out)
    }

    /// Apply full set-piece plan: takers + technique + aim, then poll FM's Set Pieces screen
    /// for both attacking and defending corner routines.
    pub fn apply_set_pieces(
        &mut self,
        plan: &SetPiecePlan,
        squad: &[Player],
        mut say: impl FnMut(&str),
    ) -> Result<Vec<String>, BridgeError> {
        self.status(true);
        let c = self.context()?;
        let person_of = self.persons_of(c)?;
        say(self.l("A aplicar os marcadores", "Applying the takers"));
        let mut done = self.apply_takers(c, plan, squad, &person_of)?;
        if !self.can_routines() {
            done.push(
                self.l(
                    "Rotinas dos cantos: precisam do Tactical Bible Bridge 0.3 ou mais recente.",
                    "Corner routines: need Tactical Bible Bridge 0.3 or newer.",
                )
                .to_string(),
            );
            return Ok(done);
        }
        let mut need: BTreeSet<i32> = [FmbIds::SP_KIND_ATT_CORNER, FmbIds::SP_KIND_DEF_CORNER]
            .into_iter()
            .collect();
        let t0 = Instant::now();
        let mut polls = 0usize;
        while !need.is_empty() && t0.elapsed() < self.routine_timeout {
            if let Some(max_p) = self.routine_max_polls {
                if polls >= max_p {
                    break;
                }
            }
            polls += 1;
            let r = self.read_routine(c)?;
            if let Some(routine) = r.as_ref() {
                if need.contains(&routine.kind) {
                    say(if routine.kind == FmbIds::SP_KIND_ATT_CORNER {
                        self.l("A aplicar o canto ofensivo", "Applying the attacking corner")
                    } else {
                        self.l("A aplicar o canto defensivo", "Applying the defending corner")
                    });
                    let lines = self.apply_routine(c, plan, routine, squad, &person_of)?;
                    done.extend(lines);
                    need.remove(&routine.kind);
                    continue;
                }
            }
            let prompt = match r {
                None => self.l(
                    "No FM, abra Táticas › Bolas paradas › Cantos",
                    "In FM, open Tactics › Set Pieces › Corners",
                ),
                Some(ref rt)
                    if need.contains(&FmbIds::SP_KIND_DEF_CORNER)
                        && rt.kind == FmbIds::SP_KIND_ATT_CORNER =>
                {
                    self.l(
                        "No FM, carregue em Defender (cantos)",
                        "In FM, click Defending (corners)",
                    )
                }
                Some(ref rt)
                    if need.contains(&FmbIds::SP_KIND_ATT_CORNER)
                        && rt.kind == FmbIds::SP_KIND_DEF_CORNER =>
                {
                    self.l(
                        "No FM, carregue em Atacar (cantos)",
                        "In FM, click Attacking (corners)",
                    )
                }
                Some(_) => self.l(
                    "No FM, abra o separador Cantos",
                    "In FM, open the Corners tab",
                ),
            };
            say(prompt);
            self.transport.sleep_ms(1_200);
        }
        if !need.is_empty() {
            let missing_names: Vec<&str> = need
                .iter()
                .map(|&k| {
                    if k == FmbIds::SP_KIND_ATT_CORNER {
                        self.l("o canto ofensivo", "the attacking corner")
                    } else {
                        self.l("o canto defensivo", "the defending corner")
                    }
                })
                .collect();
            done.push(format!(
                "{}{}{}",
                self.l(
                    "Rotinas: o tempo acabou antes de abrir ",
                    "Routines: timed out before opening ",
                ),
                missing_names.join(self.l(" e ", " and ")),
                self.l(" no FM.", " in FM."),
            ));
        }
        Ok(done)
    }

}
