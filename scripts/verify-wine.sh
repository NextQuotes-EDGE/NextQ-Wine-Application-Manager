#!/usr/bin/env bash
set -euo pipefail

image="localhost/parrot-wine32:10.0-repack-6"
host_uid="$(id -u)"

if [[ "$host_uid" == 0 ]]; then
    printf 'Run verification as an unprivileged user with rootless Podman.\n' >&2
    exit 1
fi
if [[ "$(podman info --format '{{.Host.Security.Rootless}}')" != true ]]; then
    printf 'Refusing to verify unless Podman is rootless.\n' >&2
    exit 1
fi
if ! podman image exists "$image"; then
    printf 'Image is missing; run scripts/build-image.sh first.\n' >&2
    exit 1
fi

podman run --rm --pull=never \
    --userns=keep-id \
    --user=0:0 \
    --env HOME=/root \
    --network=none \
    --cap-drop=all \
    --security-opt=no-new-privileges \
    --entrypoint /bin/sh \
    "$image" -ec '
        expected=10.0~repack-6
        for package in wine wine64:amd64 wine32:i386 libwine:amd64 libwine:i386; do
            actual=$(dpkg-query -W -f=\${Version} "$package")
            if [ "$actual" != "$expected" ]; then
                printf "Unexpected %s version: %s\n" "$package" "$actual" >&2
                exit 1
            fi
            printf "%s %s\n" "$package" "$actual"
        done
        dpkg --audit
        apt-get check
        test -f /usr/lib/i386-linux-gnu/wine/i386-windows/winewayland.drv
        test -f /usr/lib/x86_64-linux-gnu/wine/x86_64-windows/winewayland.drv
        wine --version
    '

temporary_root="$(mktemp -d "${TMPDIR:-/tmp}/parrot-wine32-verify.XXXXXX")"
trap 'rm -rf -- "$temporary_root"' EXIT
chmod 700 -- "$temporary_root"

for arch in win32 win64; do
    prefix="$temporary_root/$arch"
    mkdir -m 700 -- "$prefix"
    printf 'Testing %s prefix with Wine cmd.exe.\n' "$arch"
    podman run --rm --pull=never \
        --label io.parrot-wine32.managed=true \
        --userns=keep-id \
        --network=none \
        --cap-drop=all \
        --security-opt=no-new-privileges \
        --mount "type=bind,src=$prefix,dst=/wine/prefix,rw" \
        --env "WINEARCH=$arch" \
        --env WINEPREFIX=/wine/prefix \
        --env HOME=/home/wineuser \
        --entrypoint /bin/sh \
        "$image" -ec 'wineboot -u && wine cmd.exe /c ver'
done

printf 'Wine package, dependency, and 32/64-bit prefix checks passed.\n'
