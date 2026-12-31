//! FM27 `.fm` save discovery and `fmsave` export (managed squad + cached scouting DB).
//!
//! Reads `.fm` saves read-only (falling back to a temporary copy only if direct reading
//! fails) — never writes to or modifies the user's save files.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Metadata about a discovered `.fm` save file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveInfo {
    pub path: String,
    pub name: String,
    pub modified: u64,
    pub size: u64,
}

/// Output of exporting the managed club's squad CSV from a `.fm` save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveExport {
    pub save: String,
    pub modified: u64,
    pub content: String,
    pub runner: String,
}

/// Output of exporting the entire save player database + nations + save info JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveDb {
    pub save: String,
    pub modified: u64,
    pub squad: String,
    pub players: String,
    pub nations: String,
    /// `uid,general,domestic,domestic_higher,foreign` release-clause fees; empty when the
    /// Python exporter is unavailable (CLI fallback).
    pub clauses: String,
    /// `club_uid,month,transfer_budget_remaining,wage_budget_weekly,wage_payroll_weekly` of the
    /// user's club in its latest month, as stored; header only (or empty) when unknown.
    pub budget: String,
    /// `player_uid,buyer_uid,buyer,fee,instalments,conditional,sell_on,status` of the open bids for
    /// the user's players; header only (or empty) when there are none.
    pub offers: String,
    /// `competition_id,competition_name,source,objective,club_uid,club_name,position,played,points,goals_for,goals_against`
    /// of the managed club's domestic league; header only (or empty) when unknown.
    pub league: String,
    /// JSON list of the first team's tactics (`ta_core::live::parse_save_tactics`); empty when unknown.
    pub tactics: String,
    pub info: String,
    pub runner: String,
    pub cached: bool,
}

/// Ordered fallback runners for invoking `fmsave`.
/// Tries direct installs, then cached offline `uvx` before online `uvx` (no PyPI `@latest` check per call).
pub const FMSAVE_RUNNERS: [(&str, &[&str]); 5] = [
    ("fmsave", &[]),
    ("py", &["-m", "fmsave"]),
    ("python", &["-m", "fmsave"]),
    ("uvx", &["--offline", "fmsave"]),
    ("uvx", &["fmsave"]),
];

const PYTHON_DB_RUNNERS: [(&str, &[&str]); 4] = [
    ("py", &[]),
    ("python", &[]),
    ("uvx", &["--offline", "--with", "fmsave", "python"]),
    ("uvx", &["--with", "fmsave", "python"]),
];

static CACHED_FMSAVE_RUNNER: OnceLock<usize> = OnceLock::new();
static CACHED_PYTHON_DB_RUNNER: OnceLock<usize> = OnceLock::new();

const FMSAVE_UPDATE_INTERVAL_SECS: u64 = 86_400;
const FMSAVE_UPDATE_META: &str = "fmsave_update.meta";

const PYTHON_DB_EXPORT_SCRIPT: &str = include_str!("fmsave_export.py");

/// Matches `SCOUT_COLUMNS` in the scouting engine. If `fmsave` rejects any column name,
/// `export_save_db` automatically falls back to exporting all columns.
pub const DB_COLUMNS: &str = "uid,unique_id,name,age,nation_id,height_cm,ability_current,ability_potential,ability_potential_range_code,reputation_current,reputation_world,club_uid,club_name,club_nation_id,club_reputation,on_loan,loan_parent_club_name,transfer_value,contract_wage,contract_end,contract_squad_status,left_foot,right_foot,positions_gk,positions_dl,positions_dc,positions_dr,positions_dm,positions_ml,positions_mc,positions_mr,positions_aml,positions_amc,positions_amr,positions_stc,positions_wbl,positions_wbr,personality_ambition,personality_professionalism,personality_pressure,personality_loyalty,personality_temperament,personality_adaptability,personality_sportsmanship,personality_controversy,attributes_crossing,attributes_dribbling,attributes_finishing,attributes_heading,attributes_long_shots,attributes_marking,attributes_off_the_ball,attributes_passing,attributes_penalty_taking,attributes_tackling,attributes_vision,attributes_handling,attributes_aerial_reach,attributes_command_of_area,attributes_communication,attributes_kicking,attributes_throwing,attributes_anticipation,attributes_decisions,attributes_one_on_ones,attributes_positioning,attributes_reflexes,attributes_first_touch,attributes_technique,attributes_flair,attributes_corners,attributes_teamwork,attributes_work_rate,attributes_long_throws,attributes_eccentricity,attributes_rushing_out,attributes_punching,attributes_acceleration,attributes_free_kick_taking,attributes_strength,attributes_stamina,attributes_pace,attributes_jumping_reach,attributes_leadership,attributes_dirtiness,attributes_balance,attributes_bravery,attributes_consistency,attributes_aggression,attributes_agility,attributes_important_matches,attributes_injury_proneness,attributes_versatility,attributes_natural_fitness,attributes_determination,attributes_composure,attributes_concentration";

fn modified_secs(p: &Path) -> u64 {
    fs::metadata(p)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Standard FM27 save directories across Windows (Documents / Documentos / OneDrive) and macOS.
pub fn save_dirs(custom: Option<&str>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(c) = custom {
        let trimmed = c.trim();
        if !trimmed.is_empty() {
            out.push(PathBuf::from(trimmed));
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    for var in ["USERPROFILE", "HOME"] {
        if let Ok(h) = std::env::var(var) {
            for docs in ["Documents", "Documentos"] {
                roots.push(PathBuf::from(&h).join(docs));
                roots.push(PathBuf::from(&h).join("OneDrive").join(docs));
            }
            roots.push(PathBuf::from(&h).join("Library").join("Application Support"));
        }
    }
    if let Ok(od) = std::env::var("OneDrive") {
        for docs in ["Documents", "Documentos"] {
            roots.push(PathBuf::from(&od).join(docs));
        }
    }
    for r in roots {
        let p = r
            .join("Sports Interactive")
            .join("Football Manager 27")
            .join("games");
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// Returns the most recently modified `.fm` file across the given directories.
pub fn latest_save_in_dirs(dirs: &[PathBuf]) -> Option<SaveInfo> {
    let mut best: Option<(u64, PathBuf)> = None;
    for dir in dirs {
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_fm = path
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| x.eq_ignore_ascii_case("fm"))
                .unwrap_or(false);
            if !is_fm {
                continue;
            }
            let m = modified_secs(&path);
            let newer = match &best {
                Some((bm, _)) => m > *bm,
                None => true,
            };
            if newer {
                best = Some((m, path));
            }
        }
    }
    best.map(|(m, path)| SaveInfo {
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        size: fs::metadata(&path).map(|md| md.len()).unwrap_or(0),
        path: path.display().to_string(),
        modified: m,
    })
}

/// Returns the most recently modified FM27 `.fm` save in standard (or custom) folders.
pub fn latest_save(custom_dir: Option<&str>) -> Option<SaveInfo> {
    let dirs = save_dirs(custom_dir);
    latest_save_in_dirs(&dirs)
}

/// Whether the auto-poller should re-read `latest`: it is newer than the last save read, has not
/// already been attempted (a failed read is not retried until the save changes again), and is
/// unchanged since the previous poll (`prev`), i.e. FM has finished writing it.
pub fn save_needs_reload(
    latest: &SaveInfo,
    prev: Option<&SaveInfo>,
    last_read: u64,
    last_attempt: u64,
) -> bool {
    latest.modified > last_read && latest.modified != last_attempt && prev == Some(latest)
}

/// Helper-tool command with the user's current `PATH` (see `tool_path`), windowless on Windows.
fn hidden_command(exe: &str) -> Command {
    let mut cmd = Command::new(exe);
    cmd.env("PATH", crate::tool_path::tool_path());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd
}

fn runner_label(exe: &str, prefix: &[&str]) -> String {
    format!("{} {}", exe, prefix.join(" ")).trim().to_string()
}

fn stderr_tail(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr)
        .lines()
        .rfind(|l| !l.trim().is_empty())
        .unwrap_or("failed")
        .to_string()
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn atomic_write(target: &Path, tmp_ext: &str, bytes: &[u8]) -> Result<(), String> {
    let tmp = target.with_extension(tmp_ext);
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        e.to_string()
    })
}

fn fmsave_exec(
    args: &[OsString],
    out: Option<&Path>,
    prefer: Option<usize>,
) -> Result<(usize, Vec<u8>), String> {
    let mut order: Vec<usize> = Vec::with_capacity(FMSAVE_RUNNERS.len());
    for cand in [prefer, CACHED_FMSAVE_RUNNER.get().copied()].into_iter().flatten() {
        if cand < FMSAVE_RUNNERS.len() && !order.contains(&cand) {
            order.push(cand);
        }
    }
    for j in 0..FMSAVE_RUNNERS.len() {
        if !order.contains(&j) {
            order.push(j);
        }
    }
    let mut errors: Vec<String> = Vec::new();
    for i in order {
        let (exe, prefix) = FMSAVE_RUNNERS[i];
        if let Some(o) = out {
            let _ = fs::remove_file(o);
        }
        let mut cmd = hidden_command(exe);
        cmd.args(prefix.iter()).args(args.iter());
        match cmd.output() {
            Ok(o) if o.status.success() && out.map(|p| p.is_file()).unwrap_or(true) => {
                let data = match out {
                    Some(p) => fs::read(p).map_err(|e| e.to_string())?,
                    None => o.stdout,
                };
                let _ = CACHED_FMSAVE_RUNNER.set(i);
                return Ok((i, data));
            }
            Ok(o) => errors.push(format!("{} {}: {}", exe, prefix.join(" "), stderr_tail(&o.stderr))),
            Err(e) => errors.push(format!("{} {}: {}", exe, prefix.join(" "), e)),
        }
    }
    Err(errors.join(" | "))
}

fn run_python_db_export(
    save_target: &Path,
    main_outs: [&Path; 4],
    extra_outs: [&Path; 5],
) -> Result<String, String> {
    let mut order: Vec<usize> = Vec::with_capacity(PYTHON_DB_RUNNERS.len());
    if let Some(&cached) = CACHED_PYTHON_DB_RUNNER.get() {
        if cached < PYTHON_DB_RUNNERS.len() {
            order.push(cached);
        }
    }
    for j in 0..PYTHON_DB_RUNNERS.len() {
        if !order.contains(&j) {
            order.push(j);
        }
    }
    let mut errors: Vec<String> = Vec::new();
    for i in order {
        let (exe, prefix) = PYTHON_DB_RUNNERS[i];
        for out in main_outs.iter().chain(&extra_outs) {
            let _ = fs::remove_file(out);
        }

        let mut cmd = hidden_command(exe);
        cmd.args(prefix.iter())
            .arg("-c")
            .arg(PYTHON_DB_EXPORT_SCRIPT)
            .arg(save_target)
            .args(main_outs)
            .arg(DB_COLUMNS)
            .args(extra_outs);
        match cmd.output() {
            Ok(o) if o.status.success() && main_outs[0].is_file() => {
                let _ = CACHED_PYTHON_DB_RUNNER.set(i);
                return Ok(runner_label(exe, prefix));
            }
            Ok(o) => errors.push(format!("{} {}: {}", exe, prefix.join(" "), stderr_tail(&o.stderr))),
            Err(e) => errors.push(format!("{} {}: {}", exe, prefix.join(" "), e)),
        }
    }
    Err(errors.join(" | "))
}

fn with_readonly_or_copy<T>(
    src: &Path,
    tmp: &Path,
    mut op: impl FnMut(&Path) -> Result<T, String>,
) -> Result<T, String> {
    match op(src) {
        Ok(val) => Ok(val),
        Err(direct_err) => {
            let copy = tmp.join("save_copia.fm");
            if fs::copy(src, &copy).is_err() {
                return Err(direct_err);
            }
            let res = op(&copy);
            let _ = fs::remove_file(&copy);
            res
        }
    }
}

fn read_lossy(p: &Path) -> String {
    fs::read(p)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default()
}

pub(crate) fn cache_temp_dir() -> PathBuf {
    std::env::temp_dir().join("fm27-tactical-bible")
}

/// Returns `true` if `fmsave_update.meta` in `tmp` is missing or more than 24h older than `now_secs`.
pub(crate) fn fmsave_update_due_in_cache(tmp: &Path, now_secs: u64) -> bool {
    let Ok(text) = fs::read_to_string(tmp.join(FMSAVE_UPDATE_META)) else {
        return true;
    };
    let Ok(last_secs) = text.trim().parse::<u64>() else {
        return true;
    };
    now_secs.saturating_sub(last_secs) > FMSAVE_UPDATE_INTERVAL_SECS
}

/// Returns `true` if `fmsave` has not been checked for updates in the last 24 hours.
pub fn fmsave_update_due() -> bool {
    fmsave_update_due_in_cache(&cache_temp_dir(), now_epoch_secs())
}

fn extract_cmd_output(output: &std::process::Output) -> String {
    let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if out.is_empty() {
        stderr_tail(&output.stderr)
    } else {
        out
    }
}

/// Reads the currently cached `uvx fmsave` version without hitting the network.
fn cached_uvx_fmsave_version() -> Option<String> {
    let out = hidden_command("uvx")
        .args(["--offline", "fmsave", "--version"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v = extract_cmd_output(&out);
    (!v.is_empty()).then_some(v)
}

pub(crate) fn update_fmsave_in_cache(tmp: &Path) -> Result<String, String> {
    // `--refresh-package fmsave` refreshes the exact `fmsave` cache entry used by both
    // `uvx fmsave` and `uvx --with fmsave python`. Fall back to `fmsave@latest` for older `uv`.
    let output = match hidden_command("uvx")
        .args(["--refresh-package", "fmsave", "fmsave", "--version"])
        .output()
    {
        Ok(o) if o.status.success() => o,
        _ => hidden_command("uvx")
            .args(["fmsave@latest", "--version"])
            .output()
            .map_err(|e| format!("Não consegui correr uvx fmsave: {}", e))?,
    };
    if !output.status.success() {
        return Err(format!(
            "uvx fmsave falhou: {}",
            stderr_tail(&output.stderr)
        ));
    }
    let version = extract_cmd_output(&output);
    fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    let stamp = now_epoch_secs().to_string();
    let _ = fs::write(tmp.join(FMSAVE_UPDATE_META), stamp);
    Ok(version)
}

/// Refreshes the cached `uvx` `fmsave` package and records the 24h update timestamp.
pub fn update_fmsave() -> Result<String, String> {
    update_fmsave_in_cache(&cache_temp_dir())
}

/// Background startup check: if `fmsave` has not been checked in the last 24h, refreshes the
/// cached `uvx` `fmsave` package and returns `Some((old_ver, new_ver))` only when an upgrade
/// occurred. Returns `None` when not due, already up to date, or offline.
pub fn auto_update_fmsave_if_due() -> Option<(String, String)> {
    let tmp = cache_temp_dir();
    if !fmsave_update_due_in_cache(&tmp, now_epoch_secs()) {
        return None;
    }
    let before = cached_uvx_fmsave_version();
    let after = update_fmsave_in_cache(&tmp).ok()?;
    match before {
        Some(prev) if !prev.is_empty() && !after.is_empty() && prev != after => Some((prev, after)),
        _ => None,
    }
}

/// Returns the scouting DB binary cache key `"{path}|{modified_secs}"` for a `.fm` save.
pub fn scout_db_cache_key(path: &str) -> String {
    format!("{}|{}", path, modified_secs(Path::new(path)))
}

pub(crate) fn read_scout_db_bin_cache_in_cache(key: &str, tmp: &Path) -> Option<Vec<u8>> {
    let meta = tmp.join("db_cache.meta");
    let bin = tmp.join("db_cache.bin");
    if fs::read_to_string(&meta).map(|m| m == key).unwrap_or(false) && bin.is_file() {
        fs::read(&bin).ok()
    } else {
        None
    }
}

/// Reads the cached binary scouting DB if `db_cache.meta` matches `key`.
pub fn read_scout_db_bin_cache(key: &str) -> Option<Vec<u8>> {
    read_scout_db_bin_cache_in_cache(key, &cache_temp_dir())
}

pub(crate) fn write_scout_db_bin_cache_in_cache(
    key: &str,
    bytes: &[u8],
    tmp: &Path,
) -> Result<(), String> {
    fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    atomic_write(&tmp.join("db_cache.bin"), "bin.tmp", bytes)?;
    atomic_write(&tmp.join("db_cache.meta"), "meta.tmp", key.as_bytes())?;
    Ok(())
}

/// Atomically writes `db_cache.bin` and `db_cache.meta` alongside `db_players.csv`.
pub fn write_scout_db_bin_cache(key: &str, bytes: &[u8]) -> Result<(), String> {
    write_scout_db_bin_cache_in_cache(key, bytes, &cache_temp_dir())
}

/// Runs `fmsave` on `path` (cached by `path|mtime`) and returns the managed club squad CSV.
pub fn export_save(path: &str) -> Result<SaveExport, String> {
    export_save_in_cache(path, &cache_temp_dir())
}

pub(crate) fn export_save_in_cache(path: &str, tmp: &Path) -> Result<SaveExport, String> {
    let src = PathBuf::from(path);
    if !src.is_file() {
        return Err(format!("Save não encontrado: {}", path));
    }
    let save_name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let modified = modified_secs(&src);
    fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    let meta = tmp.join("squad.meta");
    let out = tmp.join("plantel.csv");
    let key = format!("{}|{}", path, modified);

    if fs::read_to_string(&meta).map(|m| m == key).unwrap_or(false) && out.is_file() {
        return Ok(SaveExport {
            save: save_name,
            modified,
            content: read_lossy(&out),
            runner: "cache".to_string(),
        });
    }

    let (ri, bytes) = with_readonly_or_copy(&src, tmp, |target| {
        let args: Vec<OsString> = vec![
            "export".into(),
            target.as_os_str().to_os_string(),
            "players".into(),
            "--managed-club".into(),
            "-o".into(),
            out.clone().into_os_string(),
        ];
        fmsave_exec(&args, Some(out.as_path()), None)
    })
    .map_err(|e| format!("Não consegui correr o fmsave. {}", e))?;

    let _ = fs::write(&meta, &key);
    let (exe, prefix) = FMSAVE_RUNNERS[ri];
    Ok(SaveExport {
        save: save_name,
        modified,
        content: String::from_utf8_lossy(&bytes).into_owned(),
        runner: runner_label(exe, prefix),
    })
}

fn export_save_db_cli(
    target: &Path,
    dbf: &Path,
    natf: &Path,
    infof: &Path,
) -> Result<(String, String, String, String), String> {
    let base: Vec<OsString> = vec![
        "export".into(),
        target.as_os_str().to_os_string(),
        "players".into(),
        "--all".into(),
    ];
    let mut with_cols = base.clone();
    with_cols.push("--columns".into());
    with_cols.push(DB_COLUMNS.into());
    with_cols.push("-o".into());
    with_cols.push(dbf.as_os_str().to_os_string());

    let (ri, data) = fmsave_exec(&with_cols, Some(dbf), None).or_else(|_| {
        let mut all = base;
        all.push("-o".into());
        all.push(dbf.as_os_str().to_os_string());
        fmsave_exec(&all, Some(dbf), None)
    })?;

    let players = String::from_utf8_lossy(&data).into_owned();
    let nat_args: Vec<OsString> = vec![
        "export".into(),
        target.as_os_str().to_os_string(),
        "nations".into(),
        "--all".into(),
        "-o".into(),
        natf.as_os_str().to_os_string(),
    ];
    let nations = fmsave_exec(&nat_args, Some(natf), Some(ri))
        .map(|(_, d)| String::from_utf8_lossy(&d).into_owned())
        .unwrap_or_default();

    let info_args: Vec<OsString> = vec![
        "info".into(),
        target.as_os_str().to_os_string(),
        "--json".into(),
    ];
    let info = fmsave_exec(&info_args, None, Some(ri))
        .map(|(_, d)| String::from_utf8_lossy(&d).into_owned())
        .unwrap_or_default();
    let _ = fs::write(infof, &info);

    let (exe, prefix) = FMSAVE_RUNNERS[ri];
    Ok((runner_label(exe, prefix), players, nations, info))
}

/// Runs `fmsave` on `path` to export the full scouting DB (players + nations + info).
/// Cached on disk by `path|mtime` until the save file changes.
pub fn export_save_db(path: &str) -> Result<SaveDb, String> {
    export_save_db_in_cache(path, &cache_temp_dir())
}

pub(crate) fn export_save_db_in_cache(path: &str, tmp: &Path) -> Result<SaveDb, String> {
    let src = PathBuf::from(path);
    if !src.is_file() {
        return Err(format!("Save não encontrado: {}", path));
    }
    let save_name = src
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let modified = modified_secs(&src);
    fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    let meta = tmp.join("db.meta");
    let dbf = tmp.join("db_players.csv");
    let natf = tmp.join("db_nations.csv");
    let clausesf = tmp.join("db_clauses.csv");
    let budgetf = tmp.join("db_budget.csv");
    let offersf = tmp.join("db_offers.csv");
    let leaguef = tmp.join("db_league.csv");
    let tacticsf = tmp.join("db_team_tactics.json");
    let infof = tmp.join("db_info.json");
    let squad_meta = tmp.join("squad.meta");
    let squadf = tmp.join("plantel.csv");
    let key = format!("{}|{}", path, modified);

    if fs::read_to_string(&meta).map(|m| m == key).unwrap_or(false)
        && dbf.is_file()
        && clausesf.is_file()
        && budgetf.is_file()
        && offersf.is_file()
        && leaguef.is_file()
        && tacticsf.is_file()
    {
        return Ok(SaveDb {
            save: save_name,
            modified,
            squad: read_lossy(&squadf),
            players: read_lossy(&dbf),
            nations: read_lossy(&natf),
            clauses: read_lossy(&clausesf),
            budget: read_lossy(&budgetf),
            offers: read_lossy(&offersf),
            league: read_lossy(&leaguef),
            tactics: read_lossy(&tacticsf),
            info: read_lossy(&infof),
            runner: "cache".to_string(),
            cached: true,
        });
    }

    let _ = fs::remove_file(&squad_meta);
    let _ = fs::remove_file(&squadf);
    let _ = fs::remove_file(&clausesf);
    let _ = fs::remove_file(&budgetf);
    let _ = fs::remove_file(&offersf);
    let _ = fs::remove_file(&leaguef);
    let _ = fs::remove_file(&tacticsf);

    let (runner, players, nations, info) = with_readonly_or_copy(&src, tmp, |target| {
        if let Ok(py_runner) =
            run_python_db_export(
            target,
            [&dbf, &natf, &infof, &squadf],
            [&clausesf, &budgetf, &offersf, &leaguef, &tacticsf],
        )
        {
            return Ok((
                py_runner,
                read_lossy(&dbf),
                read_lossy(&natf),
                read_lossy(&infof),
            ));
        }
        export_save_db_cli(target, &dbf, &natf, &infof)
    })
    .map_err(|e| format!("Não consegui correr o fmsave. {}", e))?;

    for marker in [&clausesf, &budgetf, &offersf, &leaguef, &tacticsf] {
        // The CLI fallback exports none of these; the marker keeps the export cacheable.
        if !marker.is_file() {
            let _ = fs::write(marker, "");
        }
    }
    let _ = fs::write(&meta, &key);
    if squadf.is_file() {
        let _ = fs::write(&squad_meta, &key);
    }

    Ok(SaveDb {
        save: save_name,
        modified,
        squad: read_lossy(&squadf),
        players,
        nations,
        clauses: read_lossy(&clausesf),
        budget: read_lossy(&budgetf),
        offers: read_lossy(&offersf),
        league: read_lossy(&leaguef),
        tactics: read_lossy(&tacticsf),
        info,
        runner,
        cached: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::{Duration, SystemTime};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fm27_backend_save_test_{}_{}_{}",
            label,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fmsave_runners_has_no_latest_tag() {
        assert_eq!(FMSAVE_RUNNERS[0], ("fmsave", &[][..]));
        for (exe, args) in FMSAVE_RUNNERS {
            assert!(!exe.contains("@latest"));
            for arg in args {
                assert!(!arg.contains("fmsave@latest"));
                assert!(!arg.contains("@latest"));
            }
        }
    }

    #[test]
    fn save_needs_reload_waits_for_newer_settled_unattempted_save() {
        let info = |modified, size| SaveInfo {
            path: "a.fm".into(),
            name: "a.fm".into(),
            modified,
            size,
        };
        let s = info(200, 10);
        assert!(save_needs_reload(&s, Some(&s), 100, 0));
        assert!(!save_needs_reload(&s, Some(&s), 200, 0), "unchanged mtime");
        assert!(
            !save_needs_reload(&s, Some(&s), 100, 200),
            "already attempted"
        );
        assert!(!save_needs_reload(&s, None, 100, 0), "first sighting");
        assert!(
            !save_needs_reload(&s, Some(&info(200, 5)), 100, 0),
            "still growing"
        );
    }

    #[test]
    fn save_dirs_puts_custom_first_and_trims() {
        let dirs = save_dirs(Some("  /tmp/my_saves  "));
        assert_eq!(dirs[0], PathBuf::from("/tmp/my_saves"));
        assert!(!dirs.is_empty());
    }

    #[test]
    fn latest_save_in_dirs_picks_newest_fm_file_only() {
        let dir = unique_temp_dir("latest");
        let ignored = dir.join("notes.txt");
        let older = dir.join("career_old.fm");
        let newer = dir.join("career_new.FM");

        fs::write(&ignored, b"ignore me").unwrap();
        fs::write(&older, b"old save bytes").unwrap();
        // Ensure distinct mtime on filesystems with 1-second granularity.
        thread::sleep(Duration::from_millis(1100));
        fs::write(&newer, b"newer save bytes!").unwrap();

        let found = latest_save_in_dirs(std::slice::from_ref(&dir)).expect("should find newest .fm");
        assert_eq!(found.name, "career_new.FM");
        assert_eq!(found.size, 17);
        assert!(found.path.ends_with("career_new.FM"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_save_in_cache_hits_and_invalidates_on_mtime_change() {
        let dir = unique_temp_dir("squad_cache");
        let save_file = dir.join("squad.fm");
        fs::write(&save_file, b"dummy fm save").unwrap();

        let cache = dir.join("cache");
        fs::create_dir_all(&cache).unwrap();
        let mtime = modified_secs(&save_file);
        let save_str = save_file.to_string_lossy().into_owned();

        fs::write(cache.join("squad.meta"), format!("{}|{}", save_str, mtime)).unwrap();
        fs::write(cache.join("plantel.csv"), "uid,name\n10,Diogo Costa\n").unwrap();

        let hit = export_save_in_cache(&save_str, &cache).expect("squad cache hit should succeed");
        assert_eq!(hit.runner, "cache");
        assert_eq!(hit.save, "squad.fm");
        assert_eq!(hit.modified, mtime);
        assert!(hit.content.contains("Diogo Costa"));

        // Ensure mtime advances by >= 1s so cache invalidates cleanly.
        thread::sleep(Duration::from_millis(1100));
        fs::write(&save_file, b"updated dummy fm save").unwrap();
        let new_mtime = modified_secs(&save_file);
        assert_ne!(new_mtime, mtime);

        // With dummy bytes, cache miss must attempt export and fail rather than returning stale cache.
        let miss = export_save_in_cache(&save_str, &cache).unwrap_err();
        assert!(miss.contains("Não consegui correr o fmsave"));
        assert!(!cache.join("save_copia.fm").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_save_db_uses_cache_when_meta_key_matches() {
        let dir = unique_temp_dir("cache");
        let save_file = dir.join("test.fm");
        fs::write(&save_file, b"dummy fm save").unwrap();

        let cache = dir.join("cache");
        fs::create_dir_all(&cache).unwrap();
        let mtime = modified_secs(&save_file);
        let save_str = save_file.to_string_lossy().into_owned();

        fs::write(cache.join("db.meta"), format!("{}|{}", save_str, mtime)).unwrap();
        fs::write(cache.join("db_players.csv"), "uid,name\n1,Player One\n").unwrap();
        fs::write(cache.join("db_nations.csv"), "id,name\n1,Portugal\n").unwrap();
        fs::write(cache.join("db_clauses.csv"), "uid,general\n1,500\n").unwrap();
        fs::write(cache.join("db_budget.csv"), "club_uid,month\n7,2027-01-01\n").unwrap();
        fs::write(cache.join("db_offers.csv"), "player_uid,fee\n1,900\n").unwrap();
        fs::write(cache.join("db_team_tactics.json"), "[]").unwrap();
        fs::write(
            cache.join("db_league.csv"),
            "competition_id,competition_name,source,objective,club_uid,club_name,position,played,points,goals_for,goals_against\n11,Liga Portugal,table,challenge_for_league_title,7,My FC,1,10,27,22,5\n",
        )
        .unwrap();
        fs::write(cache.join("db_info.json"), r#"{"date":"2027-08-01"}"#).unwrap();

        let db = export_save_db_in_cache(&save_str, &cache).expect("cache hit should succeed");
        assert!(db.cached);
        assert_eq!(db.runner, "cache");
        assert_eq!(db.save, "test.fm");
        assert!(db.players.contains("Player One"));
        assert!(db.nations.contains("Portugal"));
        assert!(db.clauses.contains("1,500"));
        assert!(db.budget.contains("2027-01-01"));
        assert!(db.offers.contains("1,900"));
        assert!(db.league.contains("Liga Portugal"));
        assert!(db.info.contains("2027-08-01"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scout_db_bin_cache_roundtrip_and_key_invalidation() {
        let dir = unique_temp_dir("bin_cache");
        let save_file = dir.join("career.fm");
        fs::write(&save_file, b"dummy").unwrap();
        let cache = dir.join("cache");

        let save_str = save_file.to_string_lossy().into_owned();
        let key = scout_db_cache_key(&save_str);
        assert!(key.starts_with(&format!("{}|", save_str)));
        assert_eq!(read_scout_db_bin_cache_in_cache(&key, &cache), None);

        let payload = b"postcard-binary-payload-v1";
        write_scout_db_bin_cache_in_cache(&key, payload, &cache).unwrap();
        assert!(cache.join("db_cache.meta").is_file());
        assert!(cache.join("db_cache.bin").is_file());
        assert_eq!(
            read_scout_db_bin_cache_in_cache(&key, &cache).as_deref(),
            Some(payload.as_slice())
        );

        let stale_key = format!("{}|{}", save_str, modified_secs(&save_file) + 1);
        assert_eq!(read_scout_db_bin_cache_in_cache(&stale_key, &cache), None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fmsave_update_due_in_cache_checks_missing_fresh_and_stale() {
        let dir = unique_temp_dir("update_due");
        let now = 1_700_100_000u64;

        assert!(fmsave_update_due_in_cache(&dir, now));

        fs::write(dir.join(FMSAVE_UPDATE_META), "not-a-number").unwrap();
        assert!(fmsave_update_due_in_cache(&dir, now));

        fs::write(dir.join(FMSAVE_UPDATE_META), (now - 3_600).to_string()).unwrap();
        assert!(!fmsave_update_due_in_cache(&dir, now));

        fs::write(
            dir.join(FMSAVE_UPDATE_META),
            (now - FMSAVE_UPDATE_INTERVAL_SECS).to_string(),
        )
        .unwrap();
        assert!(!fmsave_update_due_in_cache(&dir, now));

        fs::write(
            dir.join(FMSAVE_UPDATE_META),
            (now - FMSAVE_UPDATE_INTERVAL_SECS - 1).to_string(),
        )
        .unwrap();
        assert!(fmsave_update_due_in_cache(&dir, now));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn python_db_export_script_compiles() {
        assert!(PYTHON_DB_EXPORT_SCRIPT.contains("fmsave.open"));
        assert!(PYTHON_DB_EXPORT_SCRIPT.contains("export.flat_rows"));
        assert!(PYTHON_DB_EXPORT_SCRIPT.contains("export.select_columns"));
        assert!(PYTHON_DB_EXPORT_SCRIPT.contains("export.write_csv"));
        assert!(PYTHON_DB_EXPORT_SCRIPT.contains("s.managed_clubs()"));

        let check_code = "import sys; compile(sys.argv[1], 'db_export.py', 'exec')";
        for (exe, prefix) in [
            ("uvx", &["--with", "fmsave", "python"][..]),
            ("py", &[][..]),
            ("python", &[][..]),
        ] {
            let mut cmd = hidden_command(exe);
            cmd.args(prefix.iter())
                .arg("-c")
                .arg(check_code)
                .arg(PYTHON_DB_EXPORT_SCRIPT);
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    return;
                }
                let err = String::from_utf8_lossy(&out.stderr);
                if err.contains("SyntaxError") {
                    panic!(
                        "Python syntax check failed via {}: {}",
                        exe,
                        stderr_tail(&out.stderr)
                    );
                }
            }
        }
    }

    #[test]
    fn export_save_errors_on_missing_file() {
        let err = export_save("/nonexistent/path/to/missing.fm").unwrap_err();
        assert!(err.contains("Save não encontrado"));
    }
}
