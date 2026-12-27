"""Check a locally built archive outside Cargo, without downloading any models."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

FIXTURES = Path(__file__).resolve().parents[1] / "tests" / "fixtures"


def verify_checksum(archive):
    checksum = Path(f"{archive}.sha256").read_text().strip()
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    if checksum != f"{digest}  {archive.name}":
        raise ValueError(f"checksum mismatch for {archive}")
    return checksum


def smoke(archive, models_dir=None):
    verify_checksum(archive)
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        shutil.unpack_archive(archive, root)
        (install,) = root.iterdir()
        binary = install / ("hope-re.exe" if os.name == "nt" else "hope-re")
        assert (install / "LICENSE").is_file()
        assert (install / "README.md").is_file()
        for doc in ("onnxruntime-license.txt", "onnxruntime-notices.txt", "rust-dependencies.txt"):
            assert (install / "licenses" / doc).stat().st_size > 0
        assert not any(install.rglob("*.onnx"))
        assert not any(path.is_symlink() for path in install.rglob("*"))
        env = os.environ.copy()
        env["HOPE_MODELS"] = str(root / "empty")
        for name in ("ORT_DYLIB_PATH", "ORT_LIB_LOCATION", "LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH"):
            env.pop(name, None)

        def run(*args):
            return subprocess.check_output([binary, *args], cwd=root, env=env, timeout=120)

        assert b"hope-re" in run("--version")
        assert b"protect" in run("--help")
        assert b"--preset" in run("protect", "--help")
        status = json.loads(run("models", "status", "--json"))
        assert [m["status"] for m in status["models"]] == ["missing"] * 3
        run("watermark", "verify", FIXTURES / "hope-re-2.6.3.png", "--expect", "希望 Chào", "--seed", "7")
        run("watermark", "embed", FIXTURES / "gradient.png", "-o", "signed.png", "--text", "Café")
        extracted = run("watermark", "extract", "signed.png", "--length", "5", "--json")
        assert json.loads(extracted)["text"] == "Café"
        if models_dir:
            result = run("protect", FIXTURES / "gradient.png", "-o", "protected.png",
                         "--preset", "preview", "--models-dir", models_dir.resolve(), "--json")
            assert json.loads(result)["algorithm"] == "noise"
            assert (root / "protected.png").read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
    print(f"Smoke tests passed for {archive.name}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--models-dir", type=Path, help="also test a local Noise model")
    args = parser.parse_args()
    smoke(args.archive, args.models_dir)
