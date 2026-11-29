mod common;
use common::FakePlugin;
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

const TI_PREV: &str = "SENDJ 1249276755 FM.UI.TeamTacticReference";
const TI_NEXT: &str = "SENDJ 862931569 FM.UI.TeamTacticReference";
const PI_PREV: &str = "SENDJ 1668445234 FM.UI.TeamTacticReference";
const PI_NEXT: &str = "SENDJ 1668445233 FM.UI.TeamTacticReference";
const PAIRS: &str = "825307168=126;1198877028=1;1651271022=1;1685218662=402653436";

struct Env {
    dir: PathBuf,
    log: PathBuf,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fmb_enum_it_{}_{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("bridge_seq.txt");
        fs::write(&log, "").unwrap();
        Self { dir, log }
    }

    /// `fmb --port … args` with the seq log and the temp dir redirected into this environment.
    fn run(&self, port: u16, args: &[&str]) -> common::Output {
        let out = Command::new(env!("CARGO_BIN_EXE_fmb"))
            .arg("--port")
            .arg(port.to_string())
            .args(["--timeout-ms", "5000"])
            .args(args)
            .env_remove("FMB_PORT")
            .env("FMB_NO_SETTLE", "1")
            .env("FMB_SEQ_LOG", &self.log)
            .env("TMP", &self.dir)
            .env("TEMP", &self.dir)
            .env("TMPDIR", &self.dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        common::Output {
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    fn json(&self, name: &str) -> Value {
        serde_json::from_str(&fs::read_to_string(self.dir.join(name)).unwrap()).unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn append(log: &Path, lines: &[String]) {
    let mut f = OpenOptions::new().append(true).open(log).unwrap();
    for l in lines {
        writeln!(f, "{l}").unwrap();
    }
}

/// FM's screen for one tile: the shown option moves with PREV/NEXT presses (clamped) and each press logs its label.
struct Tile {
    options: &'static [&'static str],
    idx: usize,
}

impl Tile {
    fn press(&mut self, next: bool) -> &'static str {
        if next {
            self.idx = (self.idx + 1).min(self.options.len() - 1);
        } else {
            self.idx = self.idx.saturating_sub(1);
        }
        self.options[self.idx]
    }
}

fn selection_reply() -> String {
    // slot 3, ipRole 8192, position bit 4
    "OK {\"type\":\"SI.Bindable.DynamicReference\",\"entries\":[[1414752632,\"SI.Core.DynamicNumber\",\"3\"],[1698852728,\"SI.Core.DynamicNumber\",\"8192\"],[1349481321,\"SI.Core.DynamicNumber\",\"4\"]]}".into()
}

#[test]
fn ti_enumerates_visible_tiles_and_merges_the_json_file() {
    let env = Env::new("ti");
    let log = env.log.clone();
    let tile = Arc::new(Mutex::new(Tile { options: &["Low", "Standard", "High"], idx: 2 }));
    let p = FakePlugin::start(move |cmd| {
        let next = cmd.starts_with(TI_NEXT);
        if (next || cmd.starts_with(TI_PREV)) && cmd.ends_with("\"5\"]") {
            let label = tile.lock().unwrap().press(next);
            append(&log, &[format!("t SetData 100 \"{label}\""), "t SetData 101 \"True\"".into(), "t SetData 102 \"9\"".into()]);
        }
        "OK".into()
    });
    // an older run left another id in the file: it must survive the merge
    fs::write(env.dir.join("ti_options.json"), "{\"2\": [\"old\"]}").unwrap();
    let r = env.run(p.port, &["--yes", "enumerate", "ti", "5", "6"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.stdout, " 5 Low | Standard | High\n 6 (not on the visible tab)\n");
    assert_eq!(env.json("ti_options.json"), serde_json::json!({"2": ["old"], "5": ["Low", "Standard", "High"]}));

    let sent = p.received_verb("SENDJ");
    let id = |n: &str| format!("{PAIRS} [\"SI.Core.DynamicNumber\",\"{n}\"]");
    // id 5: 7x PREV, NEXT, PREV, NEXT x3 (Standard, High, High -> stop); id 6: 7x PREV, NEXT, PREV
    let mut expect: Vec<String> = vec![];
    expect.extend((0..7).map(|_| format!("{TI_PREV} {}", id("5"))));
    expect.push(format!("{TI_NEXT} {}", id("5")));
    expect.push(format!("{TI_PREV} {}", id("5")));
    expect.extend((0..3).map(|_| format!("{TI_NEXT} {}", id("5"))));
    expect.extend((0..7).map(|_| format!("{TI_PREV} {}", id("6"))));
    expect.push(format!("{TI_NEXT} {}", id("6")));
    expect.push(format!("{TI_PREV} {}", id("6")));
    assert_eq!(sent, expect);
}

#[test]
fn ti_refuses_without_yes_and_sends_nothing() {
    let env = Env::new("ti_no");
    let p = FakePlugin::basic();
    let r = env.run(p.port, &["enumerate", "ti", "5"]);
    assert!(!r.ok);
    assert!(r.stderr.contains("--yes"), "{}", r.stderr);
    assert!(p.received().is_empty(), "{:?}", p.received());
    assert!(!env.dir.join("ti_options.json").exists());
}

#[test]
fn missing_log_names_the_prerequisites_and_sends_nothing() {
    let env = Env::new("nolog");
    fs::remove_file(&env.log).unwrap();
    let p = FakePlugin::basic();
    for args in [["enumerate", "ti", "5"].as_slice(), &["enumerate", "pi"], &["enumerate", "pi-raw", "1", "2"]] {
        let mut full = vec!["--yes"];
        full.extend_from_slice(args);
        let r = env.run(p.port, &full);
        assert!(!r.ok);
        assert!(r.stderr.contains("SEQ 1") && r.stderr.contains("DATAHOOK 1"), "{}", r.stderr);
    }
    assert!(p.received().is_empty(), "{:?}", p.received());
}

#[test]
fn pi_enumerates_categories_for_the_selected_player() {
    let env = Env::new("pi");
    let log = env.log.clone();
    let tile = Arc::new(Mutex::new(Tile { options: &["Always Pass", "Mixed", "Shoot On Sight"], idx: 1 }));
    let p = FakePlugin::start(move |cmd| {
        if cmd.starts_with("READAT auto FM.UI.TeamTacticReference|") {
            assert!(cmd.ends_with("|2001486437"), "{cmd}");
            return selection_reply();
        }
        let next = cmd.starts_with(PI_NEXT);
        if (next || cmd.starts_with(PI_PREV)) && cmd.contains("[1449616730,\"SI.Core.DynamicNumber\",\"2\"]") {
            let label = tile.lock().unwrap().press(next);
            append(&log, &[format!("t SetData 7 \"{label}\""), "t SetData 8 \"Overview\"".into(), "t SetData 9 \"Lst\"".into()]);
        }
        "OK".into()
    });
    let r = env.run(p.port, &["--yes", "enumerate", "pi", "3", "--out", env.dir.join("cats.json").to_str().unwrap()]);
    assert!(r.ok, "{r:?}");
    assert_eq!(
        r.stdout,
        "slot 3 position 4 role 8192\n 0 (not for this player)\n 1 (not for this player)\n 2 Always Pass | Mixed | Shoot On Sight\n 3 (not for this player)\n"
    );
    assert_eq!(env.json("cats.json"), serde_json::json!({"4:8192": {"2": ["Always Pass", "Mixed", "Shoot On Sight"]}}));

    let sent = p.received_verb("SENDJ");
    assert_eq!(sent.len(), 4 * 14, "7 PREV + 7 NEXT per category 0..=3");
    let rec = |cat: i64| {
        format!(
            "{{\"entries\":[[1414752632,\"SI.Core.DynamicNumber\",\"3\"],[1449616730,\"SI.Core.DynamicNumber\",\"{cat}\"],[1265792339,\"System.Boolean\",\"True\"]],\"type\":\"SI.Bindable.DynamicReference\"}}"
        )
    };
    // the record's key order is serde_json's; compare structurally on the first press of category 0
    let first = sent[0].strip_prefix(&format!("{PI_PREV} {PAIRS} ")).expect(&sent[0]);
    let got: Value = serde_json::from_str(first).unwrap();
    assert_eq!(got, serde_json::from_str::<Value>(&rec(0)).unwrap());
    assert!(sent[7].starts_with(PI_NEXT));
    assert!(sent[14].starts_with(PI_PREV) && sent[14].contains("\"1\"],[1265792339"));
}

#[test]
fn pi_slot_flag_overrides_the_selection() {
    let env = Env::new("pi_slot");
    let p = FakePlugin::start(|cmd| if cmd.starts_with("READAT") { selection_reply() } else { "OK".into() });
    let r = env.run(p.port, &["--yes", "enumerate", "pi", "0", "--slot", "9"]);
    assert!(r.ok, "{r:?}");
    assert!(r.stdout.starts_with("slot 9 position 4 role 8192\n"), "{}", r.stdout);
    assert!(p.received_verb("SENDJ").iter().all(|l| l.contains("[1414752632,\"SI.Core.DynamicNumber\",\"9\"]")));
    // default output file lives in the temp dir
    assert!(env.json("pi_cats.json").get("4:8192").is_some());
}

#[test]
fn pi_refuses_without_yes_and_sends_nothing() {
    let env = Env::new("pi_no");
    let p = FakePlugin::basic();
    let r = env.run(p.port, &["enumerate", "pi"]);
    assert!(!r.ok && r.stderr.contains("--yes"), "{r:?}");
    assert!(p.received().is_empty(), "{:?}", p.received());
}

#[test]
fn pi_raw_prints_deduplicated_raw_texts_per_press() {
    let env = Env::new("raw");
    let log = env.log.clone();
    let n = Arc::new(Mutex::new(0));
    let p = FakePlugin::start(move |cmd| {
        if cmd.starts_with(PI_NEXT) {
            let mut n = n.lock().unwrap();
            *n += 1;
            append(
                &log,
                &[
                    format!("12:00:0{n} SetData 77 \"Mark Tight {n}\""),
                    format!("12:00:0{n} SetData 77 \"Mark Tight {n}\""),
                    format!("12:00:0{n} SetData 78 \"True\""),
                    format!("12:00:0{n} SetData 79 \"42\""),
                    format!("12:00:0{n} SetData 80 \"Inj\""),
                    format!("12:00:0{n} SetData 81 \"Zonal\""),
                    "SetData 82 \"unstamped\"".into(),
                ],
            );
        }
        "OK".into()
    });
    let r = env.run(p.port, &["--yes", "enumerate", "pi-raw", "3", "7", "2"]);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.stdout, "press 1: 77=Mark Tight 1 | 81=Zonal\npress 2: 77=Mark Tight 2 | 81=Zonal\n");
    let sent = p.received_verb("SENDJ");
    assert_eq!(sent.len(), 2);
    assert!(sent.iter().all(|l| l.starts_with(&format!("{PI_NEXT} {PAIRS} "))
        && l.contains("[1414752632,\"SI.Core.DynamicNumber\",\"3\"]")
        && l.contains("[1449616730,\"SI.Core.DynamicNumber\",\"7\"]")));
}

#[test]
fn pi_raw_refuses_without_yes_and_sends_nothing() {
    let env = Env::new("raw_no");
    let p = FakePlugin::basic();
    let r = env.run(p.port, &["enumerate", "pi-raw", "3", "7"]);
    assert!(!r.ok && r.stderr.contains("--yes"), "{r:?}");
    assert!(p.received().is_empty(), "{:?}", p.received());
}
