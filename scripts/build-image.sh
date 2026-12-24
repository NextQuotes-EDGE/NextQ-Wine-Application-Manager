#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
image="localhost/parrot-wine32:10.0-repack-6"
wine_uid="$(id -u)"
wine_gid="$(id -g)"

if [[ "$wine_uid" == 0 ]]; then
    printf 'Run this script as an unprivileged user with rootless Podman.\n' >&2
    exit 1
fi

if [[ "$(podman info --format '{{.Host.Security.Rootless}}')" != true ]]; then
    printf 'Refusing to build unless Podman is rootless.\n' >&2
    exit 1
fi

podman build \
    --pull=always \
    --file "$project_root/Containerfile" \
    --tag "$image" \
    --build-arg "WINE_UID=$wine_uid" \
    --build-arg "WINE_GID=$wine_gid" \
    "$project_root"
