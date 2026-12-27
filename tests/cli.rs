use assert_cmd::Command;

fn cli() -> Command {
    Command::cargo_bin("hope-re").unwrap()
}

#[test]
fn all_commands_have_help_without_models() {
    for command in [
        "",
        "protect",
        "watermark embed",
        "watermark verify",
        "watermark extract",
        "models status",
        "models download",
    ] {
        let output = cli()
            .args(command.split_whitespace())
            .arg("--help")
            .assert()
            .success();
        let help = String::from_utf8_lossy(&output.get_output().stdout);
        assert!(help.contains("Usage: hope-re"), "{command}: {help}");
        if !command.is_empty() {
            assert!(
                help.contains("--json") && help.contains("--quiet"),
                "{command}: {help}"
            );
        }
    }
    cli()
        .arg("--version")
        .assert()
        .success()
        .stdout(format!("hope-re {}\n", env!("CARGO_PKG_VERSION")));
}

#[test]
fn invalid_arguments_are_usage_errors_before_io() {
    for args in [
        "protect a.png",
        "protect a.png -o x.jpg --style sketch",
        "protect a.png -o x.png --algorithm glaze --target cat",
        "protect a.png -o x.png --algorithm nightshade --style cubist",
        "protect a.png -o x.png --preset",
        "protect a.png -o x.png --preset unknown",
        "protect a.png -o x.png --preset light --preset strong",
        "protect a.png -o x.png --preset strong --intensity 51",
        "protect a.png -o x.png --preset preview --render-quality 1",
        "protect a.png -o x.png --preset light --style watercolor",
        "protect a.png -o x.png --intensity 0",
        "protect a.png -o x.png --intensity 51",
        "protect a.png -o x.png --intensity 0.3",
        "protect a.png -o x.png --render-quality 1",
        "protect a.png -o x.png --output-quality 0",
        "protect a.png -o x.png --output-quality 101",
        "protect a.png -o x.png --device gpu",
        "protect a.png -o x.png --algorithm noise --algorithm glaze",
        "protect a.png -o x.png --seed 1",
        "watermark extract file.png --length 0",
        "watermark extract file.png --length 4097",
        "watermark verify a.png --length 5",
        "watermark verify a.png --expect hi --seed 18446744073709551616",
        "watermark embed a.png -o x.png",
        "watermark embed a.png -o x.png --text hello --preset light",
        "models status --preset light",
        "models download",
        "models download unknown",
        "models status all",
        "models status --overwrite",
    ] {
        let result = cli().args(args.split_whitespace()).assert().code(2);
        assert!(!result.get_output().stderr.is_empty(), "{args}");
    }
}

#[test]
fn duplicate_options_are_rejected_across_subcommands() {
    for args in [
        "--json models status --json",
        "--quiet watermark --quiet verify a.png --expect a",
        "watermark --seed=0 extract a.png --length 1 --seed 1",
        "models --models-dir one status --models-dir=two",
    ] {
        cli().args(args.split_whitespace()).assert().code(2);
    }
}

#[cfg(unix)]
#[test]
fn closed_stdout_does_not_panic_in_a_pipeline() {
    use std::{
        os::fd::OwnedFd,
        os::unix::net::UnixStream,
        process::{Command, Stdio},
    };
    let tmp = tempfile::tempdir().unwrap();
    for json in [false, true] {
        let (sender, receiver) = UnixStream::pair().unwrap();
        drop(receiver);
        let mut command = Command::new(env!("CARGO_BIN_EXE_hope-re"));
        if json {
            command.arg("--json");
        }
        let output = command
            .args(["models", "status"])
            .env("HOPE_MODELS", tmp.path())
            .stdout(Stdio::from(OwnedFd::from(sender)))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    }
}
