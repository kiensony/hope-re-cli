"""Offline tests for the GitHub release inputs."""
import hashlib
from pathlib import Path
import tempfile
import unittest

from release import check_tag, write_manifest


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.assets = Path(tmp.name)
        self.lines = []
        for name in (
            "hope-re-1.2.3-aarch64-apple-darwin.tar.gz",
            "hope-re-1.2.3-aarch64-unknown-linux-gnu.tar.gz",
            "hope-re-1.2.3-x86_64-pc-windows-msvc-cuda.zip",
            "hope-re-1.2.3-x86_64-pc-windows-msvc.zip",
            "hope-re-1.2.3-x86_64-unknown-linux-gnu-cuda.tar.gz",
            "hope-re-1.2.3-x86_64-unknown-linux-gnu.tar.gz",
        ):
            data = name.encode()
            (self.assets / name).write_bytes(data)
            line = f"{hashlib.sha256(data).hexdigest()}  {name}"
            self.lines.append(line)
            newline = "\r\n" if name.endswith(".zip") else "\n"
            (self.assets / (name + ".sha256")).write_bytes((line + newline).encode())

    def test_tag_must_match_cargo_version_exactly(self):
        check_tag("v1.2.3", "1.2.3")
        check_tag("v1.2.3-rc.1", "1.2.3-rc.1")
        for tag in ("1.2.3", "v1.2.4", "v1.2.3-rc.1", "v1.2.3/other"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                check_tag(tag, "1.2.3")

    def test_manifest_covers_every_archive_and_can_be_regenerated(self):
        for _ in range(2):
            write_manifest(self.assets, "1.2.3")
            self.assertTrue((self.assets / "SHA256SUMS").is_file())
            self.assertEqual((self.assets / "SHA256SUMS").read_text().splitlines(), self.lines)

    def assert_rejected(self):
        with self.assertRaises(ValueError):
            write_manifest(self.assets, "1.2.3")
        self.assertFalse((self.assets / "SHA256SUMS").exists())

    def test_missing_archive(self):
        (self.assets / "hope-re-1.2.3-x86_64-pc-windows-msvc-cuda.zip").unlink()
        self.assert_rejected()

    def test_archives_from_a_different_version(self):
        with self.assertRaises(ValueError):
            write_manifest(self.assets, "1.2.4")

    def test_missing_checksum(self):
        next(self.assets.glob("*.sha256")).unlink()
        self.assert_rejected()

    def test_corrupt_archive(self):
        next(self.assets.glob("*.tar.gz")).write_bytes(b"truncated")
        self.assert_rejected()

    def test_swapped_checksums(self):
        first, second, *_ = self.assets.glob("*.sha256")
        first.write_bytes(second.read_bytes())
        self.assert_rejected()

    def test_unexpected_file(self):
        (self.assets / "noise_algorithm.onnx").write_bytes(b"unexpected")
        self.assert_rejected()

    def test_manifest_cannot_overwrite_an_archive_through_a_symlink(self):
        archive = next(self.assets.glob("*.zip"))
        original = archive.read_bytes()
        try:
            (self.assets / "SHA256SUMS").symlink_to(archive)
        except OSError as error:
            self.skipTest(f"symlinks unavailable: {error}")
        with self.assertRaises(ValueError):
            write_manifest(self.assets, "1.2.3")
        self.assertEqual(archive.read_bytes(), original)
