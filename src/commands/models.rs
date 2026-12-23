use std::path::Path;

use hope_re::{
    models::{self, State, MODELS},
    Cancellation, Result,
};

use serde_json::json;

use crate::cli::Models;
use crate::report::write_line;

pub async fn run(
    action: &Models,
    dir: Option<&Path>,
    quiet: bool,
    json: bool,
    cancel: &Cancellation,
) -> Result<u8> {
    let dir = models::directory(dir)?;
    let mut records = Vec::new();
    let mut all_ready = true;
    for model in &MODELS {
        let name = model.algorithm.name();
        let path = model.path(&dir);
        let result = match action {
            Models::Status => model.status(&dir, cancel).map(|state| (state, false)),
            Models::Download { model: selection } => {
                if selection != "all" && selection != name {
                    continue;
                }
                let bar = crate::progress::bar(quiet, format!("Downloading {name}"));
                bar.set_length(model.size);
                let download = model.download(&dir, cancel, |n| bar.set_position(n)).await;
                bar.finish_and_clear();
                download.map(|changed| (State::Ready, changed))
            }
        };
        let (state, downloaded) = match result {
            Ok(item) => item,
            Err(error) if json => {
                eprintln!("error: {error}");
                write_line(json!({
                    "code": error.code(), "success": false, "error": error.to_string(),
                    "all_ready": false, "failed_model": name, "models": records
                }))?;
                return Ok(error.code());
            }
            Err(error) => return Err(error),
        };
        all_ready &= state == State::Ready;
        let detail = match state {
            State::Invalid(reason) => Some(reason),
            _ => None,
        };
        if json {
            records.push(json!({
                "algorithm":name,"path":path.display().to_string(),"status":state.name(),
                "expected_bytes":model.size,"downloaded":downloaded,"reason":detail
            }));
        } else {
            write_line(format_args!(
                "{}\t{}\t{}{}",
                name,
                state.name(),
                path.display(),
                detail.map(|s| format!(" ({s})")).unwrap_or_default()
            ))?;
        }
    }
    if json {
        write_line(json!({"code":0,"success":true,"all_ready":all_ready,"models":records}))?;
    }
    Ok(0)
}
