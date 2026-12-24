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
