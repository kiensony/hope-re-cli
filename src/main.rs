mod batch;
mod cli;
mod commands;
mod progress;
mod report;

use std::process::ExitCode;
use std::sync::Arc;

use anyhow::Context;
use clap::Parser;
use cli::{Cli, Command};
use hope_re::{Cancellation, Result};
use serde_json::json;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let cli = Cli::try_parse().unwrap_or_else(|error| {
        if error.use_stderr()
            && std::env::args_os()
                .skip(1)
                .take_while(|a| a != "--")
                .any(|a| a == "--json")
        {
            let _ = report::write_line(json!({"code":2,"success":false,"error":error.to_string()}));
        }
        error.exit()
    });
    let json = cli.json;
    match run(cli).await {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            if json {
                let _ = report::write_line(
                    json!({"code":error.code(),"success":false,"error":error.to_string()}),
                );
            }
            eprintln!("error: {error}");
            ExitCode::from(error.code())
        }
    }
}

async fn run(cli: Cli) -> Result<u8> {
    cli::check_global_options()?;
    let cancel = Arc::new(Cancellation::default());
    let signal = Arc::clone(&cancel);
    ctrlc::set_handler(move || signal.cancel()).context("installing Ctrl+C handler")?;
    match &cli.command {
        Command::Protect(options) => {
            commands::Job::protect(options)?.run(&cancel, cli.quiet, cli.json)
        }
        Command::Watermark { seed, action } => {
            commands::Job::watermark(action, *seed).run(&cancel, cli.quiet, cli.json)
        }
        Command::Models { action, models_dir } => {
            commands::models::run(action, models_dir.as_deref(), cli.quiet, cli.json, &cancel).await
        }
    }
}
