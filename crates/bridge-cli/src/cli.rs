//! Argument parsing (clap derive) and command dispatch.

use crate::ctx::Ctx;
use crate::error::Result;
use crate::{basic, enumerate, recruit, setpiece, tactic, training};
use clap::{Parser, Subcommand};
use ta_core::live::FmbIds;

/// FM27 Tactical Bible Bridge developer tool: talks to the in-game plugin on 127.0.0.1.
///
/// Commands that WRITE to the running game (applies, creates, deletes, raw SENDJ/WRITE/WRITEUI/SETDATA)
/// refuse to run without `--yes`; read-only commands need no flag.
#[derive(Debug, Parser)]
#[command(name = "fmb", bin_name = "fmb", version, propagate_version = true)]
pub struct Cli {
    /// Bridge TCP port (127.0.0.1).
    #[arg(long, global = true, env = "FMB_PORT", default_value_t = FmbIds::DEFAULT_PORT)]
    pub port: u16,
    /// Per-call timeout in milliseconds, overriding every command's own default.
    #[arg(long, global = true, value_name = "MS")]
    pub timeout_ms: Option<u64>,
    /// Allow commands that write to the running game.
    #[arg(long, global = true)]
    pub yes: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Send raw protocol lines (each arg is one line; no args: read lines from stdin until EOF).
    Raw {
        /// Protocol lines, e.g. `PING VERSION REFS`.
        #[arg(value_name = "CMD")]
        cmds: Vec<String>,
    },
    /// Plugin connection status (PING + VERSION).
    Status,
    /// Manager and team ids the plugin knows (REFS).
    Context,
    /// FM's tactic list.
    Tactics,
    /// Live squad summary of the managed team.
    Squad,
    /// Next opponent of the managed team.
    Opponent,
    /// Tactic: dump, snapshot/diff, apply a template, formation, role, team instructions.
    #[command(subcommand)]
    Tactic(tactic::TacticCmd),
    /// Enumerate instruction options through FM's screen (needs `SEQ 1` + `DATAHOOK 1`).
    #[command(subcommand)]
    Enumerate(enumerate::EnumCmd),
    /// Set pieces: read, change slots, move, defending view, corner routine end-to-end.
    #[command(subcommand)]
    Setpiece(setpiece::SetPieceCmd),
    /// FM's person search (unique-id lookup).
    Search(recruit::SearchArgs),
    /// Read-only probe of FM's Player Search screen (`REFS` + `TAP Search`).
    ProbeSearch,
    /// Refresh player data by FM `person_id` and/or `unique_id` (`--lookup` writes to FM's search box).
    RefreshPlayers(recruit::RefreshPlayersArgs),
    /// Recruitment focuses (scout assignments).
    #[command(subcommand)]
    Focus(recruit::FocusCmd),
    /// Shortlist + recruitment focus end-to-end, with cleanup.
    Recruit(recruit::RecruitArgs),
    /// Which TeamReference property is the next fixture.
    Fixture,
    /// Training: coaches, rest rules, mentoring groups, individual training, and weekly calendar.
    #[command(subcommand)]
    Training(training::TrainingCmd),
}

pub fn run(cli: Cli) -> Result<()> {
    let mut ctx = Ctx::new(cli.port, cli.timeout_ms, cli.yes);
    match cli.command {
        Command::Raw { cmds } => basic::raw(&mut ctx, &cmds),
        Command::Status => basic::status(&mut ctx),
        Command::Context => basic::context(&mut ctx),
        Command::Tactics => basic::tactics(&mut ctx),
        Command::Squad => basic::squad(&mut ctx),
        Command::Opponent => basic::opponent(&mut ctx),
        Command::Tactic(c) => tactic::run(&mut ctx, c),
        Command::Enumerate(c) => enumerate::run(&mut ctx, c),
        Command::Setpiece(c) => setpiece::run(&mut ctx, c),
        Command::Search(a) => recruit::search(&mut ctx, a),
        Command::ProbeSearch => recruit::probe_search(&mut ctx),
        Command::RefreshPlayers(a) => recruit::refresh_players(&mut ctx, a),
        Command::Focus(c) => recruit::focus(&mut ctx, c),
        Command::Recruit(a) => recruit::recruit(&mut ctx, a),
        Command::Fixture => recruit::fixture(&mut ctx),
        Command::Training(c) => training::run(&mut ctx, c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Cli {
        let mut v = vec!["fmb"];
        v.extend_from_slice(args);
        Cli::try_parse_from(v).unwrap()
    }

    #[test]
    fn defaults() {
        // FMB_PORT may be set in the developer's shell: only assert when it is not.
        if std::env::var_os("FMB_PORT").is_none() {
            assert_eq!(parse(&["status"]).port, 27029);
        }
        let c = parse(&["status"]);
        assert!(!c.yes);
        assert_eq!(c.timeout_ms, None);
    }

    #[test]
    fn global_flags_before_and_after_subcommand() {
        let c = parse(&["--port", "4000", "--timeout-ms", "250", "status"]);
        assert_eq!((c.port, c.timeout_ms), (4000, Some(250)));
        let c = parse(&["raw", "PING", "--port", "4001", "--yes"]);
        assert_eq!(c.port, 4001);
        assert!(c.yes);
        match c.command {
            Command::Raw { cmds } => assert_eq!(cmds, ["PING"]),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn raw_without_args_means_stdin() {
        match parse(&["raw"]).command {
            Command::Raw { cmds } => assert!(cmds.is_empty()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rejects_bad_port_and_unknown_command() {
        assert!(Cli::try_parse_from(["fmb", "--port", "99999", "status"]).is_err());
        assert!(Cli::try_parse_from(["fmb", "frobnicate"]).is_err());
        assert!(Cli::try_parse_from(["fmb"]).is_err());
    }

    #[test]
    fn probe_search_and_refresh_players_parse() {
        assert!(matches!(parse(&["probe-search"]).command, Command::ProbeSearch));
        match parse(&[
            "refresh-players",
            "--person-id",
            "101",
            "--person-id",
            "102",
            "--player",
            "Player|123",
            "--player",
            "456",
            "--lookup",
        ])
        .command
        {
            Command::RefreshPlayers(a) => {
                assert_eq!(a.person_id, vec![101, 102]);
                assert_eq!(a.player, vec!["Player|123", "456"]);
                assert!(a.lookup);
            }
            other => panic!("{other:?}"),
        }
    }
}
