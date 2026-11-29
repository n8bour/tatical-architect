use crate::ctx::Ctx;
use crate::error::Result;
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum EnumCmd {
    Ti,
}

pub fn run(_ctx: &mut Ctx, _cmd: EnumCmd) -> Result<()> {
    Err("not implemented".into())
}
