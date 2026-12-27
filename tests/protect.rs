mod common;

use common::{cli, sample};
use std::{env, fs, path::PathBuf};
use tempfile::tempdir;

#[test]
fn preset_keeps_algorithm_and_output_choices_for_files_and_folders() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("art")).unwrap();
    sample(&dir.join("art/image.png"));
    for (input, output, options, model) in [
        (
            "art/image.png",
            "glazed.png",
            "--algorithm glaze --style sketch",
            "glaze",
        ),
        (
            "art",
            "batch",
            "--algorithm nightshade --target cat --output-quality 100",
            "nightshade",
        ),
    ] {
        let result = cli(dir)
            .args([
                "protect", input, "-o", output, "--preset", "strong", "--json",
            ])
            .args(options.split_whitespace())
            .assert()
            .code(3);
        let json: serde_json::Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
        let record = if input == "art" {
            &json["results"][0]
        } else {
            &json
        };
        assert!(record["error"]
            .as_str()
            .unwrap()
            .contains(&format!("models download {model}")));
        assert!(record["output"].as_str().unwrap().ends_with(".png"));
        assert!(!dir.join(output).exists());
    }
}

#[test]
fn validates_destination_before_loading_models() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    sample(&dir.join("art.png"));
    for args in [
        "out.png --output-quality 92",
        "out.jpg --output-quality 100",
        "out.jpeg --output-quality 100",
        "out.webp",
        "out.jfif",
        "out.apng",
        "out",
        "art.png --overwrite",
        "out.png --recursive",
    ] {
        cli(dir)
            .args(["protect", "art.png", "-o"])
            .args(args.split_whitespace())
            .assert()
            .code(2);
    }
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    cli(dir)
        .args(["protect", "missing.png", "-o", "missing.png", "--overwrite"])
        .assert()
        .code(2);
    fs::write(dir.join("out.png"), b"kept").unwrap();
    cli(dir)
        .args([
            "protect",
            "art.png",
            "-o",
            "out.png",
            "--output-quality",
            "1",
        ])
        .assert()
        .code(2);
    assert_eq!(fs::read(dir.join("out.png")).unwrap(), b"kept");
}

#[test]
fn missing_model_does_not_hide_invalid_images() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::write(dir.join("bad.png"), b"bad").unwrap();
    cli(dir)
        .args(["protect", "bad.png", "-o", "out.png"])
        .assert()
        .code(1);
    assert!(!dir.join("out.png").exists());
}

#[test]
fn unavailable_accelerator_reports_a_device_error() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    sample(&dir.join("art.png"));
    let device = if cfg!(target_os = "macos") {
        "cuda"
    } else {
        "coreml"
    };
    let output = cli(dir)
        .args(["protect", "art.png", "-o", "out.jpg", "--device", device])
        .assert()
        .code(1);
    assert!(String::from_utf8_lossy(&output.get_output().stderr).contains("--device cpu"));
    assert!(!dir.join("out.jpg").exists());
}

#[test]
#[ignore = "requires all three verified models in HOPE_MODELS"]
fn real_models_produce_png_and_jpeg_on_cpu() {
    let models = PathBuf::from(env::var_os("HOPE_MODELS").unwrap())
        .canonicalize()
        .unwrap();
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    sample(&dir.join("art.png"));
    let original = image::open(dir.join("art.png")).unwrap().into_rgba8();
    for (algorithm, params, output) in [
        ("noise", "", "noise.png"),
        ("glaze", "--style watercolor", "glaze.jpg"),
        (
            "nightshade",
            "--target cat --output-quality 100",
            "nightshade.png",
        ),
    ] {
        cli(dir)
            .args([
                "protect",
                "art.png",
                "-o",
                output,
                "--algorithm",
                algorithm,
                "--preset",
                "preview",
                "--device",
                "cpu",
            ])
            .args(params.split_whitespace())
            .env("HOPE_MODELS", &models)
            .assert()
            .success();
        let bytes = fs::read(dir.join(output)).unwrap();
        assert_eq!(
            image::guess_format(&bytes).unwrap(),
            image::ImageFormat::from_path(output).unwrap()
        );
        let protected = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!(original.dimensions(), protected.dimensions());
        assert!(original
            .pixels()
            .zip(protected.pixels())
            .any(|(a, b)| a[0] != b[0]));
        if output.ends_with(".png") {
            assert!(original
                .pixels()
                .zip(protected.pixels())
                .all(|(a, b)| a[3] == b[3]));
        }
    }
}

#[test]
#[ignore = "requires the verified Noise model in HOPE_MODELS"]
fn real_batch_processes_two_files_in_one_session() {
    let models = PathBuf::from(env::var_os("HOPE_MODELS").unwrap())
        .canonicalize()
        .unwrap();
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("art/nested")).unwrap();
    sample(&dir.join("art/one.png"));
    sample(&dir.join("art/nested/two.webp"));
    let batch = cli(dir)
        .args([
            "protect",
            "art",
            "-o",
            "out",
            "--recursive",
            "--device",
            "cpu",
            "--preset",
            "light",
            "--render-quality",
            "0",
            "--json",
        ])
        .env("HOPE_MODELS", models)
        .assert()
        .success();
    let report: serde_json::Value = serde_json::from_slice(&batch.get_output().stdout).unwrap();
    assert_eq!(report["summary"]["succeeded"], 2);
    for record in report["results"].as_array().unwrap() {
        assert_eq!(record["device"], "cpu");
        assert_eq!(record["algorithm"], "noise");
        assert_eq!(record["code"], 0);
    }
    for file in ["out/nested/two.jpg", "out/one.jpg"] {
        assert_eq!(image::image_dimensions(dir.join(file)).unwrap(), (128, 128));
    }
}

// Exercise a CUDA build even on a host without an NVIDIA driver by isolating
// the executable from its provider libraries.
#[cfg(all(feature = "cuda", target_os = "linux"))]
#[test]
#[ignore = "requires the verified Noise model in HOPE_MODELS"]
fn unavailable_cuda_fails_explicitly_but_auto_uses_cpu() {
    let models = PathBuf::from(env::var_os("HOPE_MODELS").unwrap())
        .canonicalize()
        .unwrap();
    let tmp = tempdir().unwrap();
    let dir = tmp.path();
    fs::copy(env!("CARGO_BIN_EXE_hope-re"), dir.join("hope-re")).unwrap();
    sample(&dir.join("input.png"));
    let command = |device: &str| {
        assert_cmd::Command::new(dir.join("hope-re"))
            .current_dir(dir)
            .env("HOPE_MODELS", &models)
            .args([
                "protect",
                "input.png",
                "--device",
                device,
                "--render-quality",
                "0",
                "--json",
                "-o",
                "out.png",
            ])
            .assert()
    };
    let explicit = command("cuda").code(1);
    let error = String::from_utf8_lossy(&explicit.get_output().stderr);
    assert!(error.contains("--device cpu"), "{error}");
    assert!(!dir.join("out.png").exists());
    let auto = command("auto").success();
    let record: serde_json::Value = serde_json::from_slice(&auto.get_output().stdout).unwrap();
    assert_eq!(record["device"], "cpu");
}
