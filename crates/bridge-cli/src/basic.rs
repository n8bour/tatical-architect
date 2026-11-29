//! Connection and read-only overview commands: `raw`, `status`, `context`, `tactics`, `squad`, `opponent`.

use crate::ctx::Ctx;
use crate::error::{CliError, Result};
use crate::proto::{self, DEFAULT_TIMEOUT_MS};
use std::io::{self, BufRead, Write};

/// Sends one protocol line and prints `> CMD` plus the reply (record separators shown as new lines).
fn exchange(ctx: &mut Ctx, cmd: &str, out: &mut dyn Write) -> Result<()> {
    let reply = ctx.call(cmd, DEFAULT_TIMEOUT_MS)?;
    writeln!(out, "> {cmd}\n{}\n", reply.replace('\x1e', "\n"))?;
    Ok(())
}

/// `fmb raw [CMD …]`: every arg is one protocol line; without args, lines are read from stdin until EOF.
/// Lines starting with a game-writing verb (`SENDJ`, `WRITE`, `WRITEUI`, `SETDATA`) need `--yes`.
pub fn raw(ctx: &mut Ctx, cmds: &[String]) -> Result<()> {
    raw_with(ctx, cmds, &mut io::stdin().lock(), &mut io::stdout().lock())
}

pub fn raw_with(
    ctx: &mut Ctx,
    cmds: &[String],
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> Result<()> {
    if cmds.is_empty() {
        let mut line = String::new();
        while input.read_line(&mut line)? > 0 {
            let cmd = line.trim();
            if !cmd.is_empty() {
                gate(ctx, cmd)?;
                exchange(ctx, cmd, out)?;
                out.flush()?;
            }
            line.clear();
        }
        return Ok(());
    }
    // refuse before sending anything if any arg writes
    for cmd in cmds {
        gate(ctx, cmd)?;
    }
    for cmd in cmds {
        exchange(ctx, cmd, out)?;
    }
    Ok(())
}

fn gate(ctx: &Ctx, cmd: &str) -> Result<()> {
    if proto::is_write_cmd(cmd) {
        let verb = cmd.split_whitespace().next().unwrap_or("");
        ctx.require_yes(&format!("send `{}` (raw {verb} line)", cmd.chars().take(60).collect::<String>()))?;
    }
    Ok(())
}

/// `fmb status`: `PING` + `VERSION`.
pub fn status(ctx: &mut Ctx) -> Result<()> {
    let st = ctx.fmb.status(true);
    if !st.ok {
        return Err(CliError(format!(
            "bridge not reachable on 127.0.0.1:{}: {}",
            ctx.port,
            st.err.unwrap_or_else(|| "no reply".into())
        )));
    }
    println!("bridge:  127.0.0.1:{} connected", ctx.port);
    println!("state:   {}", if st.ready { "ready" } else { "waiting (FM has not opened its UI yet)" });
    println!("plugin:  {}", if st.version.is_empty() { "?" } else { &st.version });
    println!("FM:      {}", if st.fm.is_empty() { "?" } else { &st.fm });
    Ok(())
}

/// `fmb context`: manager and team ids the plugin learned from `REFS`.
pub fn context(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    println!("manager: {}", c.manager);
    println!("team:    {}", c.team);
    Ok(())
}

/// `fmb tactics`: FM's tactic names (tactic menu › Copy Tactic).
pub fn tactics(ctx: &mut Ctx) -> Result<()> {
    let c = ctx.context()?;
    let list = ctx.fmb.tactic_list(c)?;
    if list.is_empty() {
        println!("(no tactics listed: open Tactics in FM once)");
    }
    for (i, name) in list.iter().enumerate() {
        println!("{}. {name}", i + 1);
    }
    Ok(())
}

/// `fmb squad`: the live squad of the managed team.
pub fn squad(ctx: &mut Ctx) -> Result<()> {
    let r = ctx.fmb.read_squad(|_| {})?;
    println!("{} (team {}): {} players", r.club, r.team, r.players.len());
    for p in &r.players {
        let age = p.age.map(|a| format!("{a:.0}")).unwrap_or_else(|| "-".into());
        let uid = p.meta.uid.as_deref().unwrap_or("-");
        println!("  {:<28} {:<14} age {:<3} unique_id {uid}", p.name, p.pos.join("/"), age);
    }
    Ok(())
}

/// `fmb opponent`: the managed team's next opponent and the unique ids of its players.
pub fn opponent(ctx: &mut Ctx) -> Result<()> {
    match ctx.fmb.next_opponent()? {
        None => println!("no next fixture found"),
        Some(o) => {
            println!("next opponent: {} (team {})", o.name, o.team);
            println!("players: {} unique ids", o.uniqs.len());
            if !o.uniqs.is_empty() {
                println!("{}", o.uniqs.join(" "));
            }
        }
    }
    Ok(())
}
