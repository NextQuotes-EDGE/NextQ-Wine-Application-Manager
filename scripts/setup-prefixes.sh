#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
source "$script_dir/lib/runtime.sh"
source "$script_dir/lib/exchange.sh"
image="${PARROT_WINE32_IMAGE:-localhost/parrot-wine32:1.1.0}"
data_root="${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32"
parrot_wine32_require_rootless
parrot_wine32_load_runtime_args
parrot_wine32_verify_image "$image"

parrot_wine32_lock_data_root "$data_root" "$(id -u)" "$(id -g)" create data_root
parrot_wine32_recover_prefix_restore "$data_root" "$(id -u)"
parrot_wine32_prepare_exchange "$data_root/exchange"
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
if [[ "$(realpath -e -- "$apps_path")" != "$apps_path" \
    || "$(stat -c '%u' -- "$apps_path")" != "$(id -u)" ]]; then
    printf 'Apps directory is redirected or not owned by the current user: %s\n' "$apps_path" >&2
    exit 1
fi
chmod 700 -- "$apps_path"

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
    if [[ "$(realpath -e -- "$prefix_path")" != "$prefix_path" \
        || "$(stat -c '%u' -- "$prefix_path")" != "$(id -u)" ]]; then
        printf 'Prefix path is redirected or not owned by the current user: %s\n' "$prefix_path" >&2
        exit 1
    fi
    chmod 700 -- "$prefix_path"
    if [[ -f "$prefix_path/system.reg" ]]; then
        parrot_wine32_require_prefix_arch "$prefix_path/system.reg" "$arch"
        printf 'Preserving existing %s prefix.\n' "$arch"
        continue
    fi
    if [[ -n "$(find "$prefix_path" -mindepth 1 -maxdepth 1 -print -quit)" ]]; then
        printf 'Prefix is incomplete and non-empty; refusing to overwrite: %s\n' "$prefix_path" >&2
        exit 1
    fi

    printf 'Initializing %s prefix.\n' "$arch"
    podman run --rm --pull=never "${PARROT_WINE32_RUNTIME_ARGS[@]}" \
        --mount "type=bind,src=$prefix_path,dst=/wine/prefix,rw" \
        --env "WINEARCH=$arch" \
        --env WINEPREFIX=/wine/prefix \
        --env HOME=/home/wineuser \
        --env XDG_RUNTIME_DIR=/tmp/parrot-wine32-runtime \
        --env XDG_CACHE_HOME=/tmp/parrot-wine32-cache \
        --entrypoint /bin/sh \
        "$image" -ec 'mkdir -m 700 -p "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME"; wineboot -u && wineserver -w'

    if [[ ! -f "$prefix_path/system.reg" ]]; then
        printf 'Wine did not create the expected prefix registry: %s\n' "$prefix_path/system.reg" >&2
        exit 1
    fi
    parrot_wine32_require_prefix_arch "$prefix_path/system.reg" "$arch"
done

printf 'Prefixes ready under %s\n' "$data_root"
