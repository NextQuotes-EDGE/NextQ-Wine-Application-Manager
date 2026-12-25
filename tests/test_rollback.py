import hashlib
import os
import pathlib
import subprocess
import tempfile
import unittest


PROJECT_ROOT = pathlib.Path(__file__).resolve().parents[1]
ROLLBACK = PROJECT_ROOT / "scripts" / "rollback.sh"
LABELS = f"true|1.1.0|10.0~repack-6|amd64|{os.getuid()}|{os.getgid()}"


class RollbackTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="parrot-wine32-rollback-tests-")
        self.root = pathlib.Path(self.temporary.name)
        self.home = self.root / "home"
        self.home.mkdir()
        self.local_bin = self.home / ".local" / "bin"
        self.helper_dir = self.home / ".local" / "lib" / "parrot-wine32"
        self.local_bin.mkdir(parents=True)
        self.helper_dir.mkdir(parents=True)
        self.launcher = self.local_bin / "parrot-wine32"
        self.helper = self.helper_dir / "exchange.sh"
        self.previous_launcher = self.helper_dir / "previous-launcher"
        self.previous_helper = self.helper_dir / "previous-exchange.sh"
        self.manifest = self.helper_dir / ".installed-manifest"
        self.previous_manifest = self.helper_dir / "previous-manifest"
        self.launcher.write_text("new launcher\n", encoding="utf-8")
        self.helper.write_text("new helper\n", encoding="utf-8")
        self.previous_launcher.write_text("old launcher\n", encoding="utf-8")
        self.previous_helper.write_text("old helper\n", encoding="utf-8")
        for path in (self.launcher, self.previous_launcher):
            path.chmod(0o755)
        for path in (self.helper, self.previous_helper):
            path.chmod(0o644)
        self.write_manifest(self.manifest, self.launcher, self.helper)
        self.write_manifest(self.previous_manifest, self.previous_launcher, self.previous_helper)
        self.log = self.root / "podman.log"
        self.fake_bin = self.root / "bin"
        self.fake_bin.mkdir()
        fake_podman = self.fake_bin / "podman"
        fake_podman.write_text(
            f"""#!/bin/sh
set -eu
printf '%s\\n' "$*" >> "$PODMAN_LOG"
case "$1 $2" in
    'info --format')
        printf 'true\\n'
        ;;
    'container exists')
        exit 1
        ;;
    'image exists')
        exit 0
        ;;
    'image inspect')
        printf '{LABELS}\\n'
        ;;
    'image tag'|'image rm')
        exit 0
        ;;
    *)
        exit 90
        ;;
esac
""",
            encoding="utf-8",
        )
        fake_podman.chmod(0o755)
        self.environment = os.environ.copy()
        self.environment.update(
            {
                "HOME": str(self.home),
                "XDG_DATA_HOME": str(self.root / "data"),
                "PATH": f"{self.fake_bin}{os.pathsep}{os.environ['PATH']}",
                "PODMAN_LOG": str(self.log),
            }
        )

    def tearDown(self):
        self.temporary.cleanup()

    def write_manifest(self, path, launcher, helper):
        digest = lambda file: hashlib.sha256(file.read_bytes()).hexdigest()
        path.write_text(
            f"version=1.1.0\nlauncher={digest(launcher)}\nhelper={digest(helper)}\n",
            encoding="utf-8",
        )
        path.chmod(0o600)

    def run_rollback(self, *args, input_text=None):
        return subprocess.run(
            [str(ROLLBACK), *args],
            env=self.environment,
            input=input_text,
            capture_output=True,
            text=True,
            check=False,
        )

    def test_restores_prior_launcher_and_image(self):
        result = self.run_rollback()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.launcher.read_text(encoding="utf-8"), "old launcher\n")
        self.assertEqual(self.helper.read_text(encoding="utf-8"), "old helper\n")
        self.assertTrue(self.manifest.exists())
        self.assertFalse(self.previous_launcher.exists())
        self.assertIn("image tag", self.log.read_text(encoding="utf-8"))

    def test_invalid_purge_root_stops_before_cleanup(self):
        data_parent = self.root / "data"
        data_parent.mkdir()
        target = self.root / "outside-project-root"
        target.mkdir()
        project_root = data_parent / "parrot-wine32"
        project_root.symlink_to(target, target_is_directory=True)
        result = self.run_rollback("--purge-data", input_text="PURGE DATA\n")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("invalid project data root", result.stderr)
        log = self.log.read_text(encoding="utf-8")
        self.assertNotIn("container exists", log)
        self.assertEqual(self.launcher.read_text(encoding="utf-8"), "new launcher\n")

    def test_rejects_tampered_launcher_manifest(self):
        self.launcher.write_text("modified outside installer\n", encoding="utf-8")
        result = self.run_rollback()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("do not match their ownership manifest", result.stderr)
        self.assertNotIn("container exists", self.log.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main(verbosity=2)
