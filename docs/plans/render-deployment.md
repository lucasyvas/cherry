# Plan — Render free-tier preview and GHCR image releases

**Status:** in progress; release build tasks, local amd64 wrapper, and app Dockerfiles
implemented; Render Blueprint and runbooks pending.

## Goal

Deploy `cherry-server` and `cherry-web` together to Render from GHCR images, using one
Render Postgres instance and the existing Zitadel Cloud EU instance. Keep the local
devcontainer native arm64; run releases in a disposable linux/amd64 release container.

## Decisions

- Both apps release together from one clean Git commit. Both images use the same immutable
  tag, `sha-<short>`, derived from that commit for deploy hooks. A moving `:latest` alias is
  also pushed for the initial Blueprint image and Dashboard convenience, but is never used
  for release hooks. No version bump or Git tag.
- Render Oregon, free plan; Zitadel Cloud Free EU instance; default `*.zitadel.cloud`
  issuer and `onrender.com` URLs.
- One Render Postgres instance hosts both logical databases: `cherry` and `cherry_web`.
- Treat this as a free-tier preview: upgrade Render Postgres before its 30-day expiry.
- Configure Zitadel manually in Console; no Zitadel CLI or automation in the first pass.
- Keep release-only values in a gitignored root `.env.production`.
- Release tasks are ordered `release:login`, `release:build`, `release:images`,
  `release:migrate`, `release:seed`, then `release:deploy`. `release:deploy` is the single
  top-level entrypoint for deploys and runs login, build, images, migrate, and deploy hooks;
  `release:seed` is the explicit migrate + `cherry_web` bootstrap/load step. There is no
  `release:publish`.

## Free-tier guardrails

### Render free Postgres

- One instance per workspace, 1 GB storage.
- Expires 30 days after creation, with a 14-day upgrade grace period.
- No backups or point-in-time recovery; use optional manual `pg_dump`.
- No managed connection pooling.
- Host both `cherry` and `cherry_web` on this instance and document the upgrade deadline.

### Render free web services

- Free web services support image-backed deploys and HTTP health checks.
- No pre-deploy commands, one-off jobs, shell access, scaling, or private inbound traffic.
- Web services can reach Postgres on its internal host, but free web services cannot
  receive private network traffic. `cherry-web` therefore calls `cherry-server` via its
  public HTTPS URL.
- Idle services spin down after 15 minutes and take about a minute to cold-start.
- Both services share 750 free instance hours per month. Do not add keep-warm pings.
- Health checks use `/health`; both services bind `0.0.0.0:10000`, matching Render's
  default web port.
- No Render pre-deploy command: migrations run from the local release flow before the
  deploy hooks are triggered.

### Zitadel Cloud Free

- 100 daily active users; unlimited users, organizations, and service accounts.
- No custom domain, so the default Zitadel issuer stays in use.
- The existing EU identity instance with Render Oregon adds cross-region latency for
  login and provisioning only. Keep the Zitadel instance in the EU.

## Local linux/amd64 release build

`devcontainer build` supports `--platform`; `devcontainer up` does not. Forcing the daily
devcontainer to amd64 would require a prebuilt-image workaround, would run all local
editing and tooling through QEMU, and would mix dependency architectures unless every
cache is isolated. Instead, keep the daily devcontainer native arm64 and make only the
release build amd64.

The release build is a just-in-time rebuild at the release SHA, not a cross-compile and
not a reuse of arm64 artifacts. The steps are:

1. **Build/cache the release builder image.** Use the existing `.devcontainer/` Dockerfile
   and features with the devcontainer CLI targeting `linux/amd64`; cache the resulting
   image locally under a release-specific name. This is the same toolchain image used for
   development, just built for the release architecture.
2. **Create a disposable release worktree.** After the clean-tree check, create a detached
   worktree of `HEAD` under `.build/amd64/worktree`, preserving `.git` for Moon. It does
   not share the main checkout's `node_modules`, Cargo target, Moon cache, or ignored env
   files. `.env`/`.env.production` are not present in this tree; public build values arrive as
   environment variables. The worktree is removed when the build finishes, even on
   failure.
3. **Run a disposable release container.** Start the cached builder image with
   `docker run --rm --init --platform linux/amd64`, mounting the worktree at `/cherry`.
   Run as the image's `dev` user. No Docker socket is needed inside the build container;
   image builds happen in the separate image step.
4. **Install and build inside that container.** Run `mise trust`, install dependencies
   with the frozen lockfile, then run the Moon release tasks. All amd64 dependencies,
   Cargo target output, and intermediate artifacts stay inside the worktree and are
   discarded with it, so nothing architecture-specific touches the main checkout. The
   worktree is trashed after every release; there is no incremental local cache for now.
5. **Publish artifacts to the host build directory.** The server artifact and the
   self-contained web runtime are produced under the worktree's `.build/release`, copied
   to host `.build/release/cherry-server` and `.build/release/cherry-web`, and the
   worktree is removed. Those directories are the Docker build contexts for the app-local
   distroless Dockerfiles.
6. **Keep the local fork isolated.** `release:build` invokes
   `.devcontainer/release.sh`, which owns the clean-tree/env guards and the build. On
   amd64 hosts, the direct branch runs `mise trust`, `pnpm install`, and the Moon
   release tasks on the clean checkout. The local arm64 worktree/container functions
   are fenced by markers in the script and can be deleted when native amd64 builds
   replace them. The script still refuses to run inside the arm64 devcontainer.

The main implementation risks to validate first are that `devcontainer build --platform
linux/amd64` produces a directly runnable image (including features), that Moon works in
the worktree, and that bind-mounted files have expected ownership on Docker Desktop.
Every local release build reinstalls and recompiles from scratch inside emulation; the
builder image itself is still cached by Docker.

### Build outputs

- `cherry-server`: `cargo build --release` with default features. The only default feature
  is `openapi`, so remove `--no-default-features` from the release build to include
  `/api/docs` and the OpenAPI routes. No feature split is needed.
- `cherry-web`: Astro build plus a self-contained production dependency tree via
  `pnpm --filter cherry-web deploy --prod --cpu x64 --os linux --libc glibc`, then copy
  `dist` into the deploy directory because it is a gitignored build output. The explicit
  target platform keeps production optional dependencies correct. Built workspace SDK
  dependencies are included in the deploy tree.
- Production public web values (OIDC issuer, client ID, redirect URLs, empty same-origin
  API base) come from `.env.production` and are passed as environment variables to the release
  container. The clean checkout has no local `apps/cherry-web/.env`, so localhost values
  cannot leak into the artifact.

### Container images

- `apps/cherry-server/Dockerfile`: `gcr.io/distroless/cc-debian13:nonroot`, copying only
  the release binary. Entrypoint accepts `migrate up` for the migration task.
- `apps/cherry-web/Dockerfile`: `gcr.io/distroless/nodejs26-debian13:nonroot`, copying the
  Astro standalone output and production dependencies.
- Both run as non-root and contain no shell, package manager, or build tools.
- Images are built with Docker buildx for `linux/amd64` and pushed as both
  `ghcr.io/<owner>/<app>:sha-<short>` (immutable, used by release hooks) and
  `ghcr.io/<owner>/<app>:latest` (moving bootstrap/Dashboard alias).

## Release tasks and `.env.production`

Prerequisite: host-installed `gh` via Homebrew; it is not a mise/devcontainer tool. GHCR
login uses `gh` credentials with `write:packages`/`read:packages`; credentials are never
committed.

- `release:login`: authenticate `gh` if needed and log Docker in to GHCR using the `gh`
  token. It is the first step of the deploy flow, matching the `npm:login` pattern, and
  skips interactive login when `GH_TOKEN`/existing auth is available.
- `release:build`: clean-tree guard, disposable amd64 worktree and builder container
  (local-only wrapper), server and web release artifacts in host `.build/release`. Also
  refuses to run inside the arm64 devcontainer; on amd64 it runs directly with no
  worktree wrapper.
- `release:images`: build and push both `linux/amd64` images with the same immutable
  `sha-<short>` tag plus `:latest`. Deploy hooks never use `:latest`.
- `release:migrate`: run the published server image as `migrate up` against Render's
  external Postgres URL, passing only the admin connection variables. It sets the admin RLS
  session scope via `PGOPTIONS` so non-superuser managed Postgres admins can run FORCE-RLS
  migrations. This runs before either service is deployed.
- `release:seed`: run `release:migrate`, then execute the project-owned
  `apps/cherry-web/scripts/provision-db.sh` in a `postgres:19-alpine` client container
  against Render's external admin host to idempotently create/update the `cherry_web`
  role/database and grants, then run `apps/cherry-web/scripts/load-demo-data.sh --if-empty`
  against the external host with `cherry_web` credentials. The SQL and load policy live in
  the project scripts; mise supplies only Docker, external connection env, and ordering.
- `release:deploy`: the top-level command. It first requires a clean `git status`, then
  runs login, build, images, and migration in order, and finally triggers both Render
  deploy hooks with the immutable SHA image URLs. Deploying the two services is the last
  step. It does not reseed web data; call `release:seed` explicitly for bootstrap.

Tasks are defined in pipeline order, and partial tasks remain individually callable.
`release:deploy` orchestrates sequentially rather than relying on parallel task
dependencies. Both services are triggered with the same SHA, but traffic cutover is not
atomic; migrations must remain backward-compatible with the running version. Rollback
uses a previously pushed SHA image.

`.env.production` is a gitignored root file (`.gitignore` blocks `*.env.*` and allows only
`.env.example`). It holds production values: public web build values, Render deploy hook
URLs, external admin Postgres details for migration/seeding, the `CHERRY_WEB_DATABASE_*`
component values shared with the Render web service, and the server `CHERRY_ENCRYPTION_KEY`
shared with the Render server service. `.env.example` is the single env schema: its common
block lists keys shared across local, release, and Render; its local-only block lists local
tooling values; and its deploy-only block documents the `.env.production` / Render values
commented out. Runtime secrets remain in Render except the explicitly managed encryption
key, which is mirrored in `.env.production` and set manually on the server service. The
build container receives only the public build values; migration/seed containers receive
only the DB/admin values; the whole file is never mounted into an image context.

## Render Blueprint and image bootstrap

Render Blueprints are Git-backed. The Render CLI can validate a local YAML file, but its
`blueprints create/plan/approve` commands read the Blueprint from a pushed Git branch;
there is no command that applies a locally generated Blueprint YAML. A commit also
cannot contain its own SHA as an image tag. Therefore generating a Blueprint locally at
release time and executing it is not a supported flow.

No bootstrap tag and no Render CLI are needed. Use a one-time setup commit:

1. Build and push images for the first release (both `sha-<short>` and `:latest`).
2. Commit `render.yaml` whose image URLs reference `ghcr.io/<owner>/<app>:latest`, then
   push it. The initial deployment uses that tag instead of a dead SHA that will never
   move forward.
3. Create the Blueprint from that commit, set the `sync: false` server values from
   `.env.production` (including `CHERRY_ENCRYPTION_KEY`), and disable auto-sync.
4. Every later release uses `release:deploy` and passes the current immutable SHA in the
   deploy hook `imgURL`. Render requires hook URLs to match the configured image URL
   except for the tag/digest, so `:latest` and `:sha-<short>` share the same repository
   URL and are interchangeable there.

`release:images` updates `:latest` on every successful image push, so the configured
service image is not stale if someone uses Dashboard deployment. Release hooks remain the
canonical path because they pin the exact SHA and because `:latest` can move before
migration or deploy hooks complete.

Creating the services directly through the Render CLI/API is the alternative if a
Git-backed Blueprint is unwanted, but it adds a Render API key, another tool, and a
duplicated service configuration. It is not needed for the minimal plan.

`render.yaml` defines one free Postgres in Oregon and the two free image-backed services
in Oregon, with `/health` checks and `autoDeployTrigger: off`. Deploy hooks with `imgURL`
override the image for that deploy only; Render's service setting keeps its configured
`:latest` image. Always release through `release:deploy` for migration ordering and exact
SHA pinning, not Dashboard "Deploy latest".

### Server runtime configuration

- `CHERRY_HOST=0.0.0.0`, `CHERRY_PORT=10000`.
- Internal Render Postgres connection for the runtime `cherry` role.
- `CHERRY_ENCRYPTION_KEY` explicitly managed in `.env.production` and set manually on the
  Render server service (`sync: false`) so the Blueprint never generates or rotates it.
- Zitadel issuer, API URL, JWKS URL, audience/project ID, admin subject.
- Optional server AI env vars are not required: rendering resolves the app's bound model.
- Migration admin credentials are supplied only to the local migration container.

### Web runtime configuration

- `HOST=0.0.0.0` and the Render web port.
- `CHERRY_WEB_API_URL` set to the server's public `https://...onrender.com` URL.
- `CHERRY_WEB_DATABASE_HOST/PORT/NAME/USERNAME/PASSWORD` pointing at `cherry_web` on the
  internal Postgres host. The web runtime builds the Postgres URL from these components;
  the same component contract is used locally and by `release:seed`.
- `CHERRY_WEB_ZITADEL_API_URL` pointing at the EU Zitadel instance.
- `CHERRY_WEB_ZITADEL_PROVISIONING_TOKEN` for the dedicated service account.
- Browser-facing OIDC values are baked into the web build, not read at runtime.

### Database bootstrap

- Run `release:seed` (which runs `release:migrate`) to create/update the second logical
  database and role `cherry_web` on the same Render Postgres instance, grant schema
  privileges, and load `fixtures/demo/data.sql`.
- `release:migrate` creates the `cherry` schema, `cherry` role, RLS, and extensions; local
  Compose seed tasks are not run against production.
- Validate early that Render's free Postgres admin role can create the required role,
  database, extension, and RLS objects. If it cannot, adjust the migration/bootstrap
  approach before deploying services.

## Zitadel Cloud setup

Manual one-time Console setup, documented in the repo:

- Confirm the EU issuer URL, JWKS URL, and project ID.
- Configure one OIDC User Agent application:
  - Authorization Code + PKCE.
  - Redirect URI: `https://<web-service>.onrender.com/auth/callback`.
  - Post-logout redirect URI: `https://<web-service>.onrender.com/`.
  - Development mode disabled.
  - JWT access tokens.
  - Allowed web origin configured if the Console requires it for browser token exchange.
- Create/identify an admin human user and use its subject as
  `CHERRY_AUTH_ADMIN_SUBJECT`.
- Create a dedicated service account and PAT for web runtime credential provisioning.
  Start with the least-privilege organization user-management role and verify it can
  create machine users and issue secrets; broaden only if the Zitadel API requires it.
- Leave local `auth-bootstrap.sh` and `register-oidc-app.ts` as local-only tooling.

## First-release sequence

1. Commit the release tooling, app build outputs, Dockerfiles, and docs.
2. Build and push the first SHA images.
3. Commit `render.yaml` referencing the `:latest` image URLs; create and approve the
   Blueprint with `sync: false` env values; disable auto-sync.
4. Run `release:seed` to migrate and create/load `cherry_web` (or `release:migrate` if the
   web database was already bootstrapped), then trigger the real deploy.
5. Configure the Zitadel EU project/app/service account using the final web URL.
6. Ensure the web artifact was built with the final OIDC public values.
7. Run `release:deploy` from the clean release commit; verify health, cold start, login,
   credential provisioning, and demo flows.
8. Record the 30-day Postgres upgrade deadline and manual backup/upgrade runbook.

## Acceptance checks

- `release:deploy` refuses a dirty worktree, logs in, builds, pushes, migrates, and
  deploys both services in order.
- Release artifacts are `linux/amd64` and come from a disposable worktree of the clean
  committed release SHA; the worktree is removed after the build.
- Both images are distroless, run as non-root, contain no shell, and start with `/health`.
- `/api/docs` is present in the deployed server.
- `release:migrate` succeeds on the Render free Postgres instance and admin credentials
  are absent from runtime services.
- `release:seed` creates/updates `cherry_web`, loads `data.sql`, and is safe to rerun
  (skips the data load once the schema exists).
- Both services report healthy after a cold start; login returns to the web URL;
  credential provisioning works with the service-account PAT.
- The runtime server uses the non-superuser `cherry` role with RLS enforced.
- No localhost URLs, local `.env` values, or dev secrets appear in the production web
  artifact.
- Free-tier constraints are documented: Postgres upgrade before day 30, Zitadel limits
  (100 DAU, no custom domain), no keep-warm pings, and expected cold starts.

## Main files to change

- `.mise.toml`, `mise.lock`: ordered `release:*` tasks; host `gh` comes from Homebrew,
  not mise.
- `.gitignore`: ignore `*.env.*` with an explicit `!.env.example` allowlist;
  `.build/` is already ignored.
- `.devcontainer/release.sh`: release build script; its local arm64 worktree/amd64
  section is marked as safe to delete when native amd64 builds replace it.
- `apps/cherry-server/moon.yml`, `apps/cherry-server/Dockerfile`.
- `apps/cherry-web/moon.yml`, `apps/cherry-web/Dockerfile`.
- New `render.yaml` (committed in the one-time setup step with `:latest` image URLs).
- `README.md` / `AGENTS.md`: release workflow, free-tier constraints, Zitadel Console
  runbook.
- This plan, superseded by the operating notes once implemented.

## Non-goals

- No Render Git builds or PR preview environments in the first pass; deploy from GHCR
  images.
- No Zitadel CLI or API automation in the first pass.
- No forced amd64 daily devcontainer; only the release build is amd64 locally.
- No semver Git tags or version bumps for apps; release hooks use Git SHA image tags only.
  `:latest` is only a moving bootstrap/Dashboard alias, not a release pin.
