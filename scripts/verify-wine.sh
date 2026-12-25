#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
source "$script_dir/lib/runtime.sh"
image="${PARROT_WINE32_IMAGE:-localhost/parrot-wine32:1.1.0}"

parrot_wine32_require_rootless
parrot_wine32_load_runtime_args
parrot_wine32_verify_image "$image"

podman run --rm --pull=never "${PARROT_WINE32_RUNTIME_ARGS[@]}" \
    --user=0:0 --env HOME=/root \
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
    podman run --rm --pull=never "${PARROT_WINE32_RUNTIME_ARGS[@]}" \
        --mount "type=bind,src=$prefix,dst=/wine/prefix,rw" \
        --env "WINEARCH=$arch" \
        --env WINEPREFIX=/wine/prefix \
        --env HOME=/home/wineuser \
        --env XDG_RUNTIME_DIR=/tmp/parrot-wine32-runtime \
        --env XDG_CACHE_HOME=/tmp/parrot-wine32-cache \
        --entrypoint /bin/sh \
        "$image" -ec 'mkdir -m 700 -p "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME"; wineboot -u && wine cmd.exe /c ver && wineserver -w && test -s "$WINEPREFIX/system.reg" && test "$(sed -n "s/^#arch=//p" "$WINEPREFIX/system.reg" | sed -n "1p")" = "$WINEARCH"'
done

printf 'Wine package, dependency, and 32/64-bit prefix checks passed.\n'
