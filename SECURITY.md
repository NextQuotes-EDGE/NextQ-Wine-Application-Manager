# Security policy

## Supported release

Security fixes are developed for the current supported `v1.1.x` release line.
This project is not a security boundary for arbitrary hostile Windows
software: rootless containers reduce exposure but do not replace host
hardening.

## Reporting a vulnerability

Do not report security issues in a public issue. Use GitHub's private
vulnerability reporting for `NextQuotes-EDGE/parrot-wine32`. Include the
affected commit or release, reproduction steps, expected impact, and any
mitigation. Do not include personal data, Wine prefixes, application binaries,
or clipboard content in a report unless the maintainer explicitly requests a
sanitized reproduction.

## Scope and limitations

- Application containers are rootless, network-disabled by default, read-only
  except for explicit runtime paths, the selected prefix, and the opt-in
  controlled exchange mounts.
- X11/XWayland mode exposes the selected X server and shares host IPC for the
  documented MIT-SHM compatibility requirement. Run only trusted applications
  through this mode.
- Wine-to-host exchange contents are untrusted. Review them before opening.
- The image identity labels establish project/version compatibility only; they
  are not cryptographic authenticity or supply-chain attestation.
- Clipboard and native drag-and-drop behavior have not yet passed end-to-end
  desktop verification.
