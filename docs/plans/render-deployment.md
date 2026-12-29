# Plan — Render deployment blueprint and GHCR image publishing

**Status:** proposed; not started.

## Goal

Deploy the server and web app on Render using prebuilt images from GHCR. Render is only the
deployment target, not CI: build/test/publish tasks stay in mise so they can later run on a
hosted CI runner unchanged.

## Current state

- No app Dockerfiles and no `render.yaml`; local stack runs through compose/devcontainer.
- `gh` is not in the mise toolchain; there is no GHCR login/build/push task.
- The server has a `/health` endpoint and a release build task; the docs site has a build
  task but no container target.
- The separate CI plan covers a devcontainer gate, not production images.

## Design

### Tooling and local tasks

- Add the GitHub CLI to `.mise.toml` (verify the aqua/mise backend name) and update
  `mise.lock`.
- Add image tasks under mise, e.g. `docker:build`, `docker:push`, `release:images`, with
  buildx and explicit `linux/amd64` for Render. Authenticate to GHCR using `gh auth token` (or
  `GH_TOKEN`), never committing credentials.
- Tags should be immutable (`sha-<short>` or release tag); avoid making production depend on
  a floating `latest`. Keep the task callable from a future hosted CI job.

### Container artifacts

- Use multi-stage Dockerfiles with **Google distroless** final runtime stages:
  - `cherry-server` (Rust): a distroless **cc** image (e.g. `gcr.io/distroless/cc-debian*`)
    is the preferred final stage. Copy only the release binary and required runtime files;
    run as the image's non-root user; map Render's expected port to `CHERRY_PORT`; expose
    `/health`.
  - `cherry-web` (Node): use a distroless **Node.js** image (e.g.
    `gcr.io/distroless/nodejs*-debian*` matching our Node major) running the Astro Node
    standalone server (`dist/server/entry.mjs`). Starlight docs pages are prerendered, while
    `/api/demo`, `/api/credentials`, `/v1/*`, `/api/docs`, and `/health` run on-demand. Serve
    on Render's port; `/health` is the web HTTP check. Browser-safe values (same-origin API
    base, OIDC issuer/client/redirect URIs) are baked at build time per environment; remove
    local defaults from production builds. Server-only runtime env is read from the process
    environment: upstream Cherry API URL, server-only `CHERRY_WEB_DATABASE_URL`, and the
    Zitadel Management API provisioning URL/token.
- Distroless has no shell, package manager, or `curl`; health checks must use Render's HTTP
  check (`/health`), and runtime config must come from env/files, not entrypoint scripts
  that shell out. Verify the `cc` image includes/copies the native-tls/OpenSSL libraries and
  CA certificates the Rust binary needs at runtime.

### Build-stage reuse (exploratory)

- Prefer the **devcontainer as the single build environment** for every app artifact:
  compile Rust and web outputs in a shared builder stage/image, then `COPY --from=...` only
  the results into the distroless runtime stages. Avoid maintaining separate Rust and Node
  toolchain Dockerfiles if the devcontainer image can be reused or published to GHCR and
  cached by toolchain hash.
- Explore practicality, since the devcontainer currently includes Docker CLI/Postgres
  client/features and dev-only setup, and is built through the devcontainer CLI rather than
  a plain multi-stage Dockerfile:
  - extract a shared toolchain base/target or publish the devcontainer image and use it as
    the builder base;
  - build for `linux/amd64` even on arm64 hosts;
  - align Debian/glibc versions between builder and distroless (the devcontainer is Debian
    trixie; confirm the matching distroless release or align the builder base so the
    binary's glibc requirement is met);
  - copy only mise/toolchain plus the workspace inputs needed for the build.
- If sharing the whole devcontainer proves impractical, allow a small shared builder base
  or repeated stages, and record the tradeoff rather than keeping repo builds and the
  devcontainer permanently out of sync.
- Document which image is produced per app and keep `.dockerignore` tight so builds do not
  ship `node_modules`, `target`, `.env`, or `.tmp`.

### Render Blueprint

- Add root `render.yaml` with image-backed web services (`runtime: image`,
  `image.url: ghcr.io/<owner>/cherry-server:<tag>` and `.../cherry-web:<tag>`); private
  packages use Render registry credentials. Note that `autoDeployTrigger` has no effect for
  prebuilt images, so choose a deploy trigger: Render deploy hook/API after push, or a manual
  image deploy.
- Server env vars (`sync: false` for secrets): database connection/admin migration vars,
  `CHERRY_ENCRYPTION_KEY`, AI provider base URL/key/model, auth issuer/JWKS/audience/admin
  subject. Decide whether Render Postgres (verify supported major version and RLS setup) or
  an external Postgres instance is used.
- Migrations/bootstrap: run `cherry-core` migrations against the production DB before the
  new server serves traffic (via Render pre-deploy command if supported for image services,
  or a one-off job), and keep admin migration credentials separate from the runtime app
  role. Do not seed demo tenant-zero fixtures in production.
- Auth: point production `CHERRY_AUTH_*` at the hosted Zitadel instance and update its
  redirect/redirect-post-logout URLs for the web origin.
- Web env/config: production same-origin API base, OIDC client id/issuer/redirect URIs,
  and remove local defaults (`127.0.0.1`) from production builds. Server-only runtime env:
  `CHERRY_WEB_API_URL`, `CHERRY_WEB_DATABASE_URL` (server-only operator demo DB),
  `CHERRY_WEB_ZITADEL_API_URL`, and `CHERRY_WEB_ZITADEL_PROVISIONING_TOKEN` (dedicated
  least-privilege service account, never a root PAT or `PUBLIC_*`). Hosted OIDC redirect and
  post-logout URIs point at the web origin; production uses Zitadel Cloud provisioning owned
  by `cherry-web` and never runs demo seeding. Demo data/role bootstrap is out-of-band; no
  client secret, demo DB URL, or provisioning identity is ever sent to the browser.

### Non-goals

- No Render-hosted CI, no Render builds from the Git repo, and no PR preview environments in
  the first pass. Hosted CI later calls the same mise tasks to build/push images.

## Acceptance

- Local mise tasks build linux/amd64 server and web images and push them to GHCR using the
  GitHub CLI login.
- Final images use distroless `cc` (server) and Node.js (web) runtime stages with no build
  toolchains or shells; the build-stage reuse decision (devcontainer vs shared builder
  base) is documented.
- `render.yaml` validates and defines both services, required env vars, health checks, and
  the database strategy.
- A deployed release can migrate the DB, pass `/health`, serve docs/playground, and complete
  sign-in/credential onboarding against production configuration.
