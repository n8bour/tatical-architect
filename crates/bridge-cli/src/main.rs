//! `fmb`: command-line tooling for the FM27 Tactical Bible Bridge plugin (replaces the former `bridge/*.mjs` scripts).

mod basic;
mod cli;
mod ctx;
mod enumerate;
mod error;
mod proto;
mod recruit;
mod setpiece;
mod tactic;
mod training;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::run(cli::Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
