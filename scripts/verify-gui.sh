#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
launcher="$project_root/bin/parrot-wine32"
options=()

while (($#)); do
    case "$1" in
        --32|--64|--x11|--clipboard)
            options+=("$1")
            shift
            ;;
        -h|--help)
            printf 'Usage: %s [--32|--64] [--x11|--clipboard]\n' "${0##*/}" >&2
            printf 'Opens Wine Notepad; close the window to finish the test.\n' >&2
            exit 0
            ;;
        *)
            printf 'Unsupported option: %s\n' "$1" >&2
            exit 2
            ;;
    esac
done

exec "$launcher" "${options[@]}" --smoke-test
