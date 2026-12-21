#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Stamp or check SPDX headers using the per-package license map in
# `.spdx/permissive-paths`: files under a permissive prefix get
# `.spdx/header.permissive.tmpl`, everything else gets `.spdx/header.tmpl`.
#
# Usage:
#   LICENSE_MODE=stamp .spdx/apply.sh <file>...
#   LICENSE_MODE=check .spdx/apply.sh <file>...
#
# Set SPDX_FILE to classify a file by a different path than the one written to
# (Zed pipes a buffer through a temp file but knows the real buffer path).
set -euo pipefail

mode="${LICENSE_MODE:-stamp}"
holder="${SPDX_HOLDER:?SPDX_HOLDER must be set}"
year="${SPDX_YEAR:?SPDX_YEAR must be set}"

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
policy="$repo/.spdx/permissive-paths"

[ "$#" -gt 0 ] || exit 0

is_permissive() {
  local candidate="$1"

  case "$candidate" in
  "$repo"/*) candidate="${candidate#"$repo"/}" ;;
  esac

  local prefix

  while IFS= read -r prefix; do
    [ -n "$prefix" ] || continue
    case "$candidate" in
    "$prefix"*) return 0 ;;
    esac
  done < <(grep -vE '^[[:space:]]*(#|$)' "$policy" 2>/dev/null || true)

  return 1
}

logical_override="${SPDX_FILE:-}"
permissive_files=()
agpl_files=()

for file in "$@"; do
  if is_permissive "${logical_override:-$file}"; then
    permissive_files+=("$file")
  else
    agpl_files+=("$file")
  fi
done

# Source extensions addlicense can comment (kept in sync with the
# `gate:precommit` task in `.mise.toml`). Used to decide which files are
# asserted in check mode.
comment_exts=" rs ts tsx js jsx mjs cjs css sql toml yml yaml sh bash html "

has_comment_syntax() {
  local base ext

  base="${1##*/}"

  case "$base" in
  *.*) ext="${base##*.}" ;;
  *) return 1 ;;
  esac

  case "$comment_exts" in
  *" $ext "*) return 0 ;;
  esac

  return 1
}

# `addlicense` only cares that *a* header is present (in stamp mode it skips any
# file that already has one; in check mode it only reports missing headers), so
# check mode additionally asserts the exact identifier on source files. The
# `.spdx/*.tmpl` templates carry the identifiers as data, not as headers, so the
# extension guard keeps them out.
assert_license() {
  local expected="$1"

  shift

  local file

  for file in "$@"; do
    case "$file" in
    *pnpm-lock.yaml) continue ;;
    esac

    has_comment_syntax "$file" || continue

    if ! grep -q "SPDX-License-Identifier: ${expected}$" "$file"; then
      printf 'wrong or missing SPDX license in %s (expected %s)\n' "$file" "$expected" >&2
      return 1
    fi
  done
}

apply_group() {
  local template="$1"
  local expected="$2"

  shift 2

  [ "$#" -gt 0 ] || return 0

  if [ "$mode" = "check" ]; then
    addlicense -check -f "$template" -c "$holder" -y "$year" \
      -ignore '**/pnpm-lock.yaml' "$@"
    assert_license "$expected" "$@"
  else
    addlicense -f "$template" -c "$holder" -y "$year" \
      -ignore '**/pnpm-lock.yaml' "$@"
  fi
}

if [ "${#permissive_files[@]}" -gt 0 ]; then
  apply_group "$repo/.spdx/header.permissive.tmpl" "MIT OR Apache-2.0" \
    "${permissive_files[@]}"
fi

if [ "${#agpl_files[@]}" -gt 0 ]; then
  apply_group "$repo/.spdx/header.tmpl" "AGPL-3.0-or-later" \
    "${agpl_files[@]}"
fi
