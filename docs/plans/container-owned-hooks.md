# Plan — Container-owned git hooks

**Status:** draft for review — not implemented. Flagged as the next thing to tackle in
`AGENTS.md`.

## Goal

The host machine should need (almost) nothing installed: **`git` + `docker` + `lefthook`**,
and nothing else. Every pre-commit check and every tool update should run **inside the
devcontainer**, where mise and the toolchain already live. The container owns `mise.lock`
(so it stays `linux-x64`/`linux-arm64` only — no host platform creeps in).

## Problem

Today the host is load-bearing for the pre-commit gate:

- `spdx` runs `mise run license:stamp` **on the host** → needs host mise + `addlicense`.
- `fmt` runs `mise exec -- cargo fmt` **on the host** → needs host mise + Rust.
- `check` routes through `mise run dev:exec …`, which on the host needs mise **plus** the
  `devcontainer` CLI to start/exec the container.
- `lefthook` is **not installed on the host** (`command -v lefthook` → missing), so the git
  hook only works through a `mise exec -- lefthook` fallback — more host mise.
- The generated `.git/hooks/pre-commit` contains a **container-baked Linux path**
  (`/home/dev/.local/share/mise/installs/lefthook/2.1.14/lefthook_2.1.14_Linux_aarch64`),
  which cannot run on macOS — evidence that `lefthook install` ran inside the container.

Net: a host commit currently requires host mise + Rust + addlicense + node, which is exactly
what we want to eliminate.

## Current state (evidence)

- `.devcontainer/Dockerfile:55` sets `ENV PATH=/home/dev/.local/bin:$PATH`, and mise is
  installed with the official installer (`curl -fsSL https://mise.run | sh`) → **`mise` is
  on `PATH` for any process in the container**, including a non-login `docker exec`.
  `mise exec -- …` then puts the tool shims (Rust, Node, moon, actionlint, …) on `PATH`.
- `.devcontainer/devcontainer.json` uses a **fixed container name** and a bind mount:
  `runArgs: ["--init", "--name=cherry_devcontainer", "--network=cherry", …]`,
  `workspaceMount: source=${localWorkspaceFolder},target=/cherry,type=bind`,
  `containerEnv: { "CHERRY_IN_CONTAINER": "1", … }`, and
  `postStartCommand: "mise trust && mise run deps:install"`.
  → the host can target the container deterministically with `docker exec cherry_devcontainer`.
- `lefthook.yml` pre-commit commands:
  - `spdx`: `mise run license:stamp -- {staged_files} && git add -- {staged_files}`
  - `fmt`: `mise exec -- cargo fmt --all -- --check`
  - `check`: `mise run dev:exec 'moon run :check :clippy --affected --status=staged'`
- `.mise.toml` tasks `tools:install`/`tools:update`/`deps:install`/`deps:update` already route
  through `dev:exec` (i.e. the container), so **tool updates are already container-owned**.
  `dev:exec` (`CHERRY_IN_CONTAINER=1`) just runs `mise exec -- bash -c …`.
- Host currently has (for reference): `git`, `docker`, `devcontainer` (Homebrew), `mise`,
  `node` (nvm), `cargo`. `lefthook` is absent.

## Proposed design

A single tracked **dispatch wrapper** that runs all checks where the toolchain is: the
container.

`scripts/container-exec.sh` (roughly):

```bash
#!/usr/bin/env bash
set -euo pipefail

# Already inside the devcontainer: run in place.
if [ "${CHERRY_IN_CONTAINER:-}" = "1" ]; then
  exec "$@"
fi

# On the host: ensure the (fixed-name) devcontainer is running, then exec inside it.
container=cherry_devcontainer
if [ "$(docker inspect -f '{{.State.Running}}' "$container" 2>/dev/null || echo false)" != "true" ]; then
  echo "container-exec: starting $container …" >&2
  docker start "$container" >/dev/null
fi

exec docker exec -i -w /cherry "$container" "$@"
```

Then every `lefthook.yml` command routes through it instead of calling host mise. Two shapes:

### Shape A — keep lefthook granular (per-command wrapper)

Each command wraps the real command, so host lefthook keeps doing glob / staged-file
filtering and parallel execution; only execution moves.

```yaml
pre-commit:
  commands:
    spdx:
      glob: "*.{rs,ts,tsx,js,jsx,mjs,cjs,css,sql,toml,yml,yaml,sh,bash,html}"
      run: scripts/container-exec.sh bash -c 'mise run license:stamp -- {staged_files} && git add -- {staged_files}'
    fmt:
      glob: "*.rs"
      run: scripts/container-exec.sh mise exec -- cargo fmt --all -- --check
    actionlint:
      glob: ".github/workflows/*.{yml,yaml}"
      run: scripts/container-exec.sh mise exec -- actionlint {staged_files}
    check:
      glob: "*.{rs,toml,lock,ts,tsx,js,jsx,json,sql,yml,yaml,sh,astro,mdx,css}"
      run: scripts/container-exec.sh mise run dev:exec 'moon run :check :clippy --affected --status=staged'
```

- **Pro:** keeps lefthook's granularity and parallel commands; minimal change in intent.
- **Con:** `{staged_files}` quoting across the `docker exec` boundary needs care (spaces);
  the compound `spdx` command needs an explicit `bash -c`.

### Shape B — one container entrypoint

Fold the checks into a single mise task (e.g. `gate:precommit`: stamp+re-stage, `cargo fmt`,
`actionlint`, affected `moon run :check :clippy`) that computes staged files itself, and make
`lefthook.yml` a one-line dispatch:

```yaml
pre-commit:
  commands:
    gate:
      run: scripts/container-exec.sh mise run gate:precommit
```

- **Pro:** simplest and most robust; no quoting puzzles; one place to read the gate.
- **Con:** host lefthook becomes a thin shim and glob/staged-file logic moves into the task
  (lefthook no longer gates by file type).

## Tool updates and the lock

- Host never runs mise → `mise.lock` stays `linux-x64`/`linux-arm64` only. The earlier
  "should we add `macos-arm64`?" question disappears.
- `tools:update` remains the single lock-refreshing entry point, invoked inside the container
  (VS Code terminal, `dev:shell`, or `docker exec cherry_devcontainer mise run tools:update`).
- `postStartCommand` already runs `deps:install` in the container on every start.

## Open decisions

1. **Shape A (granular wrapper) or Shape B (single `gate:precommit` task)?**
2. **Keep host `lefthook` (install via Homebrew) or drop it entirely** and use a tracked
   `core.hooksPath` shim, so the host truly needs only `git` + `docker`?
3. **Reach the container via `docker exec` (docker only) or `devcontainer exec`**
   (auto-`up`, matches `dev:exec`; needs the Homebrew CLI)?
4. **When the container isn't running:** auto-`docker start`, auto-`devcontainer up`, or fail
   with a clear message (including when the container doesn't exist at all yet)?

## Validation checklist (once a shape is chosen)

- `docker exec cherry_devcontainer mise --version` resolves (confirms non-login `PATH`).
- `docker exec cherry_devcontainer mise exec -- actionlint --version` resolves tool shims.
- A host `git commit` touching a `.rs` file runs `spdx` + `fmt` + `actionlint` + `check` and
  passes; the `spdx` re-stage (`git add`) updates the host index through the bind mount.
- Staged paths containing spaces survive the dispatch boundary.
- Container stopped → wrapper starts it; container absent → clear guidance.
- `core.hooksPath`/`lefthook install` behaviour is deterministic on the host (no
  container-baked paths — fixes the `.git/hooks/pre-commit` smell above).
- `pnpm-lock`-only change skips `fmt`/`actionlint` per globs as today.

## Risks / trade-offs

- **Host commit now depends on Docker** being up and the container existing/startable. That's
  the explicit trade for an empty host.
- **Latency:** each host commit pays a `docker exec` round trip (fast when running), and a
  `docker start` when stopped.
- **Two environments to keep coherent:** the same `lefthook.yml` must behave correctly inside
  the container too (the wrapper's `CHERRY_IN_CONTAINER` passthrough handles this).
- **Not a CI change:** these checks are still dev-only until they're added to CI separately.

## References

- `.devcontainer/devcontainer.json` — fixed `--name=cherry_devcontainer`, `/cherry` bind
  mount, `CHERRY_IN_CONTAINER=1`, `postStartCommand`.
- `.devcontainer/Dockerfile` — `ENV PATH=/home/dev/.local/bin:$PATH`, `USER dev`.
- `lefthook.yml` — current pre-commit commands.
- `.mise.toml` — `dev:exec`, `tools:*`, `deps:*`, `[settings] lockfile_platforms`.
- `.git/hooks/pre-commit` (generated, untracked) — hardcoded container lefthook path.
