mod common;

use common::{cli, sample};
use serde_json::Value;
use std::fs;
use tempfile::tempdir;

fn record(assertion: &assert_cmd::assert::Assert) -> Value {
    serde_json::from_slice(&assertion.get_output().stdout).unwrap()
}

#[test]
fn recursive_batch_mirrors_subfolders_excludes_output_and_preserves_sort_order() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("art/a")).unwrap();
    fs::create_dir_all(dir.join("art/signed")).unwrap();
    sample(&dir.join("art/z.png"));
    sample(&dir.join("art/a/q.WEBP"));
    sample(&dir.join("art/signed/previous.png"));
    fs::write(dir.join("art/notes.txt"), b"skip").unwrap();
    let embed = cli(dir)
        .args([
            "watermark",
            "embed",
            "art",
            "--text",
            "A",
            "-o",
            "art/signed",
            "--recursive",
            "--quiet",
            "--json",
        ])
        .assert()
        .success()
        .stderr("");
    let report = record(&embed);
    assert_eq!(
        report["summary"],
        serde_json::json!({"total":2,"succeeded":2,"failed":0})
    );
    assert_eq!(report["results"][0]["length"], 1);
    assert!(report["results"][0]["input"]
        .as_str()
        .unwrap()
        .ends_with("q.WEBP"));
    assert!(report["results"][1]["output"]
        .as_str()
        .unwrap()
        .ends_with("z.png"));
    assert!(dir.join("art/signed/a/q.png").is_file());
    assert!(!dir.join("art/signed/signed").exists());
    let decoded = cli(dir)
        .args([
            "watermark",
            "extract",
            "art/signed/a",
            "--length",
            "1",
            "--json",
        ])
        .assert()
        .success();
    assert_eq!(record(&decoded)["results"][0]["text"], "A");
    let mismatch = cli(dir)
        .args([
            "watermark",
            "verify",
            "art/signed/a",
            "--expect",
            "B",
            "--json",
        ])
        .assert()
        .code(4);
    assert_eq!(record(&mismatch)["results"][0]["verified"], false);
}

#[test]
fn partial_failure_keeps_other_results_and_existing_destinations() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("art/folder")).unwrap();
    fs::create_dir(dir.join("out")).unwrap();
    fs::write(dir.join("art/bad.png"), b"broken").unwrap();
    sample(&dir.join("art/kept.png"));
    sample(&dir.join("art/other.webp"));
    sample(&dir.join("art/folder/skipped.png"));
    fs::write(dir.join("out/kept.png"), b"old").unwrap();
    let assertion = cli(dir)
        .args([
            "watermark",
            "embed",
            "art",
            "-o",
            "out",
            "--text",
            "X",
            "--json",
            "--quiet",
        ])
        .assert()
        .code(5);
    let report = record(&assertion);
    assert_eq!(report["code"], 5);
    assert!(report["error"].as_str().unwrap().contains("failed"));
    assert_eq!(
        report["summary"],
        serde_json::json!({"total":3,"succeeded":1,"failed":2})
    );
    assert_eq!(report["results"][0]["code"], 1);
    assert!(report["results"][1]["error"]
        .as_str()
        .unwrap()
        .contains("--overwrite"));
    assert!(!assertion.get_output().stderr.is_empty());
    assert_eq!(fs::read(dir.join("out/kept.png")).unwrap(), b"old");
    assert!(dir.join("out/other.png").exists());
    assert!(!dir.join("out/folder").exists());
    assert!(!dir.join("out/bad.png").exists());
}

#[test]
fn preflight_rejects_all_collisions_before_writes() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("art")).unwrap();
    sample(&dir.join("art/a.png"));
    sample(&dir.join("art/z.png"));
    sample(&dir.join("art/z.webp"));
    for destination in ["art", "out"] {
        cli(dir)
            .args([
                "watermark",
                "embed",
                "art",
                "-o",
                destination,
                "--text",
                "A",
                "--overwrite",
            ])
            .assert()
            .code(2);
    }
    cli(dir)
        .args(["protect", "art", "-o", "out", "--overwrite"])
        .assert()
        .code(2);
    assert!(!dir.join("out").exists());
    fs::rename(dir.join("art/z.webp"), dir.join("art/last.webp")).unwrap();
    fs::create_dir(dir.join("out")).unwrap();
    fs::hard_link(dir.join("art/a.png"), dir.join("out/z.png")).unwrap();
    cli(dir)
        .args([
            "watermark",
            "embed",
            "art",
            "-o",
            "out",
            "--text",
            "A",
            "--overwrite",
        ])
        .assert()
        .code(2);
    assert!(!dir.join("out/a.png").exists());
}

#[test]
fn single_json_results_keep_text_spaces_and_distinguish_mismatches() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    sample(&dir.join("art.png"));
    let signed = cli(dir)
        .args([
            "watermark",
            "embed",
            "art.png",
            "--output",
            "signed image.png",
            "--text",
            " A ",
            "--json",
        ])
        .assert()
        .success();
    assert_eq!(record(&signed)["length"], 3);
    let decoded = cli(dir)
        .args([
            "watermark",
            "extract",
            "signed image.png",
            "--length",
            "3",
            "--json",
        ])
        .assert()
        .success();
    assert_eq!(record(&decoded)["text"], " A ");
    let mismatch = cli(dir)
        .args([
            "watermark",
            "verify",
            "signed image.png",
            "--expect",
            "abc",
            "--json",
        ])
        .assert()
        .code(4);
    assert_eq!(record(&mismatch)["verified"], false);
    let invalid = cli(dir)
        .args([
            "protect", "art.png", "-o", "out.png", "--style", "sketch", "--json",
        ])
        .assert()
        .code(2);
    assert_eq!(record(&invalid)["code"], 2);
    let malformed = cli(dir)
        .args(["--json", "protect", "--intensity", "66"])
        .assert()
        .code(2);
    assert_eq!(record(&malformed)["code"], 2);
}

#[test]
fn human_batch_results_include_summary_and_empty_folder_fails() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("art")).unwrap();
    cli(dir)
        .args(["watermark", "extract", "art", "--length", "2"])
        .assert()
        .code(1);
    sample(&dir.join("art/a.png"));
    let ok = cli(dir)
        .args(["watermark", "embed", "art", "--text", "hi", "-o", "out"])
        .assert()
        .success();
    assert!(String::from_utf8_lossy(&ok.get_output().stdout).contains("1 succeeded"));
}

#[cfg(unix)]
#[test]
fn directory_symlinks_cannot_redirect_batch_writes() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("art/nested")).unwrap();
    fs::create_dir_all(dir.join("out")).unwrap();
    fs::create_dir_all(dir.join("unrelated")).unwrap();
    sample(&dir.join("art/nested/a.png"));
    std::os::unix::fs::symlink(dir.join("unrelated"), dir.join("out/nested")).unwrap();
    cli(dir)
        .args([
            "watermark",
            "embed",
            "art",
            "--text",
            "hi",
            "-o",
            "out",
            "--recursive",
            "--overwrite",
        ])
        .assert()
        .code(2);
    assert!(!dir.join("unrelated/a.png").exists());
}

#[test]
fn protection_batch_chooses_extensions_and_preserves_model_error_code() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("art")).unwrap();
    sample(&dir.join("art/a.WEBP"));
    sample(&dir.join("art/b.png"));
    for (quality, extension) in [
        (None, "jpg"),
        (Some("1"), "jpg"),
        (Some("99"), "jpg"),
        (Some("100"), "png"),
    ] {
        let mut command = cli(dir);
        command.args(["protect", "art", "-o", "out", "--json"]);
        if let Some(q) = quality {
            command.args(["--output-quality", q]);
        }
        let assertion = command.assert().code(3);
        let report = record(&assertion);
        assert_eq!(report["summary"]["failed"], 2);
        for entry in report["results"].as_array().unwrap() {
            assert_eq!(entry["code"], 3);
            assert!(entry["output"].as_str().unwrap().ends_with(extension));
        }
        assert!(!dir.join("out").exists());
    }
}

#[test]
fn all_failed_with_mixed_errors_returns_one() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("art")).unwrap();
    fs::write(
        dir.join("art/a.png"),
        include_bytes!("fixtures/hope-re-2.6.3.png"),
    )
    .unwrap();
    fs::write(dir.join("art/b.png"), b"bad").unwrap();
    let result = cli(dir)
        .args([
            "watermark",
            "verify",
            "art",
            "--seed",
            "7",
            "--expect",
            "X",
            "--json",
        ])
        .assert()
        .code(1);
    let json = record(&result);
    assert_eq!(json["results"][0]["code"], 4);
    assert_eq!(json["results"][1]["code"], 1);
    assert_eq!(json["summary"]["succeeded"], 0);
}

#[test]
fn preflight_catches_a_file_that_would_be_an_output_directory() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("art/x.png")).unwrap();
    sample(&dir.join("art/x.webp"));
    sample(&dir.join("art/x.png/child.png"));
    cli(dir)
        .args([
            "watermark",
            "embed",
            "art",
            "-o",
            "out",
            "--text",
            "hi",
            "--recursive",
            "--overwrite",
        ])
        .assert()
        .code(2);
    assert!(!dir.join("out").exists());
}

#[cfg(unix)]
#[test]
fn ctrl_c_keeps_finished_files_and_stops_the_batch() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("art")).unwrap();
    for index in 0..64 {
        fs::write(
            dir.join(format!("art/{index:02}.png")),
            include_bytes!("fixtures/gradient.png"),
        )
        .unwrap();
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_hope-re"))
        .current_dir(dir)
        .env("RAYON_NUM_THREADS", "1")
        .args([
            "watermark",
            "embed",
            "art",
            "-o",
            "out",
            "--text",
            "test",
            "--json",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !dir.join("out/00.png").exists() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "exited before first output"
        );
        if start.elapsed() > Duration::from_secs(30) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("timed out waiting for initial output");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap()
        .success());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["code"], 130);
    assert_eq!(report["error"], "interrupted");
    let finished = fs::read_dir(dir.join("out")).unwrap().count();
    assert!((1..64).contains(&finished));
    assert_eq!(report["summary"]["succeeded"], finished);
    assert!(image::open(dir.join("out/00.png")).is_ok());
}

#[test]
fn unresolved_destination_cannot_change_the_discovered_input_tree() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("art/out")).unwrap();
    sample(&dir.join("art/a.png"));
    sample(&dir.join("art/out/a.png"));
    let old = fs::read(dir.join("art/out/a.png")).unwrap();
    cli(dir)
        .args([
            "watermark",
            "embed",
            "art",
            "--text",
            "ABC",
            "-o",
            "art/new/../out",
            "--recursive",
            "--overwrite",
        ])
        .assert()
        .code(2);
    assert_eq!(fs::read(dir.join("art/out/a.png")).unwrap(), old);
    assert!(!dir.join("art/out/out").exists());
    assert!(!dir.join("art/new").exists());
}
