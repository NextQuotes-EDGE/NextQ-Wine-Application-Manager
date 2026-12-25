#!/usr/bin/env bash
set -euo pipefail

container_name=parrot-wine32-shell

if [[ "$(id -u)" == 0 ]] \
    || [[ "$(podman info --format '{{.Host.Security.Rootless}}')" != true ]]; then
    printf 'Run cleanup as an unprivileged user with rootless Podman.\n' >&2
    exit 1
fi

if ! podman container exists "$container_name"; then
    printf 'No optional project shell container exists.\n'
    exit 0
fi

managed="$(podman container inspect \
    --format '{{ index .Config.Labels "io.parrot-wine32.managed" }}|{{ index .Config.Labels "io.parrot-wine32.version" }}' \
    "$container_name")"
if [[ "$managed" != 'true|1.1.0' ]]; then
    printf 'Refusing to touch an unrecognized container named %s.\n' "$container_name" >&2
    exit 1
fi

state="$(podman container inspect --format '{{.State.Status}}' "$container_name")"
if [[ "$state" == running ]]; then
    podman stop --time 10 "$container_name"
fi
podman rm "$container_name"
printf 'Removed the optional project shell container. Wine prefixes and apps were preserved.\n'
