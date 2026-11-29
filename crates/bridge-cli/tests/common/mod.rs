//! Shared integration-test harness: a fake FM plugin (`TcpListener` on port 0 speaking the line protocol)
//! and a runner for the real `fmb` binary.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

/// Reply to one protocol line (without the trailing newline).
pub type Handler = dyn Fn(&str) -> String + Send + Sync + 'static;

pub struct FakePlugin {
    pub port: u16,
    received: Arc<Mutex<Vec<String>>>,
}

/// `REFS` reply that makes `FmbClient::context()` resolve manager 17439426 / team 402653436.
pub const REFS_REPLY: &str = "OK session=1 FM.UI.TeamTrainingReference=825307168=128;1198877028=1;1348620377=17439426;1416914273=402653436 | FM.UI.CalendarReference=1214805357=17439426;1415930221=402653436";

/// `PING`/`VERSION`/`REFS` like plugin 0.4.2; anything else is `ERR unknown command`.
pub fn base_reply(cmd: &str) -> Option<String> {
    match cmd.split_whitespace().next().unwrap_or("") {
        "PING" => Some("PONG ready".into()),
        "VERSION" => Some("OK 0.4.2 27.1.0.2505117".into()),
        "REFS" => Some(REFS_REPLY.into()),
        _ => None,
    }
}

impl FakePlugin {
    /// Starts the fake plugin; `handler` answers every line the base replies don't cover
    /// (return the full reply line, e.g. `"OK …"`). Serves any number of connections until the test ends.
    pub fn start(handler: impl Fn(&str) -> String + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let handler: Arc<Handler> = Arc::new(handler);
        let log = received.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let (handler, log) = (handler.clone(), log.clone());
                thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    while reader.read_line(&mut line).unwrap_or(0) > 0 {
                        let cmd = line.trim_end_matches(['\r', '\n']).to_string();
                        log.lock().unwrap().push(cmd.clone());
                        let reply = base_reply(&cmd).unwrap_or_else(|| handler(&cmd));
                        if stream.write_all(format!("{reply}\n").as_bytes()).is_err() {
                            break;
                        }
                        line.clear();
                    }
                });
            }
        });
        Self { port, received }
    }

    /// A plugin that only knows `PING`/`VERSION`/`REFS`.
    pub fn basic() -> Self {
        Self::start(|_| "ERR unknown command".into())
    }

    /// Every line received so far, in order.
    pub fn received(&self) -> Vec<String> {
        self.received.lock().unwrap().clone()
    }

    /// Received lines that start with `verb`.
    pub fn received_verb(&self, verb: &str) -> Vec<String> {
        self.received().into_iter().filter(|l| l.split_whitespace().next() == Some(verb)).collect()
    }

    /// Runs `fmb --port <port> <args…>`; returns (exit ok, stdout, stderr).
    pub fn fmb(&self, args: &[&str]) -> Output {
        self.fmb_stdin(args, "")
    }

    /// Like [`fmb`](Self::fmb) with `input` piped to stdin.
    pub fn fmb_stdin(&self, args: &[&str], input: &str) -> Output {
        run_fmb(self.port, args, input)
    }
}

#[derive(Debug)]
pub struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

pub fn run_fmb(port: u16, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_fmb"))
        .arg("--port")
        .arg(port.to_string())
        .args(["--timeout-ms", "5000"])
        .args(args)
        .env_remove("FMB_PORT")
        .env("FMB_NO_SETTLE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    Output {
        ok: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}
