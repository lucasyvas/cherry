# Container-owned git hooks

**Status:** implemented.

## Goal

Pre-commit checks run against the devcontainer toolchain, whether the commit starts on the
host or inside the container. The host needs `git`, Docker, and the `devcontainer` CLI; no
host mise, Rust, or lefthook.

## Flow

- Git runs `.githooks/pre-commit`.
- Inside the container (`CHERRY_IN_CONTAINER=1`), the hook runs
  `mise exec -- mise run gate:precommit` locally.
- On the host, the hook runs `devcontainer up --workspace-folder "$repo"` (creating or
  starting `cherry_devcontainer`) and then runs the same gate through `devcontainer exec`.
- `postStartCommand` runs `deps:install`, which configures `core.hooksPath .githooks` and
  installs app dependencies.

## Gate

`gate:precommit` in `.mise.toml` reads staged paths NUL-safely and filters by the shared
extension sets:

1. Stamp SPDX headers for matching files, then re-stage them.
2. Run `cargo fmt --all -- --check` when Rust files are staged.
3. Run `moon run :precommit --affected --status=staged` when code/config files are staged.

Each project's `precommit` task chooses its own gate (Rust `clippy`, JS `check`).
Docs-only and other unmatched changes skip the checks, but a host commit still ensures the
container is up before running the gate.

## Bootstrap

Run `mise run stack:init` (or let a container start run `deps:install`) once per clone so
`core.hooksPath` is set. The hook itself is tracked, executable, and carries an explicit
SPDX header; the extension-based stamper does not process extensionless hook files.

## Files

- `.githooks/pre-commit` — host/container dispatch only.
- `.mise.toml` — `gate:precommit`; `deps:install` configures `core.hooksPath`.
- `.spdx/apply.sh` — SPDX stamp/check script used by the gate and Zed.
- `.devcontainer/devcontainer.json` — fixed container name, bind mount, `postStartCommand`.

## Trade-offs

- A host commit requires Docker and the `devcontainer` CLI; `devcontainer up` may block while
  the container starts or is rebuilt.
- Checks run against the running container's current toolchain/image; they do not refresh
  it.
- The single gate replaces lefthook's parallel per-command execution and reproduces its
  extension filters in the task.
- Host and container git share the bind-mounted index, so the gate's SPDX re-stage updates
  the host commit.
- This is not a CI change; CI remains a separate, deferred gap.
