#!/usr/bin/env bash
set -euo pipefail

image="localhost/parrot-wine32:10.0-repack-6"
data_root="${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32"
host_uid="$(id -u)"

if [[ "$host_uid" == 0 ]]; then
    printf 'Run this script as an unprivileged user with rootless Podman.\n' >&2
    exit 1
fi

if [[ "$(podman info --format '{{.Host.Security.Rootless}}')" != true ]]; then
    printf 'Refusing to create prefixes unless Podman is rootless.\n' >&2
    exit 1
fi

if ! podman image exists "$image"; then
    printf 'Image is missing; run scripts/build-image.sh first.\n' >&2
    exit 1
fi

mkdir -p -- "$data_root"
data_root="$(realpath -e -- "$data_root")"
chmod 700 -- "$data_root"
apps_path="$data_root/apps"
if [[ -L "$apps_path" ]]; then
    printf 'Refusing a symlinked apps directory: %s\n' "$apps_path" >&2
    exit 1
fi
if [[ ! -e "$apps_path" ]]; then
    mkdir -m 700 -- "$apps_path"
elif [[ ! -d "$apps_path" ]]; then
    printf 'Apps path exists and is not a directory: %s\n' "$apps_path" >&2
    exit 1
fi

for spec in "win32:prefix32" "win64:prefix64"; do
    arch="${spec%%:*}"
    prefix="${spec#*:}"
    prefix_path="$data_root/$prefix"

    if [[ -L "$prefix_path" ]]; then
        printf 'Refusing a symlinked prefix path: %s\n' "$prefix_path" >&2
        exit 1
    fi
    if [[ -e "$prefix_path" && ! -d "$prefix_path" ]]; then
        printf 'Prefix path exists and is not a directory: %s\n' "$prefix_path" >&2
        exit 1
    fi
    if [[ ! -e "$prefix_path" ]]; then
        mkdir -m 700 -- "$prefix_path"
    fi
    if [[ "$(realpath -e -- "$prefix_path")" != "$prefix_path" ]]; then
        printf 'Refusing a redirected prefix path: %s\n' "$prefix_path" >&2
        exit 1
    fi
    if [[ -f "$prefix_path/system.reg" ]]; then
        printf 'Preserving existing %s prefix.\n' "$arch"
        continue
    fi
    if [[ -n "$(find "$prefix_path" -mindepth 1 -maxdepth 1 -print -quit)" ]]; then
        printf 'Prefix is incomplete and non-empty; refusing to overwrite: %s\n' "$prefix_path" >&2
        exit 1
    fi

    printf 'Initializing %s prefix.\n' "$arch"
    podman run --rm --pull=never \
        --label io.parrot-wine32.managed=true \
        --userns=keep-id \
        --network=none \
        --cap-drop=all \
        --security-opt=no-new-privileges \
        --mount "type=bind,src=$prefix_path,dst=/wine/prefix,rw" \
        --env "WINEARCH=$arch" \
        --env WINEPREFIX=/wine/prefix \
        --env HOME=/home/wineuser \
        --entrypoint /bin/sh \
        "$image" -ec 'wineboot -u'

    if [[ ! -f "$prefix_path/system.reg" ]]; then
        printf 'Wine did not create the expected prefix registry: %s\n' "$prefix_path/system.reg" >&2
        exit 1
    fi
done

printf 'Prefixes ready under %s\n' "$data_root"
