use super::*;
use crate::views::tactic_start::start_tactic;
use crate::views::training::take_live_training;
use crate::state::{BackendBridgeTransport, NavSection, TeamTab, ToastAction, ToastKind};
use crate::ArchitectApp;

use std::collections::{BTreeMap, HashMap, HashSet};
use ta_core::data::l;
use ta_core::engine::hungarian::auto_pick_xi;
use ta_core::live::{parse_save_tactics, SaveTactics};
use ta_core::types::{
    Lang, Player,
};

/// Lists the tactics of the save just read and opens the one selected in FM.
/// A tactic the user generated, opened or changed stays open.
pub(crate) fn take_save_tactics(app: &mut ArchitectApp, text: &str, cx: &mut Context<ArchitectApp>) {
    let read = parse_save_tactics(text, &app.state.squad);
    let replaceable = !app.state.has_tactic() || app.state.is_auto_tactic();
    let selected = read.selected.filter(|_| replaceable);
    if let Some(warning) = save_tactics_warning(&read, app.state.lang) {
        app.state.set_toast(warning, ToastKind::Warn);
    }
    app.state.save_tactics = read.tactics;
    if let Some(ix) = selected {
        start_tactic(app, app.state.save_tactics[ix].clone(), cx);
        app.state.auto_tactic = Some(app.state.tactic.clone());
    }
}

fn save_tactics_warning(read: &SaveTactics, lang: Lang) -> Option<String> {
    let mut parts = Vec::new();
    if !read.skipped.is_empty() {
        let label = lang.pick(
            "Táticas do save com uma formação que a app não tem:",
            "Tactics in the save with a shape the app doesn't have:",
        );
        parts.push(format!("{label} {}.", read.skipped.join(", ")));
    }
    if read.unknown_roles > 0 {
        let label = lang.pick(
            "Papéis não reconhecidos nas táticas do save, trocados pelo papel base:",
            "Roles not recognised in the save's tactics, replaced by the basic role:",
        );
        parts.push(format!("{label} {}.", read.unknown_roles));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

pub(super) fn flatten_json_players_to_tsv(raw: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    let arr = val
        .as_array()
        .or_else(|| val.get("players").and_then(|v| v.as_array()))?;
    if arr.is_empty() {
        return None;
    }

    fn flatten_obj(
        v: &serde_json::Value,
        prefix: &str,
        out: &mut BTreeMap<String, String>,
    ) {
        if let Some(map) = v.as_object() {
            for (k, child) in map {
                let key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{}_{}", prefix, k)
                };
                if child.is_object() {
                    flatten_obj(child, &key, out);
                } else if let Some(a) = child.as_array() {
                    let joined: Vec<String> = a
                        .iter()
                        .map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string()))
                        .collect();
                    out.insert(key, joined.join(", "));
                } else if let Some(s) = child.as_str() {
                    out.insert(key, s.replace('\t', " "));
                } else if !child.is_null() {
                    out.insert(key, child.to_string());
                }
            }
        }
    }

    let mut rows = Vec::with_capacity(arr.len());
    let mut keys = Vec::new();
    let mut key_set = HashSet::new();
    for item in arr {
        let mut flat = BTreeMap::new();
        flatten_obj(item, "", &mut flat);
        for k in flat.keys() {
            if key_set.insert(k.clone()) {
                keys.push(k.clone());
            }
        }
        rows.push(flat);
    }
    let mut lines = Vec::with_capacity(rows.len() + 1);
    lines.push(keys.join("\t"));
    for r in rows {
        let cols: Vec<String> = keys
            .iter()
            .map(|k| r.get(k).cloned().unwrap_or_default())
            .collect();
        lines.push(cols.join("\t"));
    }
    Some(lines.join("\n"))
}

/// Fetches the live managed-club squad and each player's current training focus from FM27 on a
/// background thread.
pub(crate) fn spawn_refresh_squad_from_fm(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.training_ui.bridge_running || app.state.training_season_busy {
        return;
    }
    app.training_ui.bridge_running = true;
    let lang = app.state.lang;
    app.state.set_busy(
        l(lang, "A ler o plantel do FM…", "Reading squad from FM…"),
        Some(0.4),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                let squad_res = client.read_squad(|_| {}).map(|r| {
                    let focuses = client.read_player_training(&r.players);
                    (r, focuses)
                });
                let person_ids = client.person_id_cache().clone();
                (squad_res, person_ids)
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.training_ui.bridge_running = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                (Ok((mut r, focuses)), person_ids) if !r.players.is_empty() => {
                    this.state.bridge_person_ids.extend(person_ids);
                    // Keep fmsave-only extras by unique_id: previous squad first, then scout DB.
                    fill_save_extras(&mut r.players, &this.state.squad, false);
                    if let Some(db) = &this.state.scout_db {
                        let uniqs: HashSet<&str> =
                            r.players.iter().filter_map(|p| p.uniq.as_deref()).collect();
                        let extras: Vec<Player> = db
                            .players
                            .iter()
                            .filter(|sp| sp.uniq.as_deref().is_some_and(|u| uniqs.contains(u)))
                            .map(|sp| sp.to_player())
                            .collect();
                        fill_save_extras(&mut r.players, &extras, false);
                    }
                    // When the bridge couldn't intersect PROP_TRAINING_PLAYERS, cross-check against
                    // the save DB / previous squad so players loaned out elsewhere stay marked away.
                    if !r.training_filtered {
                        let live_club = r.club.trim();
                        let prev_by_uniq: HashMap<String, (String, bool)> = this
                            .state
                            .squad
                            .iter()
                            .filter_map(|p| {
                                let u = p.uniq.as_deref()?;
                                let c = p.club.as_deref()?;
                                Some((u.to_string(), (c.to_string(), p.loan == Some(true))))
                            })
                            .collect();
                        let db_by_uniq: HashMap<String, (String, bool)> = this
                            .state
                            .scout_db
                            .as_ref()
                            .map(|db| {
                                db.players
                                    .iter()
                                    .filter_map(|sp| {
                                        let u = sp.uniq.as_deref()?;
                                        (!sp.club.is_empty()).then(|| (u.to_string(), (sp.club.clone(), sp.loan)))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        for p in &mut r.players {
                            let Some(u) = p.uniq.as_deref() else { continue };
                            let save_info = db_by_uniq.get(u).or_else(|| prev_by_uniq.get(u));
                            if let Some((save_club, is_loan)) = save_info {
                                if *is_loan
                                    && !live_club.is_empty()
                                    && !save_club.trim().eq_ignore_ascii_case(live_club)
                                {
                                    p.club = Some(save_club.clone());
                                    p.meta.club = Some(save_club.clone());
                                    p.loan = Some(true);
                                }
                            }
                        }
                    }
                    let count = r.players.len();
                    let club = r.club.clone();
                    replace_squad(
                        this,
                        r.players,
                        l(lang, "FM ao vivo (ponte)", "FM live (bridge)").to_string(),
                        Some(club.clone()),
                        cx,
                    );
                    this.state.persist();
                    let suffix = if club.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", club)
                    };
                    let mut msg = match lang {
                        Lang::Pt => format!("Plantel atualizado do FM{}: {} jogadores.", suffix, count),
                        Lang::En => format!("Squad refreshed from FM{}: {} players.", suffix, count),
                    };
                    let mut kind = ToastKind::Success;
                    if !r.training_filtered {
                        msg.push(' ');
                        msg.push_str(l(
                            lang,
                            "(Lista de treino indisponível — emprestados verificados pelo save.)",
                            "(Training list unavailable — loaned-out players checked against the save.)",
                        ));
                        kind = ToastKind::Warn;
                    }
                    if let Err(err) = focuses {
                        let what = l(lang, "Focos de treino não lidos", "Training focuses not read");
                        msg.push_str(&format!(" {what}: {err}"));
                        kind = ToastKind::Warn;
                    } else if let Ok(live) = focuses {
                        take_live_training(this, live);
                    }
                    this.state.set_toast_action(
                        msg,
                        kind,
                        ToastAction::navigate(
                            lang.pick("Gerar tática", "Generate tactic"),
                            NavSection::Team,
                            Some(TeamTab::Generator),
                            None,
                        ),
                    );
                }
                (Ok(_), person_ids) => {
                    this.state.bridge_person_ids.extend(person_ids);
                    this.state.set_toast(
                        l(
                            lang,
                            "Nenhum jogador com atributos foi lido do FM.",
                            "No players with attributes were read from FM.",
                        ),
                        ToastKind::Warn,
                    );
                }
                (Err(err), _) => {
                    this.state.set_toast_action(
                        err.to_string(),
                        ToastKind::Error,
                        ToastAction::navigate(
                            lang.pick("Abrir Definições", "Open Settings"),
                            NavSection::Settings,
                            None,
                            None,
                        ),
                    );
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// Fetches the next scheduled opponent from FM27 via `FmbClient::next_opponent` and matches
/// player `unique_id`s against the loaded Scouting DB.
pub(crate) fn spawn_next_opponent_from_fm(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    app.state.set_busy(
        l(
            lang,
            "A procurar o próximo adversário no FM…",
            "Finding the next opponent in FM…",
        ),
        Some(0.4),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                let next_res = client.next_opponent();
                let person_ids = client.person_id_cache().clone();
                (next_res, person_ids)
            })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                (Ok(None), person_ids) => {
                    this.state.bridge_person_ids.extend(person_ids);
                    this.state.set_toast(
                        l(
                            lang,
                            "O FM não tem um próximo jogo marcado.",
                            "FM has no next match scheduled.",
                        ),
                        ToastKind::Warn,
                    );
                }
                (Ok(Some(nx)), person_ids) => {
                    this.state.bridge_person_ids.extend(person_ids);
                    let Some(db) = &this.state.scout_db else {
                        this.state.set_toast_action(
                            format!(
                                "{}: {} — {}",
                                l(lang, "Próximo adversário detetado", "Next opponent detected"),
                                nx.name,
                                l(
                                    lang,
                                    "carregue a base de dados em Prospeção primeiro (ou importe o CSV deles).",
                                    "load the Scouting database first (or import their CSV)."
                                )
                            ),
                            ToastKind::Warn,
                            ToastAction::navigate(
                                lang.pick("Abrir Prospeção", "Open Scouting"),
                                NavSection::Scouting,
                                None,
                                None,
                            ),
                        );
                        cx.notify();
                        return;
                    };
                    let by_uid: HashMap<&str, usize> = db
                        .players
                        .iter()
                        .enumerate()
                        .filter_map(|(i, p)| p.uniq.as_deref().map(|u| (u, i)))
                        .collect();
                    let matched: Vec<Player> = nx
                        .uniqs
                        .iter()
                        .filter_map(|u| by_uid.get(u.as_str()).copied())
                        .map(|idx| {
                            let mut p = db.players[idx].to_player();
                            p.club = Some(nx.name.clone());
                            p.meta.club = Some(nx.name.clone());
                            p
                        })
                        .collect();
                    if matched.len() < 11 {
                        this.state.set_toast(
                            match lang {
                                Lang::Pt => format!(
                                    "Só encontrei {} jogadores do {} na base de dados do save.",
                                    matched.len(),
                                    nx.name
                                ),
                                Lang::En => format!(
                                    "Only found {} {} players in the save database.",
                                    matched.len(),
                                    nx.name
                                ),
                            },
                            ToastKind::Warn,
                        );
                    } else {
                        let count = matched.len();
                        let key = match nx.fixture_key.as_deref() {
                            Some(fk) if !fk.is_empty() => format!("fm:{}:{fk}", nx.team),
                            _ => format!("fm:{}", nx.team),
                        };
                        let prev_key = this.state.opponent_key.clone();
                        if this
                            .state
                            .set_opponent_with_key(matched, nx.name.clone(), Some(key))
                        {
                            sync_animated_pitch(this, cx);
                        }
                        if this.state.opponent_key != prev_key {
                            this.team_ui.clear_opponent_ui();
                        }
                        this.state.persist();
                        this.state.set_toast(
                            match lang {
                                Lang::Pt => format!("Próximo adversário: {} ({} jogadores).", nx.name, count),
                                Lang::En => format!("Next opponent: {} ({} players).", nx.name, count),
                            },
                            ToastKind::Success,
                        );
                    }
                }
                (Err(err), _) => {
                    this.state.set_toast_action(
                        err.to_string(),
                        ToastKind::Error,
                        ToastAction::navigate(
                            lang.pick("Abrir Definições", "Open Settings"),
                            NavSection::Settings,
                            None,
                            None,
                        ),
                    );
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// Loads the deterministic 22-player sample squad and auto-picks the XI of a loaded tactic.
pub(crate) fn load_sample_squad(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let ps = make_sample_squad();
    app.state.squad = ps;
    app.training_ui.live_te = None;
    app.training_ui.live_training.clear();
    app.state.squad_source = l(lang, "exemplo (fictício)", "sample (fictional)").to_string();
    app.state.my_club.clear();
    auto_pick_xi(&mut app.state.tactic, &app.state.squad, app.state.fit_mode);
    sync_animated_pitch(app, cx);
    app.state.persist();
    app.state.set_toast(
        l(
            lang,
            "Plantel de exemplo carregado (22 jogadores fictícios).",
            "Sample squad loaded (22 fictional players).",
        ),
        ToastKind::Success,
    );
    cx.notify();
}


