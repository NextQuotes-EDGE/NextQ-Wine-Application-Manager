import fcntl
import os
import pathlib
import subprocess
import tempfile
import unittest


PROJECT_ROOT = pathlib.Path(__file__).resolve().parents[1]
HELPER = PROJECT_ROOT / "scripts" / "lib" / "exchange.sh"


class ExchangeHelperTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="parrot-wine32-exchange-tests-")
        self.root = pathlib.Path(self.temporary.name) / "data" / "parrot-wine32"

    def tearDown(self):
        self.temporary.cleanup()

    def run_helper(self, function, *args):
        command = (
            f"source {str(HELPER)!r}; "
            f"{function} {str(self.root)!r} {os.getuid()} {os.getgid()} "
            f"{args[0]!r} data_root"
        )
        return subprocess.run(
            ["bash", "-c", command],
            capture_output=True,
            text=True,
            check=False,
        )

    def run_recovery(self):
        command = (
            f"source {str(HELPER)!r}; "
            f"parrot_wine32_recover_prefix_restore {str(self.root)!r} {os.getuid()}"
        )
        return subprocess.run(
            ["bash", "-c", command],
            capture_output=True,
            text=True,
            check=False,
        )

    def make_prefix(self, name, arch, text):
        self.root.mkdir(mode=0o700, parents=True, exist_ok=True)
        prefix = self.root / name
        prefix.mkdir(mode=0o700)
        (prefix / "system.reg").write_text(
            f"WINE REGISTRY Version 2\n#arch={arch}\n{ text }\n",
            encoding="utf-8",
        )
        return prefix

    def write_restore_journal(self, stage_name, replacing):
        journal = self.root / ".prefix-restore-journal"
        journal.write_text(
            "format=parrot-wine32-prefix-restore-v1\n"
            f"stage={stage_name}\nreplacing={replacing}\n",
            encoding="utf-8",
        )
        journal.chmod(0o600)
        return journal

    def test_creates_private_owned_marker_and_lock(self):
        result = self.run_helper("parrot_wine32_lock_data_root", "create")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.root.stat().st_mode & 0o777, 0o700)
        self.assertEqual((self.root / ".parrot-wine32-owner").stat().st_mode & 0o777, 0o600)
        self.assertEqual((self.root / ".lock").stat().st_mode & 0o777, 0o600)
        self.assertEqual(
            (self.root / ".parrot-wine32-owner").read_text(encoding="utf-8"),
            f"parrot-wine32\nversion=1.1.0\nuid={os.getuid()}\ngid={os.getgid()}\n",
        )

    def test_rejects_symlinked_data_root(self):
        self.root.parent.mkdir(parents=True)
        target = self.root.parent / "target"
        target.mkdir()
        self.root.symlink_to(target, target_is_directory=True)
        result = self.run_helper("parrot_wine32_lock_data_root", "create")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("symlinked project data root", result.stderr)

    def test_rejects_invalid_owner_marker(self):
        self.assertEqual(self.run_helper("parrot_wine32_lock_data_root", "create").returncode, 0)
        (self.root / ".parrot-wine32-owner").write_text("other project\n", encoding="utf-8")
        result = self.run_helper("parrot_wine32_lock_data_root", "validate")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("ownership marker does not match", result.stderr)

    def test_rejects_lock_contention(self):
        self.assertEqual(self.run_helper("parrot_wine32_lock_data_root", "create").returncode, 0)
        with (self.root / ".lock").open("a", encoding="utf-8") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            result = self.run_helper("parrot_wine32_lock_data_root", "validate")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Another parrot-wine32 operation", result.stderr)

    def test_prefix_architecture_validation(self):
        self.root.mkdir(parents=True)
        registry = self.root / "system.reg"
        registry.write_text("WINE REGISTRY Version 2\n#arch=win32\n", encoding="utf-8")
        success = subprocess.run(
            ["bash", "-c", f"source {str(HELPER)!r}; parrot_wine32_require_prefix_arch {str(registry)!r} win32"],
            capture_output=True,
            text=True,
            check=False,
        )
        failure = subprocess.run(
            ["bash", "-c", f"source {str(HELPER)!r}; parrot_wine32_require_prefix_arch {str(registry)!r} win64"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(success.returncode, 0, success.stderr)
        self.assertNotEqual(failure.returncode, 0)
        self.assertIn("architecture mismatch", failure.stderr)

    def test_recovers_old_prefixes_after_interrupted_replacement(self):
        old32 = self.make_prefix("prefix32", "win32", "old")
        old64 = self.make_prefix("prefix64", "win64", "old")
        stage = self.root / ".restore-abcdef"
        stage.mkdir(mode=0o700)
        old32.rename(stage / "previous32")
        old64.rename(stage / "previous64")
        self.make_prefix("prefix32", "win32", "new")
        self.write_restore_journal(stage.name, 1)

        result = self.run_recovery()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Recovered", result.stderr)
        self.assertIn("old", (self.root / "prefix32" / "system.reg").read_text())
        self.assertIn("old", (self.root / "prefix64" / "system.reg").read_text())
        self.assertFalse((self.root / ".prefix-restore-journal").exists())
        self.assertFalse(stage.exists())

    def test_removes_partial_first_restore_after_interruption(self):
        self.root.mkdir(mode=0o700, parents=True)
        stage = self.root / ".restore-abcdef"
        stage.mkdir(mode=0o700)
        self.make_prefix("prefix32", "win32", "partially restored")
        self.write_restore_journal(stage.name, 0)

        result = self.run_recovery()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse((self.root / "prefix32").exists())
        self.assertFalse((self.root / "prefix64").exists())
        self.assertFalse((self.root / ".prefix-restore-journal").exists())
        self.assertFalse(stage.exists())


if __name__ == "__main__":
    unittest.main(verbosity=2)
