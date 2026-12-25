#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
launcher_dir="$HOME/.local/bin"
helper_dir="$HOME/.local/lib/parrot-wine32"
installer_lock_dir="$HOME/.local/share/parrot-wine32-installer"
launcher="$launcher_dir/parrot-wine32"
exchange_helper="$helper_dir/exchange.sh"
previous_launcher="$helper_dir/previous-launcher"
previous_helper="$helper_dir/previous-exchange.sh"
install_manifest="$helper_dir/.installed-manifest"
previous_manifest="$helper_dir/previous-manifest"

if [[ "$(realpath -e -- "$HOME")" != "$HOME" ]]; then
    printf 'Refusing a non-canonical home directory: %s\n' "$HOME" >&2
    exit 1
fi

for path in "$HOME/.local" "$launcher_dir" "$HOME/.local/lib" "$helper_dir" \
    "$installer_lock_dir" \
    "$launcher" "$exchange_helper" "$previous_launcher" "$previous_helper" \
    "$install_manifest" "$previous_manifest"; do
    if [[ -L "$path" ]]; then
        printf 'Refusing a symlinked installation path: %s\n' "$path" >&2
        exit 1
    fi
    if [[ -e "$path" && ! -d "$path" \
        && "$path" != "$launcher" && "$path" != "$exchange_helper" \
        && "$path" != "$previous_launcher" && "$path" != "$previous_helper" \
        && "$path" != "$install_manifest" && "$path" != "$previous_manifest" ]]; then
        printf 'Installation directory path is not a directory: %s\n' "$path" >&2
        exit 1
    fi
done
for path in "$launcher" "$exchange_helper" "$previous_launcher" "$previous_helper" \
    "$install_manifest" "$previous_manifest"; do
    if [[ -e "$path" && ! -f "$path" ]]; then
        printf 'Installation path exists and is not a regular file: %s\n' "$path" >&2
        exit 1
    fi
    if [[ -f "$path" && "$(stat -c '%u' -- "$path")" != "$(id -u)" ]]; then
        printf 'Installation file is not owned by the current user: %s\n' "$path" >&2
        exit 1
    fi
done

install -d -m 700 -- "$installer_lock_dir"
if [[ "$(realpath -e -- "$installer_lock_dir")" != "$installer_lock_dir" \
    || "$(stat -c '%u:%a' -- "$installer_lock_dir")" != "$(id -u):700" ]]; then
    printf 'Unsafe installer lock directory: %s\n' "$installer_lock_dir" >&2
    exit 1
fi
installer_lock="$installer_lock_dir/.lock"
if [[ -L "$installer_lock" || ( -e "$installer_lock" && ! -f "$installer_lock" ) ]]; then
    printf 'Refusing an invalid installer lock: %s\n' "$installer_lock" >&2
    exit 1
fi
if [[ ! -e "$installer_lock" ]]; then
    : > "$installer_lock"
    chmod 600 -- "$installer_lock"
fi
if [[ "$(stat -c '%u:%a' -- "$installer_lock")" != "$(id -u):600" ]]; then
    printf 'Installer lock must be owned by the current user and mode 0600.\n' >&2
    exit 1
fi
exec {installer_lock_fd}>>"$installer_lock"
if ! flock -n "$installer_lock_fd"; then
    printf 'Another parrot-wine32 installation is in progress.\n' >&2
    exit 1
fi

if [[ -e "$install_manifest" ]]; then
    expected_launcher_hash="$(sed -n 's/^launcher=//p' "$install_manifest")"
    expected_helper_hash="$(sed -n 's/^helper=//p' "$install_manifest")"
    manifest_version="$(sed -n 's/^version=//p' "$install_manifest")"
    if [[ "$(stat -c '%a' -- "$install_manifest")" != 600 \
        || "$manifest_version" != 1.1.0 \
        || ! -f "$launcher" || ! -f "$exchange_helper" \
        || "$(sha256sum "$launcher" | cut -d ' ' -f1)" != "$expected_launcher_hash" \
        || "$(sha256sum "$exchange_helper" | cut -d ' ' -f1)" != "$expected_helper_hash" ]]; then
        printf 'Existing launcher/helper do not match the project ownership manifest.\n' >&2
        exit 1
    fi
elif [[ -e "$launcher" || -e "$exchange_helper" ]]; then
    if [[ ! -f "$launcher" || ! -f "$exchange_helper" ]] \
        || ! cmp -s "$project_root/bin/parrot-wine32" "$launcher" \
        || ! cmp -s "$project_root/scripts/lib/exchange.sh" "$exchange_helper"; then
        printf 'Existing launcher/helper has no ownership manifest; move it aside before installing.\n' >&2
        exit 1
    fi
fi

"$project_root/scripts/setup-container.sh"
mkdir -p -- "$launcher_dir" "$helper_dir"
for directory in "$launcher_dir" "$helper_dir"; do
    if [[ "$(realpath -e -- "$directory")" != "$directory" \
        || "$(stat -c '%u' -- "$directory")" != "$(id -u)" ]]; then
        printf 'Installation directory is redirected or not owned by the current user: %s\n' \
            "$directory" >&2
        exit 1
    fi
done

temporary_files=()
cleanup_temporary_files() {
    local path
    for path in "${temporary_files[@]}"; do
        if [[ -e "$path" ]]; then
            rm -f -- "$path"
        fi
    done
}
trap cleanup_temporary_files EXIT

staged_helper="$(mktemp "$helper_dir/.exchange.XXXXXX")"
staged_launcher="$(mktemp "$launcher_dir/.launcher.XXXXXX")"
temporary_files+=("$staged_helper" "$staged_launcher")
install -m 644 -- "$project_root/scripts/lib/exchange.sh" "$staged_helper"
install -m 755 -- "$project_root/bin/parrot-wine32" "$staged_launcher"

had_previous_launcher=0
had_previous_helper=0
had_previous_manifest=0
if [[ -f "$launcher" ]]; then
    staged_previous="$(mktemp "$helper_dir/.previous-launcher.XXXXXX")"
    temporary_files+=("$staged_previous")
    install -m 755 -- "$launcher" "$staged_previous"
    mv -f -- "$staged_previous" "$previous_launcher"
    had_previous_launcher=1
fi
if [[ -f "$exchange_helper" ]]; then
    staged_previous_helper="$(mktemp "$helper_dir/.previous-exchange.XXXXXX")"
    temporary_files+=("$staged_previous_helper")
    install -m 644 -- "$exchange_helper" "$staged_previous_helper"
    mv -f -- "$staged_previous_helper" "$previous_helper"
    had_previous_helper=1
fi
if [[ -f "$install_manifest" ]]; then
    staged_previous_manifest="$(mktemp "$helper_dir/.previous-manifest.XXXXXX")"
    temporary_files+=("$staged_previous_manifest")
    install -m 600 -- "$install_manifest" "$staged_previous_manifest"
    mv -f -- "$staged_previous_manifest" "$previous_manifest"
    had_previous_manifest=1
fi

restore_installation() {
    local result=$?
    trap - EXIT ERR
    if [[ "$result" != 0 ]]; then
        if [[ "$had_previous_launcher" == 1 && -f "$previous_launcher" ]]; then
            mv -f -- "$previous_launcher" "$launcher"
        elif [[ "$had_previous_launcher" == 0 ]]; then
            rm -f -- "$launcher"
        fi
        if [[ "$had_previous_helper" == 1 && -f "$previous_helper" ]]; then
            mv -f -- "$previous_helper" "$exchange_helper"
        elif [[ "$had_previous_helper" == 0 ]]; then
            rm -f -- "$exchange_helper"
        fi
        if [[ "$had_previous_manifest" == 1 && -f "$previous_manifest" ]]; then
            mv -f -- "$previous_manifest" "$install_manifest"
        elif [[ "$had_previous_manifest" == 0 ]]; then
            rm -f -- "$install_manifest"
        fi
    fi
    cleanup_temporary_files
    exit "$result"
}
trap restore_installation EXIT

mv -f -- "$staged_helper" "$exchange_helper"
mv -f -- "$staged_launcher" "$launcher"
staged_manifest="$(mktemp "$helper_dir/.manifest.XXXXXX")"
temporary_files+=("$staged_manifest")
launcher_hash="$(sha256sum "$launcher" | cut -d ' ' -f1)"
helper_hash="$(sha256sum "$exchange_helper" | cut -d ' ' -f1)"
printf 'version=1.1.0\nlauncher=%s\nhelper=%s\n' "$launcher_hash" "$helper_hash" > "$staged_manifest"
chmod 600 -- "$staged_manifest"
mv -f -- "$staged_manifest" "$install_manifest"
if [[ ! -x "$launcher" || ! -r "$exchange_helper" || ! -r "$install_manifest" ]]; then
    printf 'Installed launcher/helper validation failed.\n' >&2
    exit 1
fi
trap - EXIT ERR
cleanup_temporary_files
printf 'Installed launcher atomically: %s\n' "$launcher"
