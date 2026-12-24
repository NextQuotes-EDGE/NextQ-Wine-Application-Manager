#!/usr/bin/env bash
set -euo pipefail

project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
launcher="$HOME/.local/bin/parrot-wine32"
if [[ -e "$launcher" ]] && ! cmp -s "$project_root/bin/parrot-wine32" "$launcher"; then
    printf 'Refusing to overwrite a different launcher: %s\n' "$launcher" >&2
    printf 'Back it up or choose a different installation path, then retry.\n' >&2
    exit 1
fi

"$project_root/scripts/setup-container.sh"
install -d -m 755 -- "$(dirname -- "$launcher")"
install -m 755 -- "$project_root/bin/parrot-wine32" "$launcher"
printf 'Installed launcher: %s\n' "$launcher"
