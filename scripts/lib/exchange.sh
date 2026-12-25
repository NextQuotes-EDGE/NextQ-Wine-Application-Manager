#!/usr/bin/env bash

parrot_wine32_lock_data_root() {
    local requested="$1"
    local uid="$2"
    local gid="$3"
    local create="$4"
    local result_name="$5"
    local root parent basename canonical owner mode marker marker_contents lock lock_owner lock_mode
    local marker_temp

    parent="${requested%/*}"
    basename="${requested##*/}"
    if [[ "$create" == create ]]; then
        mkdir -p -- "$parent"
    fi
    parent="$(realpath -e -- "$parent")"
    root="$parent/$basename"
    if [[ -L "$root" ]]; then
        printf 'Refusing a symlinked project data root: %s\n' "$root" >&2
        return 1
    fi
    if [[ "$create" == create ]]; then
        mkdir -p -- "$root"
    fi
    if [[ ! -d "$root" ]]; then
        printf 'Project data root is missing: %s\n' "$root" >&2
        return 1
    fi
    canonical="$(realpath -e -- "$root")"
    if [[ "$canonical" != "$root" ]]; then
        printf 'Project data root is redirected: %s\n' "$root" >&2
        return 1
    fi
    owner="$(stat -c '%u' -- "$root")"
    if [[ "$owner" != "$uid" ]]; then
        printf 'Project data root is not owned by uid %s: %s\n' "$uid" "$root" >&2
        return 1
    fi
    if [[ "$create" == create ]]; then
        chmod 700 -- "$root"
    else
        mode="$(stat -c '%a' -- "$root")"
        if [[ "$mode" != 700 ]]; then
            printf 'Project data root must have mode 0700: %s\n' "$root" >&2
            return 1
        fi
    fi

    marker="$root/.parrot-wine32-owner"
    if [[ -L "$marker" || ( -e "$marker" && ! -f "$marker" ) ]]; then
        printf 'Refusing an invalid project ownership marker: %s\n' "$marker" >&2
        return 1
    fi
    if [[ ! -e "$marker" && "$create" == create ]]; then
        marker_temp="$(mktemp "$root/.parrot-wine32-owner.XXXXXX")"
        printf 'parrot-wine32\nversion=1.1.0\nuid=%s\ngid=%s\n' "$uid" "$gid" > "$marker_temp"
        chmod 600 -- "$marker_temp"
        mv -- "$marker_temp" "$marker"
    fi
    if [[ ! -f "$marker" || "$(stat -c '%u' -- "$marker")" != "$uid" \
        || "$(stat -c '%a' -- "$marker")" != 600 ]]; then
        printf 'Project ownership marker is missing or unsafe: %s\n' "$marker" >&2
        return 1
    fi
    marker_contents="$(cat -- "$marker")"
    if [[ "$marker_contents" != "$(printf 'parrot-wine32\nversion=1.1.0\nuid=%s\ngid=%s' "$uid" "$gid")" ]]; then
        printf 'Project ownership marker does not match this user/runtime: %s\n' "$marker" >&2
        return 1
    fi

    lock="$root/.lock"
    if [[ -L "$lock" || ( -e "$lock" && ! -f "$lock" ) ]]; then
        printf 'Refusing an invalid project lock file: %s\n' "$lock" >&2
        return 1
    fi
    if [[ ! -e "$lock" && "$create" == create ]]; then
        : > "$lock"
        chmod 600 -- "$lock"
    fi
    if [[ ! -f "$lock" ]]; then
        printf 'Project lock file is missing: %s\n' "$lock" >&2
        return 1
    fi
    lock_owner="$(stat -c '%u' -- "$lock")"
    lock_mode="$(stat -c '%a' -- "$lock")"
    if [[ "$lock_owner" != "$uid" || "$lock_mode" != 600 ]]; then
        printf 'Project lock file must be owned by uid %s and mode 0600: %s\n' "$uid" "$lock" >&2
        return 1
    fi
    exec {PARROT_WINE32_LOCK_FD}>>"$lock"
    if ! flock -n "$PARROT_WINE32_LOCK_FD"; then
        printf 'Another parrot-wine32 operation is using this data root.\n' >&2
        return 1
    fi
    printf -v "$result_name" '%s' "$root"
}

parrot_wine32_prepare_exchange() {
    local root="$1"
    local uid="${2:-$(id -u)}"
    local path canonical owner mode

    if [[ -L "$root" ]]; then
        printf 'Refusing a symlinked exchange directory: %s\n' "$root" >&2
        return 1
    fi
    mkdir -p -- "$root"

    for path in "$root" "$root/host-to-wine" "$root/wine-to-host"; do
        if [[ -L "$path" ]]; then
            printf 'Refusing a symlinked exchange path: %s\n' "$path" >&2
            return 1
        fi
        if [[ -e "$path" && ! -d "$path" ]]; then
            printf 'Exchange path is not a directory: %s\n' "$path" >&2
            return 1
        fi
        mkdir -p -- "$path"
        canonical="$(realpath -e -- "$path")"
        if [[ "$canonical" != "$path" ]]; then
            printf 'Refusing a redirected exchange path: %s\n' "$path" >&2
            return 1
        fi
        owner="$(stat -c '%u' -- "$path")"
        if [[ "$owner" != "$uid" ]]; then
            printf 'Exchange path is not owned by uid %s: %s\n' "$uid" "$path" >&2
            return 1
        fi
        chmod 700 -- "$path"
    done
}

parrot_wine32_require_prefix_arch() {
    local registry="$1"
    local expected="$2"
    local actual

    actual="$(sed -n 's/^#arch=//p' "$registry" | sed -n '1p')"
    if [[ "$actual" != "$expected" ]]; then
        printf 'Wine prefix architecture mismatch: expected %s, found %s in %s\n' \
            "$expected" "${actual:-unknown}" "$registry" >&2
        return 1
    fi
}

parrot_wine32_recover_prefix_restore() {
    local root="$1"
    local uid="${2:-$(id -u)}"
    local journal="$root/.prefix-restore-journal"
    local format stage_name replacing stage spec arch active previous failed

    if [[ ! -e "$journal" && ! -L "$journal" ]]; then
        return 0
    fi
    if [[ -L "$journal" || ! -f "$journal" \
        || "$(stat -c '%u:%a' -- "$journal")" != "$uid:600" ]]; then
        printf 'Refusing an invalid prefix-restore journal: %s\n' "$journal" >&2
        return 1
    fi
    format="$(sed -n 's/^format=//p' "$journal")"
    stage_name="$(sed -n 's/^stage=//p' "$journal")"
    replacing="$(sed -n 's/^replacing=//p' "$journal")"
    if [[ "$format" != parrot-wine32-prefix-restore-v1 \
        || ! "$stage_name" =~ ^\.restore-[A-Za-z0-9]{6}$ \
        || ( "$replacing" != 0 && "$replacing" != 1 ) \
        || "$(cat -- "$journal")" != "$(printf 'format=parrot-wine32-prefix-restore-v1\nstage=%s\nreplacing=%s' "$stage_name" "$replacing")" ]]; then
        printf 'Prefix-restore journal contents are invalid: %s\n' "$journal" >&2
        return 1
    fi
    stage="$root/$stage_name"
    if [[ -L "$stage" || ! -d "$stage" \
        || "$(realpath -e -- "$stage")" != "$stage" \
        || "$(stat -c '%u:%a' -- "$stage")" != "$uid:700" ]]; then
        printf 'Prefix-restore staging directory is missing or unsafe: %s\n' "$stage" >&2
        return 1
    fi

    if [[ "$replacing" == 0 ]]; then
        for spec in "win32:prefix32" "win64:prefix64"; do
            arch="${spec%%:*}"
            active="$root/${spec#*:}"
            if [[ -L "$active" ]]; then
                printf 'Refusing a symlink during first-restore recovery: %s\n' "$active" >&2
                return 1
            fi
            if [[ -e "$active" ]]; then
                if [[ ! -d "$active" || "$(realpath -e -- "$active")" != "$active" \
                    || "$(stat -c '%u:%a' -- "$active")" != "$uid:700" ]]; then
                    printf 'Refusing an unsafe first-restore target: %s\n' "$active" >&2
                    return 1
                fi
                parrot_wine32_require_prefix_arch "$active/system.reg" "$arch" || return 1
                rm -rf -- "$active"
            fi
        done
        rm -f -- "$journal"
        rm -rf -- "$stage"
        printf 'Removed partial prefixes from an interrupted first restore.\n' >&2
        return 0
    fi

    for spec in "win32:prefix32:32" "win64:prefix64:64"; do
        arch="${spec%%:*}"
        spec="${spec#*:}"
        active="$root/${spec%%:*}"
        spec="${spec#*:}"
        previous="$stage/previous$spec"
        failed="$stage/failed$spec"
        if [[ -L "$active" || -L "$previous" || -L "$failed" ]]; then
            printf 'Refusing symlink during interrupted prefix-restore recovery.\n' >&2
            return 1
        fi
        if [[ -e "$previous" ]]; then
            if [[ ! -d "$previous" || "$(realpath -e -- "$previous")" != "$previous" \
                || "$(stat -c '%u:%a' -- "$previous")" != "$uid:700" ]]; then
                printf 'Previous prefix is unsafe during recovery: %s\n' "$previous" >&2
                return 1
            fi
            parrot_wine32_require_prefix_arch "$previous/system.reg" "$arch" || return 1
            if [[ -e "$active" ]]; then
                if [[ ! -d "$active" || "$(realpath -e -- "$active")" != "$active" \
                    || "$(stat -c '%u:%a' -- "$active")" != "$uid:700" || -e "$failed" ]]; then
                    printf 'Current prefix is unsafe during recovery: %s\n' "$active" >&2
                    return 1
                fi
                mv -- "$active" "$failed"
            else
                printf 'Active prefix is missing during interrupted restore: %s\n' "$active" >&2
            fi
            mv -- "$previous" "$active"
        elif [[ ! -d "$active" || "$(realpath -e -- "$active")" != "$active" \
            || "$(stat -c '%u:%a' -- "$active")" != "$uid:700" ]]; then
            printf 'Neither an active nor a recovery prefix is available: %s\n' "$active" >&2
            return 1
        else
            parrot_wine32_require_prefix_arch "$active/system.reg" "$arch" || return 1
        fi
    done

    rm -f -- "$journal"
    rm -rf -- "$stage"
    printf 'Recovered the pre-restore Wine prefixes after an interrupted restore.\n' >&2
}

parrot_wine32_validate_exchange() {
    local root="$1"
    local uid="${2:-$(id -u)}"
    local path canonical owner mode invalid

    for path in "$root" "$root/host-to-wine" "$root/wine-to-host"; do
        if [[ -L "$path" || ! -d "$path" ]]; then
            printf 'Exchange directory is missing or redirected: %s\n' "$path" >&2
            return 1
        fi
        canonical="$(realpath -e -- "$path")"
        owner="$(stat -c '%u' -- "$path")"
        mode="$(stat -c '%a' -- "$path")"
        if [[ "$canonical" != "$path" || "$owner" != "$uid" || "$mode" != 700 ]]; then
            printf 'Exchange directory must be canonical, uid %s owned, and mode 0700: %s\n' \
                "$uid" "$path" >&2
            return 1
        fi
    done

    for path in "$root/host-to-wine" "$root/wine-to-host"; do
        if ! invalid="$(find "$path" -xdev -mindepth 1 \
            \( ! -type f ! -type d -o ! -uid "$uid" -o -type f -links +1 \) \
            -print -quit)"; then
            printf 'Unable to inspect exchange contents: %s\n' "$path" >&2
            return 1
        fi
        if [[ -n "$invalid" ]]; then
            printf 'Exchange contains a symlink, special file, foreign-owned file, or hard link: %s\n' \
                "$invalid" >&2
            return 1
        fi
    done
}
