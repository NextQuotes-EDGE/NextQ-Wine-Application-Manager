#!/usr/bin/env python3
import os
import pathlib
import socket
import subprocess
import tempfile
import unittest


PROJECT_ROOT = pathlib.Path(__file__).resolve().parents[1]
LAUNCHER = PROJECT_ROOT / "bin" / "parrot-wine32"


class LauncherBaselineTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="parrot-wine32-tests-")
        self.root = pathlib.Path(self.temporary.name)
        self.home = self.root / "home"
        self.home.mkdir()
        self.data_root = self.root / "data" / "parrot-wine32"
        self.apps = self.data_root / "apps"
        self.apps.mkdir(parents=True)
        for prefix_name in ("prefix32", "prefix64"):
            prefix = self.data_root / prefix_name
            prefix.mkdir()
            (prefix / "system.reg").write_text("test prefix\n", encoding="utf-8")

        self.app = self.apps / "demo app.exe"
        self.app.write_bytes(b"fixture")
        self.outside_app = self.root / "outside.exe"
        self.outside_app.write_bytes(b"fixture")
        self.args_file = self.root / "podman-args.bin"
        self.fake_bin = self.root / "fake-bin"
        self.fake_bin.mkdir()
        podman = self.fake_bin / "podman"
        podman.write_text(
            """#!/bin/sh
set -eu
case "$1" in
    info)
        printf '%s\\n' "${MOCK_ROOTLESS:-true}"
        ;;
    image)
        case "$2" in
            exists)
                test "${MOCK_IMAGE_PRESENT:-true}" = true
                ;;
            inspect)
                printf '%s\\n' "${MOCK_IMAGE_USER:-}"
                ;;
            *)
                exit 90
                ;;
        esac
        ;;
    run)
        printf '%s\\0' "$@" > "$PODMAN_ARGS_FILE"
        exit "${MOCK_RUN_STATUS:-0}"
        ;;
    *)
        exit 91
        ;;
esac
""",
            encoding="utf-8",
        )
        podman.chmod(0o755)

        runtime = self.root / "runtime"
        runtime.mkdir()
        self.socket_path = runtime / "wayland-test"
        self.socket = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.socket.bind(str(self.socket_path))
        self.addCleanup(self.socket.close)

        self.environment = os.environ.copy()
        self.environment.update(
            {
                "HOME": str(self.home),
                "XDG_DATA_HOME": str(self.root / "data"),
                "XDG_SESSION_TYPE": "wayland",
                "XDG_RUNTIME_DIR": str(runtime),
                "WAYLAND_DISPLAY": "wayland-test",
                "PATH": f"{self.fake_bin}{os.pathsep}{os.environ['PATH']}",
                "PODMAN_ARGS_FILE": str(self.args_file),
                "MOCK_IMAGE_USER": f"{os.getuid()}:{os.getgid()}",
            }
        )

    def tearDown(self):
        self.temporary.cleanup()

    def run_launcher(self, *args, **overrides):
        environment = self.environment | overrides
        return subprocess.run(
            [str(LAUNCHER), *args],
            env=environment,
            capture_output=True,
            text=True,
            check=False,
        )

    def recorded_podman_args(self):
        return self.args_file.read_bytes().rstrip(b"\0").decode().split("\0")

    def test_help_does_not_require_podman(self):
        result = subprocess.run(
            [str(LAUNCHER), "--help"],
            env={"PATH": "/usr/bin:/bin", "HOME": str(self.home)},
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0)
        self.assertIn("Usage:", result.stderr)

    def test_runs_controlled_app_with_argument_boundaries(self):
        result = self.run_launcher(
            "--32",
            "demo app.exe",
            "--title",
            "two words",
            "; touch should-not-run",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        args = self.recorded_podman_args()
        self.assertIn("--network=none", args)
        self.assertIn("--cap-drop=all", args)
        self.assertIn("--mount", args)
        self.assertEqual(args[-5:], [
            "sh",
            "/wine/apps/demo app.exe",
            "--title",
            "two words",
            "; touch should-not-run",
        ])
        self.assertIn("WINEARCH=win32", args)

    def test_rejects_application_outside_apps_directory(self):
        result = self.run_launcher(str(self.outside_app))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("outside the controlled apps directory", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_symlink_redirect_outside_apps_directory(self):
        link = self.apps / "outside-link.exe"
        link.symlink_to(self.outside_app)
        result = self.run_launcher(link.name)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("outside the controlled apps directory", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_non_rootless_podman(self):
        result = self.run_launcher("demo app.exe", MOCK_ROOTLESS="false")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Refusing to run outside rootless Podman", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_missing_prefix(self):
        (self.data_root / "prefix64" / "system.reg").unlink()
        result = self.run_launcher("demo app.exe")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("prefix is missing", result.stderr)
        self.assertFalse(self.args_file.exists())


if __name__ == "__main__":
    unittest.main(verbosity=2)
