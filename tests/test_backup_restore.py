import fcntl
import os
import pathlib
import subprocess
import tempfile
import unittest


PROJECT_ROOT = pathlib.Path(__file__).resolve().parents[1]
BACKUP = PROJECT_ROOT / "scripts" / "backup-prefixes.sh"
RESTORE = PROJECT_ROOT / "scripts" / "restore-prefixes.sh"
WINE_VERSION = "10.0~repack-6"


class BackupRestoreTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="parrot-wine32-recovery-tests-")
        self.root = pathlib.Path(self.temporary.name)
        self.home = self.root / "home"
        self.home.mkdir(mode=0o700)
        self.xdg_data = self.root / "data"
        self.xdg_data.mkdir(mode=0o700)
        self.data_root = self.xdg_data / "parrot-wine32"
        self.data_root.mkdir(mode=0o700)
        (self.data_root / ".parrot-wine32-owner").write_text(
            f"parrot-wine32\nversion=1.1.0\nuid={os.getuid()}\ngid={os.getgid()}\n",
            encoding="utf-8",
        )
        (self.data_root / ".parrot-wine32-owner").chmod(0o600)
        (self.data_root / ".lock").touch(mode=0o600)
        (self.data_root / ".lock").chmod(0o600)
        self.write_prefixes("original")

        fake_bin = self.root / "bin"
        fake_bin.mkdir()
        self.podman_log = self.root / "podman.log"
        fake_podman = fake_bin / "podman"
        fake_podman.write_text(
            f"""#!/usr/bin/env bash
set -euo pipefail
printf '%s\\n' "$*" >> {str(self.podman_log)!r}
case "$1 $2" in
    'info --format')
        if [[ "$3" == '{{{{.Host.Security.Rootless}}}}' ]]; then
            printf 'true\\n'
        else
            printf 'v2|cpu,memory,pids,io,\\n'
        fi
        ;;
    'image exists')
        exit 0
        ;;
    'image inspect')
        printf 'amd64|{os.getuid()}:{os.getgid()}|true|1.1.0|{WINE_VERSION}|amd64|{os.getuid()}|{os.getgid()}\\n'
        ;;
    'run --rm')
        exit 0
        ;;
    'ps --filter')
        if [[ "${{FAKE_ACTIVE:-0}}" == 1 ]]; then
            printf 'active-container\\n'
        fi
        ;;
    *)
        printf 'unexpected fake Podman invocation: %s\\n' "$*" >&2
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
                "XDG_DATA_HOME": str(self.xdg_data),
                "PATH": f"{fake_bin}{os.pathsep}{os.environ['PATH']}",
            }
        )

    def tearDown(self):
        self.temporary.cleanup()

    def write_prefixes(self, content):
        for name, arch in (("prefix32", "win32"), ("prefix64", "win64")):
            prefix = self.data_root / name
            prefix.mkdir(mode=0o700, exist_ok=True)
            registry = prefix / "system.reg"
            registry.write_text(
                f"WINE REGISTRY Version 2\n#arch={arch}\n", encoding="utf-8"
            )
            registry.chmod(0o664)
            data = prefix / "application-state"
            data.write_text(content, encoding="utf-8")
            data.chmod(0o664)

    def run_command(self, script, *args, input_text=None, extra_env=None):
        environment = self.environment.copy()
        if extra_env:
            environment.update(extra_env)
        return subprocess.run(
            [str(script), *map(str, args)],
            env=environment,
            input=input_text,
            capture_output=True,
            text=True,
            check=False,
            timeout=30,
        )

    def test_backup_and_restore_requires_confirmation_and_recovery_backup(self):
        backup = self.run_command(BACKUP)
        self.assertEqual(backup.returncode, 0, backup.stderr)
        archive_line = next(
            line for line in backup.stdout.splitlines() if line.startswith("Created private backup: ")
        )
        archive = pathlib.Path(archive_line.removeprefix("Created private backup: "))
        self.assertTrue(pathlib.Path(f"{archive}.sha256").is_file())

        self.write_prefixes("modified")
        refused = self.run_command(RESTORE, archive, input_text="no\n")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("cancelled", refused.stderr)
        self.assertEqual(
            (self.data_root / "prefix32" / "application-state").read_text(),
            "modified",
        )

        restored = self.run_command(RESTORE, archive, input_text="RESTORE PREFIXES\n")
        self.assertEqual(restored.returncode, 0, restored.stderr)
        for prefix in ("prefix32", "prefix64"):
            self.assertEqual(
                (self.data_root / prefix / "application-state").read_text(),
                "original",
            )
        recovery = list((self.data_root / "backups").glob("recovery-before-restore-*.tar.gz"))
        self.assertEqual(len(recovery), 1)
        self.assertTrue(pathlib.Path(f"{recovery[0]}.sha256").is_file())
        self.assertFalse((self.data_root / ".prefix-restore-journal").exists())

    def test_refuses_backup_while_managed_container_is_active(self):
        result = self.run_command(BACKUP, extra_env={"FAKE_ACTIVE": "1"})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("while a managed Wine container is running", result.stderr)
        self.assertFalse((self.data_root / "backups").exists())

    def test_refuses_backup_when_project_lock_is_held(self):
        lock = self.data_root / ".lock"
        with lock.open("a", encoding="utf-8") as handle:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
            result = self.run_command(BACKUP)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Another parrot-wine32 operation", result.stderr)
        self.assertFalse((self.data_root / "backups").exists())


if __name__ == "__main__":
    unittest.main(verbosity=2)
