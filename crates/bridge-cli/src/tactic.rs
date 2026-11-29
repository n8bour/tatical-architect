use crate::ctx::Ctx;
use crate::error::Result;
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum TacticCmd {
    Dump,
}

pub fn run(_ctx: &mut Ctx, _cmd: TacticCmd) -> Result<()> {
    Err("not implemented".into())
}
