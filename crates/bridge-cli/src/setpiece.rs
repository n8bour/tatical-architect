use crate::ctx::Ctx;
use crate::error::Result;
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum SetPieceCmd {
    Show,
}

pub fn run(_ctx: &mut Ctx, _cmd: SetPieceCmd) -> Result<()> {
    Err("not implemented".into())
}
