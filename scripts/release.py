"""Check a release tag and optionally prepare the downloaded GitHub artifacts."""
import argparse
from pathlib import Path
import tomllib

from smoke import verify_checksum


PACKAGES = (
    "aarch64-apple-darwin.tar.gz",
    "aarch64-unknown-linux-gnu.tar.gz",
    "x86_64-pc-windows-msvc-cuda.zip",
    "x86_64-pc-windows-msvc.zip",
    "x86_64-unknown-linux-gnu-cuda.tar.gz",
    "x86_64-unknown-linux-gnu.tar.gz",
)


def check_tag(tag, version):
    if tag != f"v{version}":
        raise ValueError(f"tag {tag!r} must match Cargo.toml version v{version}")


def write_manifest(directory, version):
    archives = [f"hope-re-{version}-{suffix}" for suffix in PACKAGES]
    expected = set(archives) | {name + ".sha256" for name in archives}
    files = set()
    for path in directory.iterdir():
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"unexpected entry in release assets: {path}")
        files.add(path.name)
    files.discard("SHA256SUMS")
    if expected != files:
        raise ValueError(f"missing {sorted(expected - files)}, unexpected {sorted(files - expected)}")

    lines = [verify_checksum(directory / name) for name in archives]
    (directory / "SHA256SUMS").write_text("\n".join(lines) + "\n", encoding="ascii", newline="\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag", help="v followed by the exact Cargo.toml version")
    parser.add_argument("--assets", type=Path, help="verify all six packages and write SHA256SUMS")
    args = parser.parse_args()
    cargo = Path(__file__).resolve().parents[1] / "Cargo.toml"
    version = tomllib.loads(cargo.read_text(encoding="utf-8"))["package"]["version"]
    try:
        check_tag(args.tag, version)
        if args.assets:
            write_manifest(args.assets, version)
    except (OSError, ValueError) as error:
        parser.error(str(error))
