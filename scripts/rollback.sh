#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
image="localhost/parrot-wine32:10.0-repack-6"
data_root="${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32"
purge_data=0

if (($# > 1)) || { (($# == 1)) && [[ "$1" != --purge-data ]]; }; then
    printf 'Usage: %s [--purge-data]\n' "${0##*/}" >&2
    exit 2
fi
if (($# == 1)); then
    purge_data=1
fi

if [[ "$purge_data" == 1 ]]; then
    printf 'This will permanently remove only the project apps and Wine prefixes under:\n%s\n' "$data_root" >&2
    printf 'Type PURGE DATA to confirm: ' >&2
    read -r confirmation
    if [[ "$confirmation" != 'PURGE DATA' ]]; then
        printf 'Data purge cancelled.\n' >&2
        exit 1
    fi
fi

"$script_dir/cleanup.sh"

if podman image exists "$image"; then
    podman rmi "$image"
fi

if [[ "$purge_data" == 1 && -e "$data_root" ]]; then
    resolved_root="$(realpath -e -- "$data_root")"
    if [[ "$(basename -- "$resolved_root")" != parrot-wine32 ]]; then
        printf 'Refusing unexpected data directory: %s\n' "$resolved_root" >&2
        exit 1
    fi
    for name in apps prefix32 prefix64; do
        target="$resolved_root/$name"
        if [[ -L "$target" ]]; then
            printf 'Refusing to purge a symlinked data path: %s\n' "$target" >&2
            exit 1
        fi
        if [[ -e "$target" ]]; then
            if [[ "$(realpath -e -- "$target")" != "$target" ]]; then
                printf 'Refusing redirected data path: %s\n' "$target" >&2
                exit 1
            fi
            rm -rf -- "$target"
        fi
    done
    rmdir -- "$resolved_root" 2>/dev/null || true
fi

printf 'Project image rolled back. The original wine32-debian13 container and host APT were not touched.\n'
