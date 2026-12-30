#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Build both release artifacts for linux/amd64 into .build/release.
#
# Local arm64 hosts use the worktree + emulated builder fork below; on amd64
# hosts the script builds directly. Delete the marked local-only section if
# the worktree path is no longer needed.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORKTREE=".build/amd64/worktree"
ARTIFACTS=".build/release"
IMAGE="cherry-release-builder:amd64"
BUILD_COMMAND='pnpm install --frozen-lockfile && moon run cherry-server:release cherry-web:release'

PUBLIC_ENV_KEYS=(
  PUBLIC_CHERRY_AUTH_ISSUER
  PUBLIC_CHERRY_AUTH_CLIENT_ID
  PUBLIC_CHERRY_AUTH_REDIRECT_URI
  PUBLIC_CHERRY_AUTH_POST_LOGOUT_REDIRECT_URI
)

log() {
  printf 'release: %s\n' "$*" >&2
}

die() {
  printf 'release: %s\n' "$*" >&2
  exit 1
}

require_clean_tree() {
  if [ -n "$(git status --porcelain)" ]; then
    echo "release:build: the working tree must be clean" >&2
    git status --short >&2
    exit 1
  fi
}

load_env() {
  if [ -f .env.production ]; then
    set -a
    # shellcheck disable=SC1091
    source .env.production
    set +a
  fi

  local key

  for key in "${PUBLIC_ENV_KEYS[@]}"; do
    [ -n "${!key:-}" ] || die "release:build: $key is required"
  done
}

# Direct path for an amd64 workspace.
build_direct() {
  mise trust
  mise exec -- bash -c "$BUILD_COMMAND"
}

# --- Local-only arm64-host fork (safe to delete) ----------------------------

remove_worktree() {
  git worktree remove --force "$WORKTREE" >/dev/null 2>&1 || true
  rm -rf "$WORKTREE"
  git worktree prune >/dev/null 2>&1 || true
}

cleanup() {
  remove_worktree
  rmdir .build/amd64 2>/dev/null || true
}

create_worktree() {
  remove_worktree
  mkdir -p .build/amd64
  git worktree add --detach "$WORKTREE" HEAD >/dev/null
}

build_builder_image() {
  log "building devcontainer image for linux/amd64"

  devcontainer build \
    --workspace-folder . \
    --platform linux/amd64 \
    --image-name "$IMAGE" >/dev/null
}

run_build() {
  local env_args=(-e CHERRY_IN_CONTAINER=1)

  local key

  for key in "${!PUBLIC_CHERRY_@}"; do
    env_args+=(-e "$key")
  done

  log "building release artifacts in disposable worktree"

  # A linked worktree's .git file points at the host's absolute .git path, so
  # both paths must be mounted at the same locations inside the container.
  docker run --rm --init --platform linux/amd64 \
    -w "$ROOT/$WORKTREE" \
    -v "$ROOT/.git:$ROOT/.git" \
    -v "$ROOT/$WORKTREE:$ROOT/$WORKTREE" \
    "${env_args[@]}" \
    "$IMAGE" \
    bash -lc 'git config --global --add safe.directory "$PWD" && mise trust && mise exec -- bash -c "$1"' _ "$BUILD_COMMAND"
}

publish_artifacts() {
  mkdir -p "$ARTIFACTS"
  cp -R "$WORKTREE/.build/release/cherry-server" "$ARTIFACTS/cherry-server"
  cp -R "$WORKTREE/.build/release/cherry-web" "$ARTIFACTS/cherry-web"
  log "wrote $ARTIFACTS/cherry-server and $ARTIFACTS/cherry-web"
}

# --- End local-only fork ----------------------------------------------------

main() {
  cd "$ROOT"

  require_clean_tree
  load_env

  if [ "${CHERRY_IN_CONTAINER:-}" = "1" ]; then
    [ "$(uname -m)" = "x86_64" ] ||
      die "release:build: run from the host, or from an amd64 container"

    build_direct

    return
  fi

  trap cleanup EXIT

  # Never leave a previous release's artifacts around to be pushed accidentally.
  rm -rf "$ARTIFACTS/cherry-server" "$ARTIFACTS/cherry-web"

  create_worktree
  build_builder_image
  run_build
  publish_artifacts
}

main "$@"
