#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
image="localhost/parrot-wine32:1.1.0"
previous_image="localhost/parrot-wine32:1.1.0-previous"
candidate="localhost/parrot-wine32:1.1.0-candidate-$$"
candidate_created=0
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

previous_id=
if podman image exists "$image"; then
    previous_id="$(podman image inspect --format '{{.Id}}' "$image")"
fi

if podman image exists "$candidate"; then
    printf 'Refusing to reuse an existing candidate image tag: %s\n' "$candidate" >&2
    exit 1
fi
cleanup_candidate() {
    local result=$?
    trap - EXIT
    if [[ "$candidate_created" == 1 && "$result" != 0 ]] \
        && podman image exists "$candidate"; then
        if ! podman image rm "$candidate" >/dev/null; then
            printf 'Could not remove failed candidate image: %s\n' "$candidate" >&2
        fi
    fi
    exit "$result"
}
trap cleanup_candidate EXIT

podman build \
    --pull=always \
    --file "$project_root/Containerfile" \
    --tag "$candidate" \
    --build-arg "WINE_UID=$wine_uid" \
    --build-arg "WINE_GID=$wine_gid" \
    --build-arg PROJECT_VERSION=1.1.0 \
    "$project_root"
candidate_created=1

PARROT_WINE32_IMAGE="$candidate" "$project_root/scripts/verify-wine.sh"
candidate_id="$(podman image inspect --format '{{.Id}}' "$candidate")"

if [[ -n "$previous_id" ]]; then
    podman image tag "$previous_id" "$previous_image"
fi
podman image tag "$candidate_id" "$image"

activated_id="$(podman image inspect --format '{{.Id}}' "$image")"
if [[ "$activated_id" != "$candidate_id" ]]; then
    if [[ -n "$previous_id" ]]; then
        podman image tag "$previous_id" "$image"
    else
        podman image rm "$image"
    fi
    printf 'Image activation did not retain the verified candidate; prior image restored.\n' >&2
    exit 1
fi

podman image rm "$candidate" >/dev/null
candidate_created=0
trap - EXIT
printf 'Verified v1.1.0 image activated as %s.\n' "$image"
