use crate::ctx::Ctx;
use crate::error::Result;
use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub struct SearchArgs {
    pub name: String,
}

#[derive(Debug, Subcommand)]
pub enum FocusCmd {
    List,
}

#[derive(Debug, Args)]
pub struct RecruitArgs {}

pub fn search(_ctx: &mut Ctx, _a: SearchArgs) -> Result<()> {
    Err("not implemented".into())
}
pub fn focus(_ctx: &mut Ctx, _c: FocusCmd) -> Result<()> {
    Err("not implemented".into())
}
pub fn recruit(_ctx: &mut Ctx, _a: RecruitArgs) -> Result<()> {
    Err("not implemented".into())
}
pub fn fixture(_ctx: &mut Ctx) -> Result<()> {
    Err("not implemented".into())
}
