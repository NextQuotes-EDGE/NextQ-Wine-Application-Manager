import hashlib
import io
import json
import os
import pathlib
import subprocess
import tarfile
import tempfile
import unittest


PROJECT_ROOT = pathlib.Path(__file__).resolve().parents[1]
ARCHIVER = PROJECT_ROOT / "scripts" / "lib" / "prefix_archive.py"
WINE_VERSION = "10.0~repack-6"


class PrefixArchiveTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="parrot-wine32-archive-tests-")
        self.root = pathlib.Path(self.temporary.name)
        self.data_root = self.root / "data"
        self.data_root.mkdir(mode=0o700)
        for prefix, arch in (("prefix32", "win32"), ("prefix64", "win64")):
            path = self.data_root / prefix
            path.mkdir(mode=0o700)
            (path / "system.reg").write_text(
                f"WINE REGISTRY Version 2\n#arch={arch}\n", encoding="utf-8"
            )
            (path / "user.reg").write_text("[Software\\\\Test]\n", encoding="utf-8")
        self.backups = self.root / "backups"
        self.backups.mkdir(mode=0o700)
        self.archive = self.backups / "backup.tar.gz"

    def tearDown(self):
        self.temporary.cleanup()

    def run_archiver(self, *args):
        return subprocess.run(
            ["python3", str(ARCHIVER), *args],
            capture_output=True,
            text=True,
            check=False,
        )

    def create_archive(self):
        return self.run_archiver(
            "create",
            "--root",
            str(self.data_root),
            "--output",
            str(self.archive),
            "--wine-version",
            WINE_VERSION,
        )

    def test_creates_private_checked_archive_and_extracts_both_architectures(self):
        created = self.create_archive()
        self.assertEqual(created.returncode, 0, created.stderr)
        self.assertEqual(self.archive.stat().st_mode & 0o777, 0o600)
        self.assertEqual(pathlib.Path(f"{self.archive}.sha256").stat().st_mode & 0o777, 0o600)

        verified = self.run_archiver(
            "verify", "--archive", str(self.archive), "--wine-version", WINE_VERSION
        )
        self.assertEqual(verified.returncode, 0, verified.stderr)
        destination = self.root / "staging"
        destination.mkdir(mode=0o700)
        extracted = self.run_archiver(
            "extract",
            "--archive",
            str(self.archive),
            "--destination",
            str(destination),
            "--wine-version",
            WINE_VERSION,
        )
        self.assertEqual(extracted.returncode, 0, extracted.stderr)
        for prefix, arch in (("prefix32", "win32"), ("prefix64", "win64")):
            self.assertIn(f"#arch={arch}", (destination / prefix / "system.reg").read_text())
            self.assertEqual(
                (destination / prefix / "user.reg").read_text(),
                (self.data_root / prefix / "user.reg").read_text(),
            )

    def test_refuses_symlinks_in_source_prefix(self):
        target = self.root / "outside"
        target.write_text("outside\n", encoding="utf-8")
        (self.data_root / "prefix32" / "linked").symlink_to(target)
        result = self.create_archive()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("link", result.stderr)
        self.assertFalse(self.archive.exists())

    def test_rejects_checksum_mismatch(self):
        self.assertEqual(self.create_archive().returncode, 0)
        with self.archive.open("ab") as archive:
            archive.write(b"tamper")
        result = self.run_archiver(
            "verify", "--archive", str(self.archive), "--wine-version", WINE_VERSION
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("checksum", result.stderr)

    def test_rejects_archive_traversal_before_extracting(self):
        metadata = {
            "format": "parrot-wine32-prefixes",
            "schema": 1,
            "wine_version": WINE_VERSION,
            "uid": os.getuid(),
            "gid": os.getgid(),
            "architectures": {"prefix32": "win32", "prefix64": "win64"},
        }
        with tarfile.open(self.archive, "w:gz") as archive:
            for name, content in (
                ("metadata.json", json.dumps(metadata).encode()),
                ("../outside", b"escaped"),
            ):
                member = tarfile.TarInfo(name)
                member.size = len(content)
                member.uid = os.getuid()
                member.gid = os.getgid()
                archive.addfile(member, io.BytesIO(content))
        self.archive.chmod(0o600)
        digest = hashlib.sha256(self.archive.read_bytes()).hexdigest()
        checksum = pathlib.Path(f"{self.archive}.sha256")
        checksum.write_text(f"{digest}\n", encoding="ascii")
        checksum.chmod(0o600)
        destination = self.root / "staging"
        destination.mkdir(mode=0o700)

        result = self.run_archiver(
            "extract",
            "--archive",
            str(self.archive),
            "--destination",
            str(destination),
            "--wine-version",
            WINE_VERSION,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unsafe archive member path", result.stderr)
        self.assertFalse((self.root / "outside").exists())
        self.assertEqual(list(destination.iterdir()), [])

    def test_rejects_wrong_wine_version(self):
        self.assertEqual(self.create_archive().returncode, 0)
        result = self.run_archiver(
            "verify", "--archive", str(self.archive), "--wine-version", "10.0~repack-5"
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Wine version", result.stderr)


if __name__ == "__main__":
    unittest.main(verbosity=2)
