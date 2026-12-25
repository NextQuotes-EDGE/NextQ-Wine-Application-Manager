#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
source "$script_dir/lib/runtime.sh"
source "$script_dir/lib/exchange.sh"

if (($# != 1)); then
    printf 'Usage: %s BACKUP.tar.gz\n' "${0##*/}" >&2
    exit 2
fi

archive="$1"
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
python3 "$script_dir/lib/prefix_archive.py" verify \
    --archive "$archive" \
    --wine-version "$wine_version"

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

prefix32="$data_root/prefix32"
prefix64="$data_root/prefix64"
has32=0
has64=0
if [[ -e "$prefix32" || -L "$prefix32" ]]; then has32=1; fi
if [[ -e "$prefix64" || -L "$prefix64" ]]; then has64=1; fi
if [[ "$has32" != "$has64" ]]; then
    printf 'Refusing restore over an incomplete one-prefix installation.\n' >&2
    exit 1
fi
replacing=0
if [[ "$has32" == 1 ]]; then
    replacing=1
    for spec in "win32:$prefix32" "win64:$prefix64"; do
        expected_arch="${spec%%:*}"
        prefix_path="${spec#*:}"
        if [[ -L "$prefix_path" || ! -d "$prefix_path" \
            || "$(realpath -e -- "$prefix_path")" != "$prefix_path" \
            || "$(stat -c '%u:%a' -- "$prefix_path")" != "$uid:700" ]]; then
            printf 'Refusing to replace an unsafe prefix: %s\n' "$prefix_path" >&2
            exit 1
        fi
        parrot_wine32_require_prefix_arch "$prefix_path/system.reg" "$expected_arch"
    done
    printf 'Existing win32 and win64 prefixes will be replaced. Type RESTORE PREFIXES to continue: ' >&2
    read -r confirmation
    if [[ "$confirmation" != 'RESTORE PREFIXES' ]]; then
        printf 'Prefix restore cancelled; existing prefixes were not changed.\n' >&2
        exit 1
    fi
fi

timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
recovery_archive="$backup_dir/recovery-before-restore-$timestamp.tar.gz"
if [[ "$replacing" == 1 ]]; then
    python3 "$script_dir/lib/prefix_archive.py" create \
        --root "$data_root" \
        --output "$recovery_archive" \
        --wine-version "$wine_version"
    printf 'Recovery backup created: %s\n' "$recovery_archive" >&2
fi

stage="$(mktemp -d "$data_root/.restore-XXXXXX")"
chmod 700 -- "$stage"
stage_name="${stage##*/}"
journal="$data_root/.prefix-restore-journal"
cleanup_restore() {
    local result=$?
    trap - EXIT INT TERM HUP
    if [[ -f "$journal" ]]; then
        if ! parrot_wine32_recover_prefix_restore "$data_root" "$uid"; then
            printf 'Automatic restore recovery failed; preserve journal and staging data at %s\n' \
                "$stage" >&2
            result=1
        fi
    elif [[ -d "$stage" && ! -L "$stage" \
        && "$(realpath -e -- "$stage")" == "$stage" \
        && "$(stat -c '%u:%a' -- "$stage")" == "$uid:700" ]]; then
        rm -rf -- "$stage"
    fi
    exit "$result"
}
trap cleanup_restore EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

new_prefixes="$stage/new"
mkdir -m 700 -- "$new_prefixes"
python3 "$script_dir/lib/prefix_archive.py" extract \
    --archive "$archive" \
    --destination "$new_prefixes" \
    --wine-version "$wine_version"

journal_temp="$(mktemp "$data_root/.restore-journal.XXXXXX")"
printf 'format=parrot-wine32-prefix-restore-v1\nstage=%s\nreplacing=%s\n' \
    "$stage_name" "$replacing" > "$journal_temp"
chmod 600 -- "$journal_temp"
mv -- "$journal_temp" "$journal"

if [[ "$replacing" == 1 ]]; then
    mv -- "$prefix32" "$stage/previous32"
    mv -- "$prefix64" "$stage/previous64"
fi
mv -- "$new_prefixes/prefix32" "$prefix32"
mv -- "$new_prefixes/prefix64" "$prefix64"
parrot_wine32_require_prefix_arch "$prefix32/system.reg" win32
parrot_wine32_require_prefix_arch "$prefix64/system.reg" win64

rm -f -- "$journal"
rm -rf -- "$stage"
trap - EXIT INT TERM HUP
printf 'Both Wine prefixes restored using Wine %s.\n' "$wine_version"
