#!/usr/bin/env bash

parrot_wine32_require_rootless() {
    if [[ "$(id -u)" == 0 ]]; then
        printf 'Run this command as an unprivileged user with rootless Podman.\n' >&2
        return 1
    fi
    if [[ "$(podman info --format '{{.Host.Security.Rootless}}')" != true ]]; then
        printf 'Refusing to continue unless Podman is rootless.\n' >&2
        return 1
    fi
}

parrot_wine32_load_runtime_args() {
    local cgroup_info cgroups_version cgroup_controllers controller
    local memory_limit cpu_limit pids_limit nofile_limit

    cgroup_info="$(podman info --format \
        '{{.Host.CgroupsVersion}}|{{range .Host.CgroupControllers}}{{.}},{{end}}')"
    IFS='|' read -r cgroups_version cgroup_controllers <<<"$cgroup_info"
    if [[ "$cgroups_version" != v2 ]]; then
        printf 'Resource limits require rootless cgroups v2; detected: %s\n' \
            "${cgroups_version:-unknown}" >&2
        return 1
    fi
    for controller in cpu memory pids; do
        case ",$cgroup_controllers" in
            *,"$controller",*) ;;
            *)
                printf 'Required cgroup controller is unavailable: %s\n' "$controller" >&2
                return 1
                ;;
        esac
    done

    memory_limit="${PARROT_WINE32_MEMORY:-4g}"
    cpu_limit="${PARROT_WINE32_CPUS:-2}"
    pids_limit="${PARROT_WINE32_PIDS:-512}"
    nofile_limit="${PARROT_WINE32_NOFILE:-4096}"
    if [[ ! "$memory_limit" =~ ^[1-9][0-9]{0,3}[kKmMgG]$ ]]; then
        printf 'Invalid PARROT_WINE32_MEMORY value: %s\n' "$memory_limit" >&2
        return 2
    fi
    if [[ ! "$cpu_limit" =~ ^[1-9][0-9]?$ ]] || ((cpu_limit > 64)); then
        printf 'PARROT_WINE32_CPUS must be an integer from 1 to 64.\n' >&2
        return 2
    fi
    if [[ ! "$pids_limit" =~ ^(0|[1-9][0-9]{0,4})$ ]] \
        || ((pids_limit < 16 || pids_limit > 65536)); then
        printf 'PARROT_WINE32_PIDS must be an integer from 16 to 65536.\n' >&2
        return 2
    fi
    if [[ ! "$nofile_limit" =~ ^(0|[1-9][0-9]{0,4})$ ]] \
        || ((nofile_limit < 1024 || nofile_limit > 65536)); then
        printf 'PARROT_WINE32_NOFILE must be an integer from 1024 to 65536.\n' >&2
        return 2
    fi

    PARROT_WINE32_RUNTIME_ARGS=(
        --userns=keep-id
        --read-only
        --read-only-tmpfs
        --memory "$memory_limit"
        --cpus "$cpu_limit"
        --pids-limit "$pids_limit"
        --ulimit "nofile=$nofile_limit:$nofile_limit"
        --network=none
        --cap-drop=all
        --security-opt=no-new-privileges
        --label io.parrot-wine32.managed=true
        --label io.parrot-wine32.version=1.1.0
    )
}

parrot_wine32_verify_image() {
    local image="$1"
    local uid gid identity
    local image_arch image_user managed version wine_version project_arch image_uid image_gid

    uid="$(id -u)"
    gid="$(id -g)"
    if ! podman image exists "$image"; then
        printf 'Required project image is missing: %s\n' "$image" >&2
        return 1
    fi
    identity="$(podman image inspect --format \
        '{{.Architecture}}|{{.Config.User}}|{{index .Config.Labels "io.parrot-wine32.managed"}}|{{index .Config.Labels "io.parrot-wine32.version"}}|{{index .Config.Labels "io.parrot-wine32.wine-version"}}|{{index .Config.Labels "io.parrot-wine32.arch"}}|{{index .Config.Labels "io.parrot-wine32.uid"}}|{{index .Config.Labels "io.parrot-wine32.gid"}}' \
        "$image")"
    IFS='|' read -r image_arch image_user managed version wine_version project_arch \
        image_uid image_gid <<<"$identity"
    if [[ "$image_arch" != amd64 || "$project_arch" != amd64 \
        || "$image_user" != "$uid:$gid" || "$managed" != true \
        || "$version" != 1.1.0 || "$wine_version" != 10.0~repack-6 \
        || "$image_uid" != "$uid" || "$image_gid" != "$gid" ]]; then
        printf 'Image identity does not match parrot-wine32 v1.1.0 / Wine 10.0~repack-6 for %s:%s.\n' \
            "$uid" "$gid" >&2
        return 1
    fi
}

parrot_wine32_verify_wine_packages() {
    local image="$1"
    local expected="${2:-10.0~repack-6}"

    podman run --rm --pull=never "${PARROT_WINE32_RUNTIME_ARGS[@]}" \
        --entrypoint /bin/sh "$image" -ec '
            expected="$1"
            for package in wine wine64:amd64 wine32:i386 libwine:amd64 libwine:i386; do
                actual=$(dpkg-query -W -f=\${Version} "$package")
                if [ "$actual" != "$expected" ]; then
                    printf "Unexpected %s version: %s (expected %s)\n" \
                        "$package" "$actual" "$expected" >&2
                    exit 1
                fi
            done
        ' sh "$expected"
}

parrot_wine32_require_no_active_containers() {
    local active
    if ! active="$(podman ps --filter label=io.parrot-wine32.managed=true --format '{{.ID}}')"; then
        printf 'Could not determine whether parrot-wine32 containers are active.\n' >&2
        return 1
    fi
    if [[ -n "$active" ]]; then
        printf 'Refusing prefix backup/restore while a managed Wine container is running:\n%s\n' \
            "$active" >&2
        return 1
    fi
}
