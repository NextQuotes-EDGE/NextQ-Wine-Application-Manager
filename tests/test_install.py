import hashlib
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest


PROJECT_ROOT = pathlib.Path(__file__).resolve().parents[1]
INSTALLER = PROJECT_ROOT / "scripts" / "install.sh"


class InstallerTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="parrot-wine32-install-tests-")
        self.root = pathlib.Path(self.temporary.name)
        self.project = self.root / "project"
        self.home = self.root / "home"
        self.home.mkdir()
        (self.project / "bin").mkdir(parents=True)
        (self.project / "scripts" / "lib").mkdir(parents=True)
        shutil.copy2(PROJECT_ROOT / "bin" / "parrot-wine32", self.project / "bin")
        shutil.copy2(
            PROJECT_ROOT / "scripts" / "lib" / "exchange.sh",
            self.project / "scripts" / "lib",
        )
        shutil.copy2(INSTALLER, self.project / "scripts" / "install.sh")
        setup_container = self.project / "scripts" / "setup-container.sh"
        setup_container.write_text(
            "#!/usr/bin/env bash\nset -euo pipefail\n: > \"$SETUP_MARKER\"\n",
            encoding="utf-8",
        )
        setup_container.chmod(0o755)
        self.environment = os.environ.copy()
        self.environment.update(
            {
                "HOME": str(self.home),
                "SETUP_MARKER": str(self.root / "setup-called"),
            }
        )

    def tearDown(self):
        self.temporary.cleanup()

    def run_installer(self):
        return subprocess.run(
            [str(self.project / "scripts" / "install.sh")],
            env=self.environment,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_installs_launcher_helper_and_private_manifest(self):
        result = self.run_installer()
        self.assertEqual(result.returncode, 0, result.stderr)
        launcher = self.home / ".local" / "bin" / "parrot-wine32"
        helper_dir = self.home / ".local" / "lib" / "parrot-wine32"
        helper = helper_dir / "exchange.sh"
        manifest = helper_dir / ".installed-manifest"
        self.assertEqual(launcher.read_bytes(), (self.project / "bin" / "parrot-wine32").read_bytes())
        self.assertEqual(helper.read_bytes(), (self.project / "scripts" / "lib" / "exchange.sh").read_bytes())
        self.assertEqual(launcher.stat().st_mode & 0o777, 0o755)
        self.assertEqual(helper.stat().st_mode & 0o777, 0o644)
        self.assertEqual(manifest.stat().st_mode & 0o777, 0o600)
        manifest_text = manifest.read_text(encoding="utf-8")
        self.assertIn(
            f"launcher={hashlib.sha256(launcher.read_bytes()).hexdigest()}",
            manifest_text,
        )
        self.assertIn(f"helper={hashlib.sha256(helper.read_bytes()).hexdigest()}", manifest_text)
        self.assertTrue((self.home / ".local" / "share" / "parrot-wine32-installer" / ".lock").exists())

    def test_keeps_one_previous_managed_install_on_upgrade(self):
        first = self.run_installer()
        self.assertEqual(first.returncode, 0, first.stderr)
        launcher = self.home / ".local" / "bin" / "parrot-wine32"
        old_launcher = launcher.read_bytes()
        source_launcher = self.project / "bin" / "parrot-wine32"
        source_launcher.write_bytes(old_launcher + b"\n# updated test fixture\n")

        second = self.run_installer()
        self.assertEqual(second.returncode, 0, second.stderr)
        helper_dir = self.home / ".local" / "lib" / "parrot-wine32"
        self.assertEqual(launcher.read_bytes(), source_launcher.read_bytes())
        self.assertEqual((helper_dir / "previous-launcher").read_bytes(), old_launcher)
        self.assertTrue((helper_dir / "previous-manifest").is_file())

    def test_rejects_symlinked_launcher_directory_before_setup(self):
        local_dir = self.home / ".local"
        local_dir.mkdir()
        outside = self.root / "outside"
        outside.mkdir()
        (local_dir / "bin").symlink_to(outside, target_is_directory=True)

        result = self.run_installer()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("symlinked installation path", result.stderr)
        self.assertFalse(pathlib.Path(self.environment["SETUP_MARKER"]).exists())
        self.assertEqual(list(outside.iterdir()), [])

    def test_rejects_tampered_managed_install_before_setup(self):
        launcher = self.home / ".local" / "bin" / "parrot-wine32"
        helper_dir = self.home / ".local" / "lib" / "parrot-wine32"
        launcher.parent.mkdir(parents=True)
        helper_dir.mkdir(parents=True)
        launcher.write_text("modified launcher\n", encoding="utf-8")
        (helper_dir / "exchange.sh").write_text("modified helper\n", encoding="utf-8")
        manifest = helper_dir / ".installed-manifest"
        manifest.write_text("version=1.1.0\nlauncher=invalid\nhelper=invalid\n", encoding="utf-8")
        manifest.chmod(0o600)

        result = self.run_installer()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("ownership manifest", result.stderr)
        self.assertFalse(pathlib.Path(self.environment["SETUP_MARKER"]).exists())
        self.assertEqual(launcher.read_text(encoding="utf-8"), "modified launcher\n")


if __name__ == "__main__":
    unittest.main(verbosity=2)
