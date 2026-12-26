mod common;

use common::{cli, sample};
use std::fs;
use tempfile::tempdir;

#[test]
fn machine_readable_status_reports_missing_and_invalid() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("models")).unwrap();
    fs::write(dir.join("models/noise_algorithm.onnx"), b"bad").unwrap();
    let inventory = cli(dir)
        .args(["models", "status", "--json", "--quiet"])
        .assert()
        .success()
        .stderr("");
    let data: serde_json::Value = serde_json::from_slice(&inventory.get_output().stdout).unwrap();
    assert_eq!(data["all_ready"], false);
    assert_eq!(data["models"].as_array().unwrap().len(), 3);
    assert_eq!(data["models"][0]["status"], "invalid");
    assert_eq!(data["models"][1]["status"], "missing");
}

#[test]
fn inventory_is_read_only_and_uses_flag_then_environment() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    let inventory = cli(dir).args(["models", "status"]).assert().success();
    let output = String::from_utf8_lossy(&inventory.get_output().stdout);
    assert_eq!(output.matches("missing").count(), 3, "{output}");
    assert!(output.contains("noise_algorithm.onnx"));
    assert!(!dir.join("models").exists());
    fs::create_dir(dir.join("models")).unwrap();
    fs::write(dir.join("models/noise_algorithm.onnx"), b"bad").unwrap();
    let inventory = cli(dir).args(["models", "status"]).assert().success();
    assert!(String::from_utf8_lossy(&inventory.get_output().stdout).contains("invalid"));
    let inventory = cli(dir)
        .args(["models", "status", "--models-dir", "different"])
        .assert()
        .success();
    let output = String::from_utf8_lossy(&inventory.get_output().stdout);
    assert!(output.contains("different"));
    assert_eq!(output.matches("missing").count(), 3, "{output}");
    assert!(!dir.join("different").exists());
}

#[test]
fn missing_models_give_a_download_command_without_fallback_or_fetch() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    sample(&dir.join("art.png"));
    for algorithm in ["noise", "glaze", "nightshade"] {
        let err = cli(dir)
            .args([
                "protect",
                "art.png",
                "-o",
                "out.png",
                "--models-dir",
                "cache",
                "--algorithm",
                algorithm,
            ])
            .assert()
            .code(3);
        let msg = String::from_utf8_lossy(&err.get_output().stderr);
        assert!(
            msg.contains(&format!("hope-re models download {algorithm}"))
                && msg.contains("--models-dir")
                && msg.contains("cache"),
            "{msg}"
        );
    }
    assert!(!dir.join("cache").exists());
    assert!(!dir.join("out.png").exists());
}

#[test]
fn rejects_git_lfs_pointers_and_truncated_models() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    sample(&dir.join("art.png"));
    fs::create_dir(dir.join("models")).unwrap();
    for (content, reason) in [
        ("version https://git-lfs.github.com/spec/v1\n", "Git LFS"),
        ("fake", "size"),
    ] {
        fs::write(dir.join("models/noise_algorithm.onnx"), content).unwrap();
        let err = cli(dir)
            .args(["protect", "art.png", "-o", "out.png"])
            .assert()
            .code(3);
        assert!(String::from_utf8_lossy(&err.get_output().stderr).contains(reason));
        assert!(!dir.join("out.png").exists());
    }
}

#[test]
fn concurrent_download_fails_before_making_a_request() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("models")).unwrap();
    let lock = fs::File::create(dir.join("models/glaze_algorithm.onnx.lock")).unwrap();
    lock.try_lock().unwrap();
    let error = cli(dir)
        .args(["models", "download", "glaze", "--json"])
        .assert()
        .code(1);
    assert!(String::from_utf8_lossy(&error.get_output().stderr).contains("lock"));
    let report: serde_json::Value = serde_json::from_slice(&error.get_output().stdout).unwrap();
    assert_eq!(report["failed_model"], "glaze");
    assert_eq!(report["models"], serde_json::json!([]));
}

#[test]
#[ignore = "requires a verified local Noise model in HOPE_MODELS"]
fn failed_download_retains_completed_model_records() {
    use hope_re::{
        models::{Model, State},
        Algorithm, Cancellation,
    };
    let dir = tempdir().unwrap();
    let cache = dir.path().join("models");
    fs::create_dir(&cache).unwrap();
    let source = std::path::PathBuf::from(std::env::var_os("HOPE_MODELS").unwrap());
    let noise = Model::for_algorithm(Algorithm::Noise);
    fs::copy(noise.path(&source), noise.path(&cache)).unwrap();
    assert_eq!(
        noise.status(&cache, &Cancellation::default()).unwrap(),
        State::Ready
    );
    let lock = fs::File::create(cache.join("glaze_algorithm.onnx.lock")).unwrap();
    lock.try_lock().unwrap();
    let error = cli(dir.path())
        .args(["models", "download", "all", "--json", "--quiet"])
        .assert()
        .code(1);
    let report: serde_json::Value = serde_json::from_slice(&error.get_output().stdout).unwrap();
    assert_eq!(report["models"][0]["algorithm"], "noise");
    assert_eq!(report["models"][0]["status"], "ready");
    assert_eq!(report["failed_model"], "glaze");
    assert_eq!(report["success"], false);
    assert_eq!(report["all_ready"], false);
    assert!(report["error"].as_str().unwrap().contains("lock"));
}
