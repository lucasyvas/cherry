#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later

# Zed external formatter: ensure the SPDX header, then emit the buffer.
#
# Zed pipes the buffer on stdin and reads the result from stdout. We copy it
# to a temp file (whose extension drives addlicense's comment style), stamp it
# through the shared `license:stamp` task, then print it back. `{buffer_path}`
# is used to pick the per-package license (via `SPDX_FILE`) and the extension -
# never to read or write the buffer itself.
set -euo pipefail

buffer_path="${1:-file}"
ext="${buffer_path##*.}"

tmp="$(mktemp "${TMPDIR:-/tmp}/zed-spdx-XXXXXX.${ext}")"
trap 'rm -f "$tmp"' EXIT
cat >"$tmp"

mise_bin="$(command -v mise 2>/dev/null || true)"
[ -n "$mise_bin" ] || mise_bin=/opt/homebrew/bin/mise

# Anchor to the repository (this script lives in `.zed/`) so `.spdx/header.tmpl`
# and `.mise.toml` resolve even when Zed spawns the formatter from elsewhere.
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$script_dir/.." && pwd)"

(cd "$repo" && SPDX_FILE="$buffer_path" "$mise_bin" run license:stamp -- "$tmp" >/dev/null 2>&1) || true

cat "$tmp"
