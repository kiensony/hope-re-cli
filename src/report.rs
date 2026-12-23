use std::io::{self, Write};

use anyhow::Context;
use hope_re::{Algorithm, Device, Error, Result};
use serde_json::{json, Value};

use crate::batch::Paths;

pub enum Outcome {
    Protected(Algorithm, Device),
    Embedded(usize),
    Extracted(String),
    Verified,
}

pub fn write_line(value: impl std::fmt::Display) -> Result<()> {
    writeln!(io::stdout().lock(), "{value}").context("writing results to stdout")?;
    Ok(())
}

fn human(paths: &Paths, outcome: &Outcome, batch: bool) -> Result<()> {
    let input = if batch {
        format!("{}: ", paths.input.display())
    } else {
        String::new()
    };
    let output = paths
        .output
        .as_ref()
        .map(|p| format!("{} ", p.display()))
        .unwrap_or_default();
    let message = match outcome {
        Outcome::Protected(algorithm, device) => format!("({} via {device:?})", algorithm.name()),
        Outcome::Embedded(length) => format!("({length} bytes embedded)"),
        Outcome::Extracted(text) => text.clone(),
        Outcome::Verified => "verified".to_owned(),
    };
    write_line(format_args!("{input}{output}{message}"))
}

fn record(paths: &Paths, result: &Result<Outcome>, code: u8) -> Value {
    let mut data = json!({
        "input":paths.input.display().to_string(), "code":code, "success":result.is_ok()
    });
    if let Some(output) = &paths.output {
        data["output"] = json!(output.display().to_string());
    }
    match result {
        Ok(Outcome::Protected(algorithm, device)) => {
            data["algorithm"] = json!(algorithm);
            data["device"] = json!(device);
        }
        Ok(Outcome::Embedded(length)) => data["length"] = json!(length),
        Ok(Outcome::Extracted(text)) => data["text"] = json!(text),
        Ok(Outcome::Verified) => data["verified"] = json!(true),
        Err(error) => {
            data["error"] = json!(error.to_string());
            if matches!(error, Error::Mismatch) {
                data["verified"] = json!(false);
            }
        }
    }
    data
}

#[derive(Default)]
pub struct Summary {
    succeeded: usize,
    failed: usize,
    failure_code: u8,
    records: Vec<Value>,
}

impl Summary {
    pub fn report(
        &mut self,
        paths: &Paths,
        result: Result<Outcome>,
        batch: bool,
        json: bool,
    ) -> Result<()> {
        let code = match &result {
            Ok(outcome) => {
                self.succeeded += 1;
                if !json {
                    human(paths, outcome, batch)?;
                }
                0
            }
            Err(error) => {
                eprintln!("error: {}: {error}", paths.input.display());
                self.failed += 1;
                if self.failure_code == 0 || matches!(error, Error::Interrupted) {
                    self.failure_code = error.code();
                } else if self.failure_code != error.code() {
                    self.failure_code = 1;
                }
                error.code()
            }
        };
        if json {
            let entry = record(paths, &result, code);
            if batch {
                self.records.push(entry);
            } else {
                write_line(entry)?;
            }
        }
        Ok(())
    }

    pub fn finish(self, batch: bool, json: bool) -> Result<u8> {
        let code = if self.failure_code == 130 {
            130
        } else if self.failed > 0 && self.succeeded > 0 {
            5
        } else {
            self.failure_code
        };
        if batch {
            let Self {
                succeeded,
                failed,
                records,
                ..
            } = self;
            if json {
                let mut report = json!({
                    "code":code,"success":code==0,"results":records,
                    "summary":{"total":succeeded+failed,"succeeded":succeeded,"failed":failed}
                });
                if code == 130 {
                    report["error"] = json!(Error::Interrupted.to_string());
                } else if failed > 0 {
                    report["error"] =
                        json!(format!("{failed} of {} files failed", succeeded + failed));
                }
                write_line(report)?;
            } else {
                write_line(format_args!("{succeeded} succeeded, {failed} failed"))?;
            }
        }
        Ok(code)
    }
}
