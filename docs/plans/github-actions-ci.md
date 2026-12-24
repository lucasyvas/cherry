# Plan — GitHub Actions CI

**Status:** designed and previously implemented in `.github/workflows/ci.yml`. The workflow
has been **removed from the tree** and preserved here so it can be recreated; re-adding it
means restoring the file verbatim (below) and nothing else.

## Goal

Run the gated suite in CI inside the **same dev container** local development uses, without
rebuilding it per job: pre-build the image (Dockerfile + features + the baked toolchain) in
one job, push it to GHCR, then run `test:all --lcov` inside it in a second job.

## Design

### `image` — build and push the dev container

- Builds `.devcontainer/` with `devcontainers/ci@v0.3` (`platform: linux/amd64`).
- Uses the **`docker-container` buildx driver** (`docker/setup-buildx-action@v3`): the
  devcontainer CLI builds with the **OCI exporter**, which the default `docker` driver does
  not support.
- Tags the image `sha-<hash>`, where the hash covers `.devcontainer/**` + `.mise.toml` +
  `mise.lock`. A content hash is a stable label for a given image while staying distinct per
  revision — and a tool bump recorded in `mise.lock` invalidates it.
- **Probes GHCR first** (`docker buildx imagetools inspect`) and **skips the build entirely**
  when the tag already exists; a `:buildcache` tag carries the registry build cache for the
  apt + toolchain layers when it does rebuild.
- Pushes to GHCR. **Fork PRs are skipped** — a read-only `GITHUB_TOKEN` can neither push nor
  read a private GHCR package. (`devcontainers/ci` pushes from its post step, so the tag
  reaches the registry only once the job finishes — hence the `gate` job `needs` it and reads
  the ref from an output, not from a digest.)

### `gate` — run the gated suite in that image

- `container:` pinned to the content tag, running as the image's `dev` user.
- `container:` cannot read `devcontainer.json`, so the job re-applies only what it drops:
  - the tool-home env (`CARGO_HOME`, `RUSTUP_HOME`, `MISE_DATA_DIR`, `XDG_DATA_HOME`) so the
    cache paths stay stable, plus `CI=true` (which makes the datastore `*:up` tasks no-ops);
  - **derives `containerEnv` from `.devcontainer/devcontainer.json` at run time** (`jq` →
    `$GITHUB_ENV`), the same way it overrides `.env` locally (the database hosts among them);
  - **materializes `.env` from `.env.example`** (`.env` is gitignored).
- **Datastores come from GitHub `services:`** (two `postgres:19-alpine`); no Docker socket
  exists in a `container:` job, and a service name is its hostname, so `containerEnv`'s DB
  hosts resolve unchanged.
- Caches only what the image doesn't bake: app deps (cargo registry/git, pnpm) and the build
  tree.
- Runs `mise trust` → `mise run deps:install` → `mise run test:all --lcov`, then uploads
  `target/llvm-cov/lcov.info`.

## Known limitations

- **Runner disk.** GitHub-hosted `ubuntu-latest` gives ~14 GB of free disk regardless of
  repo visibility (private: 2 vCPU / 8 GB, public: 4 vCPU / 16 GB). A cold build plus an
  instrumented test tree is tight, and disk-freeing actions don't work in a `container:` job
  (steps run inside the container). Larger runners are paid and org/enterprise-only. A future
  option is building the release image on a host runner, or self-hosting.
- **External fork PRs are skipped** (see above).

## Recreation

The workflow, verbatim:

```yaml
# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later

name: CI

on:
  push:
    branches: [main]
  pull_request:

concurrency:
  group: ci-${{ github.workflow }}-${{ github.ref }}
  cancel-in-progress: true

permissions:
  contents: read

jobs:
  # Pre-build the dev container (Dockerfile + features) and push it, so the gate job runs
  # inside the exact environment local development uses without rebuilding it per job.
  image:
    name: Build devcontainer image
    # A fork PR gets a read-only token, which can neither push nor read a private GHCR
    # package, so skip forks cleanly instead of failing the run.
    if: github.event_name == 'push' || github.event.pull_request.head.repo.full_name == github.repository
    runs-on: ubuntu-latest
    permissions:
      contents: read
      packages: write
    outputs:
      ref: ${{ steps.meta.outputs.ref }}
    steps:
      - uses: actions/checkout@v4

      # The devcontainer CLI builds with the OCI exporter, which the default docker
      # driver does not support; the docker-container driver does.
      - name: Set up Docker Buildx
        uses: docker/setup-buildx-action@v3

      # The tag hashes the devcontainer config plus the toolchain manifest and lock, so it
      # is a stable label for a given image while remaining distinct per revision (and a
      # tool bump recorded in mise.lock invalidates it).
      - name: Derive image reference and tag
        id: meta
        run: |
          image="ghcr.io/${GITHUB_REPOSITORY,,}/devcontainer"
          tag="sha-$( { find .devcontainer -type f; printf '%s\n' .mise.toml mise.lock; } | LC_ALL=C sort | xargs sha256sum | sha256sum | cut -c1-16)"
          {
            echo "image=$image"
            echo "tag=$tag"
            echo "ref=$image:$tag"
          } >> "$GITHUB_OUTPUT"

      - name: Log in to GHCR
        uses: docker/login-action@v3
        with:
          registry: ghcr.io
          username: ${{ github.actor }}
          password: ${{ secrets.GITHUB_TOKEN }}

      # A content-hash tag makes the image reusable: when it already exists, the gate can
      # pull it and the (apt + toolchain) build is skipped entirely.
      - name: Check for an existing image
        id: probe
        run: |
          if docker buildx imagetools inspect "${{ steps.meta.outputs.ref }}" >/dev/null 2>&1; then
            echo "exists=true" >> "$GITHUB_OUTPUT"
          else
            echo "exists=false" >> "$GITHUB_OUTPUT"
          fi

      - name: Build and push the devcontainer image
        if: steps.probe.outputs.exists != 'true'
        uses: devcontainers/ci@v0.3
        with:
          imageName: ${{ steps.meta.outputs.image }}
          imageTag: ${{ steps.meta.outputs.tag }}
          platform: linux/amd64
          push: always
          cacheFrom: ${{ steps.meta.outputs.image }}:buildcache
          cacheTo: ${{ steps.meta.outputs.image }}:buildcache

  # Run the gated suite inside that image. `container:` carries the image and the Docker
  # CLI, but not devcontainer.json's runtime configuration, so the pieces it needs are
  # re-applied below and the rest is derived from devcontainer.json at run time.
  gate:
    name: Test with coverage
    needs: image
    if: github.event_name == 'push' || github.event.pull_request.head.repo.full_name == github.repository
    runs-on: ubuntu-latest
    permissions:
      contents: read
      packages: read
    container:
      image: ${{ needs.image.outputs.ref }}
      credentials:
        username: ${{ github.actor }}
        password: ${{ secrets.GITHUB_TOKEN }}
      # The runner mounts its own Node for JavaScript actions, so actions/cache needs no
      # node in the image; pin the tool homes so the cache paths below stay stable. CI is
      # set explicitly because the datastore `*:up` tasks key off it to skip compose.
      env:
        CI: "true"
        CARGO_HOME: /home/dev/.cargo
        RUSTUP_HOME: /home/dev/.rustup
        MISE_DATA_DIR: /home/dev/.local/share/mise
        XDG_DATA_HOME: /home/dev/.local/share
        CHERRY_AI_API_KEY: ci-not-used
    # The runner provides the datastores here; their names are their hostnames, so the
    # database hosts in containerEnv resolve unchanged. No Docker socket is needed.
    services:
      cherry-pg:
        image: postgres:19-alpine
        env:
          POSTGRES_USER: postgres
          POSTGRES_PASSWORD: postgres
          POSTGRES_DB: cherry
        options: >-
          --health-cmd "pg_isready -U postgres"
          --health-interval 10s
          --health-timeout 5s
          --health-retries 5
      cherry-docs-pg:
        image: postgres:19-alpine
        env:
          POSTGRES_USER: postgres
          POSTGRES_PASSWORD: postgres
          POSTGRES_DB: cherry_docs
        options: >-
          --health-cmd "pg_isready -U postgres"
          --health-interval 10s
          --health-timeout 5s
          --health-retries 5
    defaults:
      run:
        shell: bash
    steps:
      - uses: actions/checkout@v4

      # The toolchain is baked into the image, so only the app dependency caches and the
      # build tree are restored here.
      - name: Cache app dependencies
        uses: actions/cache@v4
        with:
          path: |
            /home/dev/.cargo/registry
            /home/dev/.cargo/git
            /home/dev/.local/share/pnpm
          key: appdeps-${{ runner.os }}-${{ hashFiles('Cargo.lock', 'pnpm-lock.yaml') }}
          restore-keys: |
            appdeps-${{ runner.os }}-

      - name: Cache build output
        uses: actions/cache@v4
        with:
          path: target
          key: target-${{ runner.os }}-${{ hashFiles('Cargo.lock') }}
          restore-keys: |
            target-${{ runner.os }}-

      # `.env` is gitignored, and `container:` cannot replay containerEnv, so materialize
      # the app config from .env.example and re-export containerEnv into later steps the
      # same way it overrides .env locally (the database host overrides among them).
      - name: Materialize the CI environment
        run: |
          cp .env.example .env
          jq -r '.containerEnv // {} | to_entries[] | "\(.key)=\(.value)"' .devcontainer/devcontainer.json >> "$GITHUB_ENV"

      - name: Trust the mise config
        run: mise trust

      - name: Install dependencies
        run: mise run deps:install

      - name: Run the gated test suite
        run: mise run test:all --lcov

      - name: Upload coverage
        if: always()
        uses: actions/upload-artifact@v4
        with:
          name: coverage-lcov
          path: target/llvm-cov/lcov.info
          if-no-files-found: ignore
```

## References

- `.devcontainer/Dockerfile`, `.devcontainer/devcontainer.json` — the image and its runtime
  config.
- `.mise.toml` — `deps:install`, `test:all`, and the datastore `*:up` CI guards.
- `mise.lock` — part of the image tag hash.
