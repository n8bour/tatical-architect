//! Connection context handed to every command: the `FmbClient`, the global flags and the `--yes` gate.

use crate::error::{CliError, Result};
use std::thread;
use std::time::Duration;
use ta_backend::BridgeClient;
use ta_core::live::FmbClient;
use ta_core::types::{BridgeContext, BridgeError, BridgeTransport, Lang};

/// `BridgeTransport` over `ta_backend::BridgeClient`, with an optional global timeout override.
pub struct CliTransport {
    client: BridgeClient,
    timeout_override: Option<u64>,
}

impl BridgeTransport for CliTransport {
    fn call(&mut self, cmd: &str, timeout_ms: u64) -> std::result::Result<String, BridgeError> {
        self.client
            .call(cmd, self.timeout_override.unwrap_or(timeout_ms))
            .map_err(|e| BridgeError::Transport(e.to_string()))
    }

    fn sleep_ms(&self, ms: u64) {
        settle(ms);
    }
}

/// Sleeps `ms` so FM can digest the previous event. `FMB_NO_SETTLE=1` skips the pauses (used by the tests against the fake plugin).
fn settle(ms: u64) {
    if std::env::var_os("FMB_NO_SETTLE").is_none() {
        thread::sleep(Duration::from_millis(ms));
    }
}

pub type Fmb = FmbClient<CliTransport>;

pub struct Ctx {
    pub fmb: Fmb,
    pub port: u16,
    /// `--yes`: the user allows writes to the running game.
    pub yes: bool,
}

impl Ctx {
    pub fn new(port: u16, timeout_ms: Option<u64>, yes: bool) -> Self {
        let transport = CliTransport {
            client: BridgeClient::loopback(port),
            timeout_override: timeout_ms,
        };
        Self {
            fmb: FmbClient::new(transport, Lang::En),
            port,
            yes,
        }
    }

    /// Gate for every command that writes to the running game (SENDJ / WRITE / WRITEUI / SETDATA,
    /// applies, creates, deletes). Call it FIRST, before any I/O, with a short description of the action.
    pub fn require_yes(&self, action: &str) -> Result<()> {
        if self.yes {
            return Ok(());
        }
        Err(CliError(format!(
            "refusing to {action}: this command WRITES to the running FM27 game (use a save you won't keep). \
             Re-run with --yes to allow it."
        )))
    }

    /// One raw protocol line -> one raw reply line (no `OK` handling).
    pub fn call(&mut self, cmd: &str, timeout_ms: u64) -> Result<String> {
        Ok(self.fmb.call(cmd, timeout_ms)?)
    }

    /// Pause between protocol steps so FM can process the previous event.
    pub fn sleep_ms(&self, ms: u64) {
        settle(ms);
    }

    /// `(manager, team)` ids from `REFS`.
    pub fn context(&mut self) -> Result<BridgeContext> {
        Ok(self.fmb.context()?)
    }
}
