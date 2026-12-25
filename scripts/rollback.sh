#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
source "$script_dir/lib/exchange.sh"
image="localhost/parrot-wine32:1.1.0"
previous_image="localhost/parrot-wine32:1.1.0-previous"
data_root="${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32"
launcher_dir="$HOME/.local/bin"
helper_dir="$HOME/.local/lib/parrot-wine32"
launcher="$launcher_dir/parrot-wine32"
exchange_helper="$helper_dir/exchange.sh"
install_manifest="$helper_dir/.installed-manifest"
previous_launcher="$helper_dir/previous-launcher"
previous_helper="$helper_dir/previous-exchange.sh"
previous_manifest="$helper_dir/previous-manifest"
purge_data=0
uid="$(id -u)"
gid="$(id -g)"

if [[ "$uid" == 0 ]] \
    || [[ "$(podman info --format '{{.Host.Security.Rootless}}')" != true ]]; then
    printf 'Run rollback as an unprivileged user with rootless Podman.\n' >&2
    exit 1
fi

if (($# > 1)) || { (($# == 1)) && [[ "$1" != --purge-data ]]; }; then
    printf 'Usage: %s [--purge-data]\n' "${0##*/}" >&2
    exit 2
fi
if (($# == 1)); then
    purge_data=1
    printf 'This will permanently remove apps, prefixes, exchange files, and backups under:\n%s\n' "$data_root" >&2
    printf 'Type PURGE DATA to confirm: ' >&2
    read -r confirmation
    if [[ "$confirmation" != 'PURGE DATA' ]]; then
        printf 'Data purge cancelled.\n' >&2
        exit 1
    fi
fi

verify_image_identity() {
    local candidate="$1"
    local identity managed version wine_version arch image_uid image_gid

    identity="$(podman image inspect --format \
        '{{index .Config.Labels "io.parrot-wine32.managed"}}|{{index .Config.Labels "io.parrot-wine32.version"}}|{{index .Config.Labels "io.parrot-wine32.wine-version"}}|{{index .Config.Labels "io.parrot-wine32.arch"}}|{{index .Config.Labels "io.parrot-wine32.uid"}}|{{index .Config.Labels "io.parrot-wine32.gid"}}' \
        "$candidate")"
    IFS='|' read -r managed version wine_version arch image_uid image_gid <<<"$identity"
    if [[ "$managed" != true || "$version" != 1.1.0 \
        || "$wine_version" != 10.0~repack-6 || "$arch" != amd64 \
        || "$image_uid" != "$uid" || "$image_gid" != "$gid" ]]; then
        printf 'Refusing to modify an image without matching parrot-wine32 identity: %s\n' \
            "$candidate" >&2
        return 1
    fi
}

for candidate in "$image" "$previous_image"; do
    if podman image exists "$candidate"; then
        verify_image_identity "$candidate"
    fi
done

rollback_installation=0
if [[ -e "$install_manifest" || -e "$launcher" || -e "$exchange_helper" ]]; then
    for path in "$launcher_dir" "$helper_dir" "$launcher" "$exchange_helper" \
        "$install_manifest" "$previous_launcher" "$previous_helper" "$previous_manifest"; do
        if [[ -L "$path" ]]; then
            printf 'Refusing a symlinked installation path: %s\n' "$path" >&2
            exit 1
        fi
    done
    if [[ ! -d "$launcher_dir" || ! -d "$helper_dir" \
        || "$(realpath -e -- "$launcher_dir")" != "$launcher_dir" \
        || "$(realpath -e -- "$helper_dir")" != "$helper_dir" ]]; then
        printf 'Refusing redirected launcher/helper directories.\n' >&2
        exit 1
    fi
    if [[ ! -f "$install_manifest" || ! -f "$launcher" || ! -f "$exchange_helper" \
        || "$(stat -c '%u:%a' -- "$install_manifest")" != "$uid:600" \
        || "$(stat -c '%u' -- "$launcher")" != "$uid" \
        || "$(stat -c '%u' -- "$exchange_helper")" != "$uid" ]]; then
        printf 'Refusing rollback of launcher files without a valid ownership manifest.\n' >&2
        exit 1
    fi
    current_launcher_hash="$(sed -n 's/^launcher=//p' "$install_manifest")"
    current_helper_hash="$(sed -n 's/^helper=//p' "$install_manifest")"
    if [[ "$(sed -n 's/^version=//p' "$install_manifest")" != 1.1.0 \
        || "$(sha256sum "$launcher" | cut -d ' ' -f1)" != "$current_launcher_hash" \
        || "$(sha256sum "$exchange_helper" | cut -d ' ' -f1)" != "$current_helper_hash" ]]; then
        printf 'Installed launcher/helper do not match their ownership manifest.\n' >&2
        exit 1
    fi
    if [[ -e "$previous_manifest" ]]; then
        if [[ ! -f "$previous_manifest" || ! -f "$previous_launcher" || ! -f "$previous_helper" \
            || "$(stat -c '%u:%a' -- "$previous_manifest")" != "$uid:600" \
            || "$(stat -c '%u' -- "$previous_launcher")" != "$uid" \
            || "$(stat -c '%u' -- "$previous_helper")" != "$uid" \
            || "$(sed -n 's/^version=//p' "$previous_manifest")" != 1.1.0 \
            || "$(sha256sum "$previous_launcher" | cut -d ' ' -f1)" != \
                "$(sed -n 's/^launcher=//p' "$previous_manifest")" \
            || "$(sha256sum "$previous_helper" | cut -d ' ' -f1)" != \
                "$(sed -n 's/^helper=//p' "$previous_manifest")" ]]; then
            printf 'Previous launcher backup does not match its ownership manifest.\n' >&2
            exit 1
        fi
    elif [[ -e "$previous_launcher" || -e "$previous_helper" ]]; then
        printf 'Previous launcher backup is incomplete; refusing rollback.\n' >&2
        exit 1
    fi
    rollback_installation=1
fi

purge_root=
if [[ "$purge_data" == 1 && ( -e "$data_root" || -L "$data_root" ) ]]; then
    if [[ -L "$data_root" || ! -d "$data_root" ]]; then
        printf 'Refusing an invalid project data root: %s\n' "$data_root" >&2
        exit 1
    fi
    parent="$(realpath -e -- "$(dirname -- "$data_root")")"
    expected_root="$parent/${data_root##*/}"
    purge_root="$(realpath -e -- "$data_root")"
    if [[ "$purge_root" != "$expected_root" || "$(stat -c '%u' -- "$purge_root")" != "$uid" ]]; then
        printf 'Refusing a redirected or foreign-owned project data root: %s\n' "$purge_root" >&2
        exit 1
    fi
    marker="$purge_root/.parrot-wine32-owner"
    lock="$purge_root/.lock"
    expected_marker="$(printf 'parrot-wine32\nversion=1.1.0\nuid=%s\ngid=%s' "$uid" "$gid")"
    if [[ -L "$marker" || ! -f "$marker" || "$(stat -c '%u:%a' -- "$marker")" != "$uid:600" \
        || "$(cat -- "$marker")" != "$expected_marker" ]]; then
        printf 'Refusing purge without a valid project ownership marker: %s\n' "$purge_root" >&2
        exit 1
    fi
    if [[ -L "$lock" || ! -f "$lock" || "$(stat -c '%u:%a' -- "$lock")" != "$uid:600" ]]; then
        printf 'Refusing purge without a safe project lock file: %s\n' "$purge_root" >&2
        exit 1
    fi
    exec {project_lock_fd}>>"$lock"
    if ! flock -n "$project_lock_fd"; then
        printf 'Refusing to purge while a parrot-wine32 operation is active.\n' >&2
        exit 1
    fi
    parrot_wine32_recover_prefix_restore "$purge_root" "$uid"
    for name in apps prefix32 prefix64 exchange backups; do
        target="$purge_root/$name"
        if [[ -L "$target" || ( -e "$target" && ! -d "$target" ) ]]; then
            printf 'Refusing an invalid purge target: %s\n' "$target" >&2
            exit 1
        fi
        if [[ -e "$target" && ( "$(realpath -e -- "$target")" != "$target" \
            || "$(stat -c '%u' -- "$target")" != "$uid" ) ]]; then
            printf 'Refusing a redirected or foreign-owned purge target: %s\n' "$target" >&2
            exit 1
        fi
    done
fi

"$script_dir/cleanup.sh"

if podman image exists "$previous_image"; then
    podman image tag "$previous_image" "$image"
    printf 'Previous verified v1.1.0 image restored as %s.\n' "$image"
elif podman image exists "$image"; then
    podman image rm "$image"
    printf 'v1.1.0 image removed; original Wine-version image tags remain untouched.\n'
fi

if [[ "$rollback_installation" == 1 ]]; then
    if [[ -f "$previous_manifest" ]]; then
        staged_launcher="$(mktemp "$launcher_dir/.rollback-launcher.XXXXXX")"
        staged_helper="$(mktemp "$helper_dir/.rollback-helper.XXXXXX")"
        install -m 755 -- "$previous_launcher" "$staged_launcher"
        install -m 644 -- "$previous_helper" "$staged_helper"
        mv -f -- "$staged_helper" "$exchange_helper"
        mv -f -- "$staged_launcher" "$launcher"
        mv -f -- "$previous_manifest" "$install_manifest"
        rm -f -- "$previous_launcher" "$previous_helper"
        printf 'Previous launcher/helper installation restored.\n'
    else
        rm -f -- "$launcher" "$exchange_helper" "$install_manifest"
        printf 'v1.1.0 launcher/helper installation removed.\n'
    fi
fi

if [[ -n "$purge_root" ]]; then
    for name in apps prefix32 prefix64 exchange backups; do
        target="$purge_root/$name"
        if [[ -e "$target" ]]; then
            rm -rf -- "$target"
        fi
    done
    printf 'Project apps, prefixes, exchange files, and backups were purged.\n'
fi

printf 'Rollback complete. The wine32-debian13 container and host APT/Wine were not targeted.\n'
