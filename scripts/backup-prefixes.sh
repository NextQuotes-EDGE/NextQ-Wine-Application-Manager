#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
source "$script_dir/lib/runtime.sh"
source "$script_dir/lib/exchange.sh"

if (($# > 0)); then
    printf 'Usage: %s\n' "${0##*/}" >&2
    exit 2
fi

image="${PARROT_WINE32_IMAGE:-localhost/parrot-wine32:1.1.0}"
wine_version=10.0~repack-6
uid="$(id -u)"
gid="$(id -g)"
data_root="${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32"

parrot_wine32_require_rootless
parrot_wine32_load_runtime_args
parrot_wine32_verify_image "$image"
parrot_wine32_verify_wine_packages "$image" "$wine_version"
parrot_wine32_lock_data_root "$data_root" "$uid" "$gid" validate data_root
parrot_wine32_recover_prefix_restore "$data_root" "$uid"
parrot_wine32_require_no_active_containers

backup_dir="$data_root/backups"
if [[ -L "$backup_dir" || ( -e "$backup_dir" && ! -d "$backup_dir" ) ]]; then
    printf 'Refusing an invalid backup directory: %s\n' "$backup_dir" >&2
    exit 1
fi
if [[ ! -e "$backup_dir" ]]; then
    mkdir -m 700 -- "$backup_dir"
fi
if [[ "$(realpath -e -- "$backup_dir")" != "$backup_dir" \
    || "$(stat -c '%u:%a' -- "$backup_dir")" != "$uid:700" ]]; then
    printf 'Backup directory must be canonical, user-owned, and mode 0700: %s\n' \
        "$backup_dir" >&2
    exit 1
fi

timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
archive="$backup_dir/parrot-wine32-prefixes-$timestamp.tar.gz"
python3 "$script_dir/lib/prefix_archive.py" create \
    --root "$data_root" \
    --output "$archive" \
    --wine-version "$wine_version"
printf 'SHA-256: '
cat -- "$archive.sha256"
