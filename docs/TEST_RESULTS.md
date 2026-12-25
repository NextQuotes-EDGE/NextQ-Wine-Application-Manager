# Test results and known limitations

## Verified reference implementation

The live reference runtime was inspected on an amd64 Parrot OS Echo host using
rootless Podman. Its container is Debian GNU/Linux 13.8 (Trixie), with the
following Debian packages installed at `10.0~repack-6`:

- `wine` (`all`)
- `wine64` (`amd64`)
- `wine32` (`i386`)
- `libwine` (`amd64` and `i386`)

APT reported the packages from official Debian `trixie/main` indexes. The
container's source-file comments identify the Debian Snapshot timestamp
`20261218T000000Z`. The host's Parrot APT sources were not changed.

Prior runtime checks passed:

- Wine `cmd.exe` launched in both 32-bit and 64-bit prefixes.
- `dpkg --audit` and `apt-get check` completed cleanly in the runtime.
- The 32-bit and 64-bit Wine Wayland drivers were present.
- 32-bit Notepad ran through the Wayland launcher.
- 64-bit Notepad displayed on the X11/XWayland path; its command returned a
  nonzero status after the test window closed.
- X11 needed host IPC for MIT-SHM in this desktop session; the Wayland path
  did not use host IPC.

Wine emitted non-fatal Vulkan, Bluetooth-driver, and display-setting
diagnostics during GUI tests. These did not prevent the tested windows from
appearing.

## Export-specific checks

The exported scripts pass `bash -n` and launcher/help checks; `compose.yaml`
passes Compose configuration and YAML parsing. The Wine verification script
creates throwaway prefixes and runs `cmd.exe` separately for both
architectures. The existing running `wine32-debian13` container was inspected
read-only and was not modified or removed while preparing this export.

The exported Containerfile built successfully as
`localhost/parrot-wine32:10.0-repack-6`. APT accepted the Debian Snapshot
signatures, package versions matched `10.0~repack-6`, and `apt-get check` plus
`dpkg --audit` passed. The exported verification script passed for fresh
32-bit and 64-bit prefixes; `wine cmd.exe /c ver` reported Windows 10.0.19043
for each. GUI display output was previously verified on the live reference
runtime; the GUI test was not rerun against the newly built release image.

## Known limitations

- The reproducible build is amd64-hosted; the Windows i386 architecture is
  enabled inside the container. This is not a multi-platform image.
- Network access is disabled for application runners.
- X11 compatibility requires host IPC for MIT-SHM on the verified desktop.
- The release contains no Windows test binaries, Wine prefixes, app state, or
  container filesystem. The GUI test uses Wine's built-in Notepad.
- A Windows GUI application's exit status may be nonzero even after its window
  was visible; the launcher does not suppress that status.

## v1.1.0 staging checks (local work in progress)

The following checks ran against the separate rootless staging image and its
verified candidate. The candidate was promoted to
`localhost/parrot-wine32:1.1.0` only after passing Wine verification; the
original `:10.0-repack-6` image tag and existing `wine32-debian13` container
were not replaced or modified.

- Exact package checks passed: `wine`, `wine64:amd64`, `wine32:i386`,
  `libwine:amd64`, and `libwine:i386` were all `10.0~repack-6`.
- `dpkg --audit` passed. Fresh win32 and win64 prefixes both ran
  `cmd.exe /c ver` and reported Windows 10.0.19043.
- Prefix initialization now waits for Wine's server to flush registry state;
  disposable win32/win64 setup produced non-empty registry files and private
  mode-0700 directories.
- The controlled exchange mount test passed: host-to-Wine was read-only,
  Wine-to-host accepted writes, and no home/runtime directory was mounted.
- Forty-four automated unit/regression tests passed across installer, launcher,
  exchange, backup/restore, rollback, archive safety, and workflow policy. They
  cover clean installation/upgrade, confirmation and restore recovery, tamper
  refusal, archive traversal/checksums/architecture/version validation,
  display-route selection, exchange opt-out, link/special-file rejection,
  lock contention, purge safety, pinned actions, and argument boundaries.
- Shell syntax, Python compilation, ShellCheck 0.10.0, GitHub workflow YAML
  parsing, and Compose configuration passed. ShellCheck suppresses only
  informational SC1091 for the install-time helper fallback; helper scripts are
  also checked directly.
- A real rootless Podman backup/restore integration passed using disposable
  fixture prefixes and the verified image. Exact Wine package checks, SHA-256
  validation, explicit replacement confirmation, a recovery backup, restored
  win32/win64 fixture data, and journal cleanup passed. Existing
  `wine32-debian13` remained running with its original ID. This did not restore
  or modify any persistent user prefix.
- `./scripts/verify-wine.sh` passed against `localhost/parrot-wine32:1.1.0`:
  all five packages were exact, `dpkg --audit` was clean, and actual win32 and
  win64 temporary Wine prefixes ran `cmd.exe` and reported Windows 10.0.19043.
- Candidate image activation passed after verification; the original
  `localhost/parrot-wine32:10.0-repack-6` image and running
  `wine32-debian13` container retained their original IDs.

The GitHub Actions workflows are added and their YAML/action-SHA policies were
validated locally, but they have not run on GitHub. Release-evidence generation
is manual and does not create a GitHub release.

### Clipboard and drag-and-drop evidence

These are not yet verified end-to-end. Wine 10 source inspection indicates
that the native Wayland driver lacks clipboard/data-device and drag-and-drop
support, while the X11 driver implements clipboard selections and Xdnd. The
launcher exposes an explicit `--clipboard` X11/XWayland path with a
display-scoped temporary Xauthority file; the active desktop clipboard was
not read or modified.

An isolated Xvfb Notepad probe confirmed that the selected Xauthority
credential can authenticate Wine to Xvfb and that Notepad's window appears.
The attempted XTest keyboard automation did not paste/save/close reliably,
so no text or Unicode clipboard result is claimed for either Wine
architecture. Native file-manager drag-and-drop was also not tested. These
remain pending for real desktop verification; exchange-folder transfer is
separate and is not represented as drag-and-drop. Rootless exchange
integration passed in both directions using the intended read-only input and
read/write output mounts.
