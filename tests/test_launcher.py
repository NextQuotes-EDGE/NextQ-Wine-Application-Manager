#!/usr/bin/env python3
import fcntl
import os
import pathlib
import shutil
import socket
import stat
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
        self.data_root.chmod(0o700)
        self.apps.chmod(0o700)
        (self.data_root / ".parrot-wine32-owner").write_text(
            f"parrot-wine32\nversion=1.1.0\nuid={os.getuid()}\ngid={os.getgid()}\n",
            encoding="utf-8",
        )
        (self.data_root / ".parrot-wine32-owner").chmod(0o600)
        (self.data_root / ".lock").touch(mode=0o600)
        (self.data_root / ".lock").chmod(0o600)
        for prefix_name in ("prefix32", "prefix64"):
            prefix = self.data_root / prefix_name
            prefix.mkdir()
            prefix.chmod(0o700)
            architecture = "win32" if prefix_name == "prefix32" else "win64"
            (prefix / "system.reg").write_text(
                f"WINE REGISTRY Version 2\n#arch={architecture}\n",
                encoding="utf-8",
            )
        self.exchange = self.data_root / "exchange"
        for directory in (
            self.exchange,
            self.exchange / "host-to-wine",
            self.exchange / "wine-to-host",
        ):
            directory.mkdir(parents=True, exist_ok=True, mode=0o700)
            directory.chmod(0o700)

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
        case "${3:-}" in
            *Security.Rootless*)
                printf '%s\\n' "${MOCK_ROOTLESS:-true}"
                ;;
            *CgroupsVersion*)
                printf '%s\\n' "${MOCK_CGROUPS:-v2|cpu,memory,pids,}"
                ;;
            *)
                exit 89
                ;;
        esac
        ;;
    image)
        case "$2" in
            exists)
                test "${MOCK_IMAGE_PRESENT:-true}" = true
                ;;
            inspect)
                printf '%s|%s|%s|%s|%s|%s|%s|%s\\n' \\
                    "${MOCK_IMAGE_ARCH:-amd64}" \\
                    "${MOCK_IMAGE_USER:-}" \\
                    "${MOCK_MANAGED:-true}" \\
                    "${MOCK_VERSION:-1.1.0}" \\
                    "${MOCK_WINE_VERSION:-10.0~repack-6}" \\
                    "${MOCK_PROJECT_ARCH:-amd64}" \\
                    "${MOCK_UID:-$(id -u)}" \\
                    "${MOCK_GID:-$(id -g)}"
                ;;
            *)
                exit 90
                ;;
        esac
        ;;
    run)
        printf '%s\\0' "$@" > "$PODMAN_ARGS_FILE"
        for argument do
            case "$argument" in
                *dst=/tmp/xauthority,ro)
                    source=${argument#*src=}
                    source=${source%%,*}
                    cp -- "$source" "$XAUTH_CAPTURE_FILE"
                    ;;
            esac
        done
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
                "XAUTH_CAPTURE_FILE": str(self.root / "xauth-capture"),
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
        self.assertIn("--read-only", args)
        self.assertIn("--read-only-tmpfs", args)
        self.assertIn("4g", args)
        self.assertIn("2", args)
        self.assertIn("512", args)
        self.assertIn("nofile=4096:4096", args)
        self.assertIn("type=bind,src=", "\n".join(args))
        self.assertIn("XDG_RUNTIME_DIR=/tmp/parrot-wine32-runtime", args)
        self.assertIn("XDG_CACHE_HOME=/tmp/parrot-wine32-cache", args)
        self.assertTrue(any("wineserver -w" in argument for argument in args))
        self.assertIn(
            f"type=bind,src={self.exchange}/host-to-wine,dst=/wine/exchange/host-to-wine,ro",
            args,
        )
        self.assertIn(
            f"type=bind,src={self.exchange}/wine-to-host,dst=/wine/exchange/wine-to-host,rw",
            args,
        )
        self.assertNotIn("TMPDIR=/tmp", args)
        self.assertEqual(args[-5:], [
            "sh",
            "/wine/apps/demo app.exe",
            "--title",
            "two words",
            "; touch should-not-run",
        ])
        self.assertIn("WINEARCH=win32", args)

    def test_no_exchange_disables_both_exchange_mounts(self):
        result = self.run_launcher("--no-exchange", "demo app.exe")
        self.assertEqual(result.returncode, 0, result.stderr)
        args = self.recorded_podman_args()
        self.assertFalse(any("/wine/exchange/" in argument for argument in args))

    def test_clipboard_option_selects_x11_backend(self):
        x11_directory = pathlib.Path("/tmp/.X11-unix")
        sockets = sorted(
            path for path in x11_directory.glob("X*")
            if path.name[1:].isdigit() and stat.S_ISSOCK(path.stat().st_mode)
        ) if x11_directory.is_dir() else []
        if not sockets:
            self.skipTest("no local X11/XWayland socket is available")
        if not shutil.which("xauth"):
            self.skipTest("xauth is not installed")
        display_number = sockets[0].name[1:]
        authority = self.root / "xauthority"
        subprocess.run(
            [
                "xauth",
                "-f",
                str(authority),
                "add",
                f":{display_number}",
                ".",
                "0123456789abcdef0123456789abcdef",
            ],
            check=True,
            capture_output=True,
            text=True,
        )
        result = self.run_launcher(
            "--clipboard",
            "demo app.exe",
            DISPLAY=f":{display_number}",
            XAUTHORITY=str(authority),
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        args = self.recorded_podman_args()
        self.assertIn("--ipc=host", args)
        self.assertIn(f"type=bind,src={sockets[0]},dst={sockets[0]},ro", args)
        self.assertIn("XAUTHORITY=/tmp/xauthority", args)
        auth_mount = next(argument for argument in args if "dst=/tmp/xauthority" in argument)
        self.assertIn("parrot-wine32-xauth.", auth_mount)
        auth_source = auth_mount.split("src=", 1)[1].split(",", 1)[0]
        self.assertFalse(pathlib.Path(auth_source).exists())
        auth_listing = subprocess.check_output(
            ["xauth", "-f", str(self.root / "xauth-capture"), "nlist"],
            text=True,
        )
        self.assertTrue(auth_listing)
        self.assertEqual(auth_listing.split()[0], "ffff")
        self.assertFalse(any("wayland" in argument.lower() for argument in args))

    def test_rejects_symlink_in_exchange(self):
        link = self.exchange / "host-to-wine" / "outside-link"
        link.symlink_to(self.outside_app)
        result = self.run_launcher("demo app.exe")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("symlink", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_hardlinked_exchange_file(self):
        hardlink = self.exchange / "wine-to-host" / "outside-link"
        os.link(self.outside_app, hardlink)
        result = self.run_launcher("demo app.exe")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("hard link", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_special_file_in_exchange(self):
        fifo = self.exchange / "wine-to-host" / "unexpected-fifo"
        os.mkfifo(fifo)
        result = self.run_launcher("demo app.exe")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("special file", result.stderr)
        self.assertFalse(self.args_file.exists())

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

    def test_rejects_unmanaged_image_identity(self):
        result = self.run_launcher("demo app.exe", MOCK_MANAGED="false")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Image identity does not match", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_missing_cgroup_controller(self):
        result = self.run_launcher(
            "demo app.exe",
            MOCK_CGROUPS="v2|cpu,pids,",
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Required cgroup controller is unavailable: memory", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_invalid_resource_override(self):
        result = self.run_launcher("demo app.exe", PARROT_WINE32_PIDS="many")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("PARROT_WINE32_PIDS", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_octal_looking_resource_override(self):
        result = self.run_launcher("demo app.exe", PARROT_WINE32_PIDS="00020")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("PARROT_WINE32_PIDS", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_applies_valid_resource_overrides(self):
        result = self.run_launcher(
            "demo app.exe",
            PARROT_WINE32_MEMORY="2g",
            PARROT_WINE32_CPUS="1",
            PARROT_WINE32_PIDS="256",
            PARROT_WINE32_NOFILE="2048",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        args = self.recorded_podman_args()
        self.assertIn("2g", args)
        self.assertIn("1", args)
        self.assertIn("256", args)
        self.assertIn("nofile=2048:2048", args)

    def test_rejects_missing_prefix(self):
        (self.data_root / "prefix64" / "system.reg").unlink()
        result = self.run_launcher("demo app.exe")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("prefix is missing", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_prefix_architecture_mismatch(self):
        (self.data_root / "prefix64" / "system.reg").write_text(
            "WINE REGISTRY Version 2\n#arch=win32\n",
            encoding="utf-8",
        )
        result = self.run_launcher("demo app.exe")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("architecture mismatch", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_project_marker_mismatch(self):
        (self.data_root / ".parrot-wine32-owner").write_text(
            "parrot-wine32\nversion=wrong\n",
            encoding="utf-8",
        )
        result = self.run_launcher("demo app.exe")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("ownership marker does not match", result.stderr)
        self.assertFalse(self.args_file.exists())

    def test_rejects_concurrent_project_operation(self):
        with (self.data_root / ".lock").open("a", encoding="utf-8") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            result = self.run_launcher("demo app.exe")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Another parrot-wine32 operation", result.stderr)
        self.assertFalse(self.args_file.exists())


if __name__ == "__main__":
    unittest.main(verbosity=2)
