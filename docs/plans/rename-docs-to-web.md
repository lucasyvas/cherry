# Plan — Rename cherry-docs to cherry-web and add self-serve onboarding

**Status:** rename in progress; onboarding and credentials not started.

## Goal

Rename the Astro app from `cherry-docs` to `cherry-web` because it is both the product
documentation site and the authenticated web surface where a new user bootstraps access:
create an organization and manage org-scoped API/client credentials with rotation.

Today a new user has no self-serve way to create an organization or obtain credentials,
so deployment has no usable onboarding path.

## Rename

- Move `apps/cherry-docs` → `apps/cherry-web`; package name `cherry-docs` → `cherry-web`.
- Update every reference in the repo:
  - `pnpm-workspace.yaml`, moon project/task references (`cherry-docs:dev`,
    `cherry-ui` checks, `cherry-docs:clean` in `.mise.toml`, test/stack task edges).
  - `docker-compose.yml` service/volume names (`cherry-docs-pg` → `cherry-web-pg`,
    `cherry-docs-pg-data` → `cherry-web-pg-data`) and profiles (`cherry-deps` → `cherry`,
    `docs-deps` → `cherry-web`, `docs-db` → `cherry-web-db`), noting local resets are
    required for renamed volumes. `cherry-web-db` remains a standalone slice because
    `db:seed` and `dev:up` boot the demo datastore without the auth stack.
  - `.env` paths (`apps/cherry-web/.env`), `scripts/register-oidc-app.ts`, docs fixtures,
    `astro.config.ts` edit links, `.gitignore`/README/AGENTS references.
  - Browser storage keys (`cherry-docs:auth:*`) and task/script comments; changing the auth
    key signs existing local sessions out, which is fine pre-launch.
- Keep the docs content rule: `apps/cherry-web/src/content/docs/**` remains product-only;
  repo setup/implementation notes stay in README/AGENTS.

## Onboarding and credentials page

- Add an authenticated page (e.g. `/account`, inside the Starlight content tree as an MDX
  page with a client-only React island like the playground; only `/auth/callback` needs to
  stay standalone) reusing the existing OIDC Authorization Code + PKCE flow in
  `src/lib/auth.ts`:
  1. Signed-out: explain and start sign-in.
  2. Signed-in without an org: create an organization (name input; show created org id).
  3. Signed-in with an org: list/create/rotate/revoke org-scoped credentials.
- Credentials UI: name, prefix/last-4, scopes, created/last-used, revoke; secret shown
  once on creation and on rotation. Rotation should issue a replacement and let the user
  revoke the old credential (or provide an overlap/`revoke old` action).
- Server/API work to design before the page:
  - Self-serve org creation for a verified principal: current
    `POST /v1/organizations` uses `AdminContext`, so add a user-scoped onboarding path (or
    dedicated endpoint) that creates the org and grants the creator owner scopes. Keep
    admin-only list/delete behavior intact.
  - Decide credential model: Cherry-issued API tokens stored hashed (shown once, prefix,
    org + scopes, expiry/rotation/revocation) versus OIDC/Zitadel client credentials.
    Existing bearer verification maps a verified `sub` to a principal, so token support or
    OIDC provisioning needs an explicit design.
  - Audit fields and RLS/ownership rules for credential rows; never return secret values
    after issuance.
- Add links from Getting Started and the playground to the account page. Docs may describe
  the user workflow as product docs, but setup commands remain out of docs pages.

## Open questions

- Profile/volume names settled: `cherry`, `cherry-web`, `cherry-web-db`; `cherry-web-pg`
  and `cherry-web-pg-data`. Public page path still open (`/account` vs `/app`).
- Are credentials API tokens or OIDC client credentials, and what is the initial scope set?
- Can any verified account create an org, or is org creation gated by invitation/approval?

## Acceptance

- No stale `cherry-docs` references outside historical plans and migration notes.
- Existing docs + playground still run; OIDC callback works at the renamed origin/path.
- A signed-in user can create an org, receive scoped credentials once, and rotate/revoke
  them without admin intervention or committed secrets.
