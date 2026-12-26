"""Build a Hope RE release archive and its SHA-256 checksum (Python 3.11+)."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def rust_notices(packages, destination):
    """Collect the license files shipped with the locked crates for this target."""
    with destination.open("w", encoding="utf-8", newline="\n") as stream:
        for crate in packages:
            if not crate["source"]:
                continue
            print(f"\n{crate['name']} {crate['version']} ({crate['license']})", file=stream)
            print(crate["repository"] or f"https://crates.io/crates/{crate['name']}", file=stream)
            source = Path(crate["manifest_path"]).parent
            for doc in sorted(source.iterdir()):
                if doc.is_file() and doc.name.lower().startswith(("license", "copying", "notice", "copyright")):
                    print(doc.read_text(encoding="utf-8", errors="replace"), file=stream)


def package(cuda, target):
    triple = target or next(line.split()[1] for line in subprocess.check_output(
        ["rustc", "-vV"], text=True
    ).splitlines() if line.startswith("host:"))
    features = ["--features", "cuda"] if cuda else []
    platform = ["--target", target] if target else []
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", triple, *features
    ]))
    version = next(p["version"] for p in metadata["packages"] if p["id"] == metadata["resolve"]["root"])
    build_dir = Path(metadata["target_directory"])
    if cuda:
        build_dir /= "cuda"
    subprocess.run([
        "cargo", "build", "--locked", "--release", "--bin", "hope-re", "--target-dir", build_dir,
        *platform, *features
    ], check=True)

    release = build_dir / (target or "") / "release"
    windows = "windows" in triple
    name = f"hope-re-{version}-{triple}" + ("-cuda" if cuda else "")
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        bundle = Path(tmp) / name
        bundle.mkdir()
        shutil.copy2(release / ("hope-re.exe" if windows else "hope-re"), bundle)
        # ort-sys links the core statically and stages provider libraries as symlinks.
        runtime = {"directml.dll"} if windows else set()
        if cuda:
            for provider in ("cuda", "shared"):
                stem = f"onnxruntime_providers_{provider}"
                runtime.add(f"{stem}.dll" if windows else f"lib{stem}.so")
        for lib in release.iterdir():
            if lib.name.lower() in runtime:
                shutil.copy2(lib, bundle)
                runtime.remove(lib.name.lower())
        missing = runtime - {"directml.dll"}
        if missing:
            raise FileNotFoundError(f"missing ONNX Runtime libraries {sorted(missing)}")
        for doc in ("LICENSE", "README.md", "PARAMETERS.md", "PLAN.md"):
            shutil.copy2(ROOT / doc, bundle)
        shutil.copytree(ROOT / "licenses", bundle / "licenses")
        rust_notices(metadata["packages"], bundle / "licenses" / "rust-dependencies.txt")
        archive = Path(shutil.make_archive(
            str(dist / name), "zip" if windows else "gztar", root_dir=tmp, base_dir=name
        ))
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    Path(f"{archive}.sha256").write_text(f"{digest}  {archive.name}\n", encoding="ascii")
    print(archive)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cuda", action="store_true", help="build a separate CUDA archive")
    parser.add_argument("--target", default=os.environ.get("CARGO_BUILD_TARGET"),
                        help="Rust target triple for a configured cross toolchain")
    args = parser.parse_args()
    os.chdir(ROOT)
    package(args.cuda, args.target)
