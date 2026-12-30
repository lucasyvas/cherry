# Cherry — Agent Notes

- Server-driven UI compiler: a model turns an intent into a validated A2UI v1.0 surface by
  querying an org's database through tools.
- Self-hosted, multi-tenant B2B OSS. `cherry-web` is the web app (product documentation +
  playground + account) and reference consumer, talking to the server over HTTP. It owns the
  external auth-provider integration (Zitadel OIDC login, machine-user credentials) and demo
  provisioning; `cherry-core`/`cherry-server` stay provider-generic.
- The code is the source of truth; below are invariants and non-obvious conventions.

## Workspace

| Package | Kind | Role |
|---|---|---|
| `cherry-a2ui` | lib | A2UI v1.0 contract: catalog validation, flat `SurfaceLayout`, `RenderedSurface` materialization, `createSurface`, output schema, `catalog validate` CLI |
| `cherry-ai` | lib | OpenAI-compatible provider facade: tools, stop conditions, schema-emulated structured output |
| `cherry-render` | lib | Intent → surface agent loop and `materialize` |
| `cherry-core` | lib + CLI | Shared app layer: domains, services, RLS/scoped transactions, secrets, config, migrations; stops at the service layer (no routers) |
| `cherry-server` | bin | Axum v1 API, envelope, extractors, composition root, optional OpenAPI/Scalar docs |
| `cherry-sdk-js` | pkg | Framework-agnostic TypeScript HTTP client returning materialized surfaces |
| `cherry-sdk-react` | pkg | React host over `@a2ui/react`; builds a per-surface `MessageProcessor`, sends one `createSurface`, bridges `cherry.reloadView` |
| `cherry-web` | app | Astro/Starlight web app (Node standalone server): product documentation + playground + account/onboarding, shared demo recipe, credential provisioning, and the reference shadcn catalog under `src/ui` |

```
cherry-server  → {cherry-render, cherry-core}
cherry-core    → {cherry-render, cherry-a2ui}
cherry-render  → {cherry-ai, cherry-a2ui}
cherry-ai      → reqwest (OpenAI-compatible chat completions)
cherry-web → cherry-sdk-react → cherry-sdk-js
cherry-web (src/ui) → @a2ui/react + @a2ui/web_core
cherry-sdk-react → @a2ui/react + @a2ui/web_core (peers, with react/react-dom/zod)
```

## Rust layering (`cherry-core` / `cherry-server`)

- Domains live at `cherry-core/src/{domain}/v1/{error, model, schema, repository, service}.rs`.
- `schema.rs`: Idens, row entities, per-table column consts in row order.
- `model.rs`: API-facing models and `From<entity>` conversions.
- `error.rs`: expected variants plus opaque `Error(#[source] Box<dyn StdError + Send + Sync>)`
  catch-all; ids travel as data, never interpolated into messages.
- `repository.rs`: owns the pool; scope-agnostic, model-typed, takes raw transactions; writes
  re-fetch the persisted row. The repository is the **only sqlx boundary** — services never
  see `sqlx::Error`.
- `service.rs`: owns scope and orchestration; repositories are injected; `XService::new`
  returns `Arc<Self>`.
- Child tables live in the parent's domain (e.g. `view_layouts` in views,
  `components_versions` in components). Secrets is a leaf owning the pool **and** encryption
  key; other domains delegate secret decryption by id. No secrets router.
- Services are built once in `cherry-server`'s `main`; `Services`/`V1Services` are `Clone`
  via `Arc`, never by cloning services.
- Routes are a server concern: thin handlers over `services.v1.<domain>`, one service call
  each, mapping their own errors to the envelope. Request DTOs live beside handlers (serde /
  HTTP concerns); core models hold domain types. PATCH is a partial object (`Option` per
  mutable field, `None` = unchanged); unknown fields are rejected.

## Tenancy, auth, transactions, secrets

- Scope is the organization only; app id is in the path. `OrgId` extractor reads
  `X-Cherry-Org-Id` (UUID v7, `400` on missing/malformed); no middleware/task-local.
  Request identity (`AuthContext`) is synchronous principal/claims state only and never
  carries an org id or reads headers/paths; org authorization is lazy on
  `AuthService::authorize(principal, org_id, scopes)`, invoked with the explicit header or
  path org id and loading only that organization. Core errors all flow through the standard
  `HandlerError` anyhow channel; `HandlerError` downcasts the core authorization error to
  render an expected denial as the `403` scope envelope, while everything else is a logged
  `500`.
- One non-superuser DB role (`cherry`), `FORCE ROW LEVEL SECURITY`; compose superuser is
  only for migrations. Server handles auth + DB claims/grants; RLS is containment.
- Session vars `app.organization_id` / `app.principal_id` on every transaction; `''` is the
  admin sentinel (guarded with `NULLIF`). Two scopes: admin and org.
- Bearer `<token>` is verified for issuer/JWKS/audience; only verified `sub` maps to a Cherry
  principal (other claims ignored). Global admin is `principal_claims.admin`, seeded from
  `CHERRY_AUTH_ADMIN_SUBJECT`; startup also assigns the configured admin the default org's
  `org_admin` policy. Global admin bypasses org scope.
- User principals are provisioned on first authentication or admin seeding with no implicit
  organization access (seeded admins rely on their global claim and default-org
  `org_admin` policy). User principals may create organizations; client principals cannot.
  Client principals are created through a client binding and get only the scopes selected
  at creation. Future client archival/deletion must keep former client principals
  identifiable as clients so they cannot gain user-principal organization-creation rights.
- Non-admin org access is additive: direct `principal_grants` ∪ scopes from assigned live
  policies. Request auth loads identity + admin claim only; each authorization check loads
  access for the explicit target organization, and an `org_admin` assignment short-circuits
  to wildcard org access without reading grant scopes. Organization-targeted operations
  (`get`/`update`/`delete`) pass the path org id to the same lazy check; admins bypass without
  reading grants.
- `GET /v1/auth/me` is read-only and returns no organizations for global admins, who use the
  paginated `/v1/organizations` endpoint. Non-admin `org_admin` entries load org names
  without direct grant scopes. `GET /v1/organizations` returns only organizations where a
  non-admin has `organization_read` (org admins satisfy this through their wildcard), and
  every organization for global admins.
- `Scope::ALL` is the single flat capability catalog; every current scope is
  organization-scoped. The org-admin wildcard covers every scope. There are no
  principal-level capabilities or separate org-scope classification in this version.
  `401` = missing/invalid auth; `403` = missing scope.
- Policies store a strictly validated versioned JSONB `document`: `{version:1,type:"scopes",
  scopes:[...]}` or `{version:1,type:"org_admin"}`. Each organization starts with one live
  system-managed `org_admin` policy assigned to its creator; it grants wildcard access only in
  its owning org. Organization listing/get require `organization_read` in each organization
  (or global admin); create is allowed for global admins and non-client principals, not
  governed by org-scoped scopes, and always denied to client principals; rename/delete
  require global admin or target-org `organization_write` (org admins qualify). Organization
  deletion keeps the children-first guard (system policy must be removed too). `clients` is
  the org-scoped binding with a Cherry uuid v7 id and a dedicated principal whose subject is
  the external machine-user id.
  `POST /v1/auth/clients` atomically creates the client principal + selected scopes as a
  managed org policy; `GET /v1/auth/scopes` is the Rust-owned client scope catalogue.
- `ScopedTx` roots a transaction with org and can derive `as_org()`/`as_admin()` views of the
  same tx (admin is a transient dip); `OrgTx`/`AdminTx` are leaves with no conversion. Only
  repositories see the raw tx. Services take optional tx first (`None` = begin + commit,
  `Some` = join caller's tx).
- At most one transaction per scope per request; never start a second `pool.begin()` in the
  same scope. Cross-scope checks fold into FKs. Admin is a seam for the admin-only secrets
  store; routers never manage transactions.
- Secrets are encrypted with pgcrypto (`CHERRY_ENCRYPTION_KEY` as bind parameter), admin-only
  RLS, never returned over the API. Values travel wrapped (`SecretValue`/`secrecy`, redacted
  `Debug`) until the boundary (provider call, sqlx connect, pgcrypto queries).

## Render engine & AI

- `cherry-render`: stateless `Cherry` built once from boot config; per-call args carry
  dialect, DB URL, schema, inherited non-optional catalog, and AI config. Catalog query-param
  declarations drive SQL filter parameters.
- Generation runs the `cherry-ai` tool loop through schema/component/query tools, validates
  the final answer as an A2UI v1.0 `SurfaceLayout` (flat graph rooted at `root`/`screen`,
  optional static `dataModel`, no top-level `data`), and returns `{ layout, query }`.
  The parser also sees tool calls, rejects layouts whose filters are not bound by bare
  `{{param}}` tokens in the winning query, and re-asks via the corrective loop.
- Tools: schema introspection, component index, component definition, and read-only preview
  query (single `SELECT`, one row with one JSON column, no semicolons or `?` markers; tokens
  bind to declared defaults). Async tool bridges use `block_in_place` (multi-thread runtime).
- Materialization runs the winning query, mounts its JSON at `/data`, merges filter state at
  `/ui/<param>`, normalizes filters (`value` + `cherry.reloadView` action with `{param,
  value: {"@path": "/ui/<param>"}}`), validates against the **pinned** catalog, and returns
  `RenderedSurface { catalogId, components, dataModel }`. Supplied but unused parameters are
  `400`; bare tokens only; placeholders are safely rewritten per dialect.
- Supported launch backend is Postgres (`sqlx::Any` + `Dialect`, canonical `POSTGRES`).
  Core uses `sqlx::Postgres` + sea-query + `time` (RFC 3339).
- `cherry-ai`: single `generate(Request<T, E>) -> GenerateResult<T>`; schema is injected into
  the prompt and parsed/re-asked until valid or `max_output_attempts`; no native
  `response_format: json_schema`. Parser receives final text + tool calls. Transport is an
  internal OpenAI-compatible `reqwest` client.
- Every request sends `thinking: {"type": "disabled"}` for DeepSeek; `reasoning_content` is
  ignored and provided responses must be raw JSON (fenced/prose fails and retries).
- `max_retries` retries transient provider failures; `max_output_attempts` bounds corrective
  re-asks. The layout output schema is the constant `cherry_a2ui::output_schema()`.

## HTTP API

- Envelope: `{"data": ...}` / `{"error": {"message", "context"}}`; lists add
  `{"meta": {"next_cursor"}}`. Keyset pagination `?limit=&after=` (default 25, max 100,
  opaque cursor bound to listing). Messages are static strings; `context` holds machine ids.
- All routes except organizations take the org header. Every mutable resource has a single
  PATCH; every delete is a soft delete returning `409` while live dependents exist. An app is
  born bound to a catalogue; views live under apps. Route inventory is in the server/OpenAPI.
- Rendering is background and version-pinned: validates synchronously, returns `202`; one
  `view_layouts` row per view+catalogue version holding winning query + validated layout.
  Reads run the query fresh and use the pinned catalog, never latest. Reading a view returns
  the newest version that has a layout (fallback latest with `layout: null`); explicit
  version is exact or `404`.
- Status mapping: bad input/missing referenced body row/invalid catalogue → `400`; duplicate
  names, live dependents, pinned catalogue version, last catalogue version → `409`; missing
  resource/exact layout → `404`; stored layout failure or unexpected error → `500` (logged).
- Observability: `TraceLayer` opens an `http` span with method/path/request id only; never
  logs query strings, bodies, secrets, or headers. `x-request-id` is honored or a UUID v7 is
  generated and echoed. Background renders use a `render` span.
- Trailing slashes are normalized; CORS enabled. OpenAPI (`openapi` feature) uses `utoipa`
  and serves Scalar at `/api/docs`; core mirrors models behind its own opt-in feature.

## Database

- One instance, schema `cherry`: organizations, principals/claims/grants,
  policies/principal_policies, clients, secrets, components/catalogue versions, models, apps,
  databases, views, view_layouts (the initial migration still contains an unused legacy
  `principal_scopes` table/view). Everything is scoped by org with FKs
  `ON DELETE RESTRICT`; ids are UUID v7; strings are bounded `varchar(n)` via newtypes;
  partial indexes cover FK/scope columns over non-deleted rows.
- Every table has audit cols, `vw_<table>` (`security_invoker`, live rows only), and the app
  reads/writes views exclusively. View `DELETE` soft-deletes via trigger; `guard_soft_delete`
  blocks raw soft-deletes. Live dependents block soft delete (`409`); owned children (catalogue
  versions, view layouts) tombstone with parent. Service locks catalogue rows when enforcing
  "at least one version".
- Programmatic migrations: sqlx `Migrator` over `cherry-core/migrations/`; `migrate
  up|down|info` with `--target-version`/`--dry-run`; initial migration is reversible, creates
  schema/extension/role/tables/RLS/views and adds system user/cherry org. CLI runs as admin
  role then syncs app role password from config.
- Initial migration seeds platform bootstrap rows only: the system principal, the default
  `Cherry` organization, and its system `org_admin` policy. Startup `seed_admin` grants the
  configured admin claim and assigns that policy to the configured admin; the migration seeds
  no admin claim or policy assignment. Demo app data and fixtures belong strictly to
  `cherry-web`: `apps/cherry-web/fixtures/demo/` holds `catalogue.json`, `data.sql`,
  `config.json`, and `seed.sql`, and `src/ui/catalogue.json` is symlinked to the canonical
  catalogue there. `cherry-web:seed` runs the shared `seed-cherry.sh` script (psql against
  Cherry's database as admin) to place the default org's catalogue, `demo` database binding,
  `cherry-demo` app, and model using fixed ids; `cherry-web:provision-db` ensures the
  `cherry_web` role/database/grants via the project script; `cherry-web:load-data` depends
  on it and loads `data.sql` directly with psql as the configured `cherry_web` role;
  `cherry-web:db-seed` composes seed + load-data, and `db:seed` invokes that one moon task.
  Moon DB tasks are Docker-unaware and use the configured Postgres endpoint (psql is a
  devcontainer tool); mise owns compose/devcontainer orchestration and reuses the same
  project scripts in release containers. `release:seed` composes `release:migrate` with
  `provision-db.sh`, `seed-cherry.sh`, and `load-demo-data.sh --if-empty`, supplying the
  production admin connection, encryption key, internal demo DB URL, and `CHERRY_AI_*`
  provider settings through the same env contract as local seeding.
  `cherry-web` owns the shared demo recipe (cleanup, initialization, per-user form flow);
  the deployed `/api/demo` route uses that recipe. The local SQL seed needs no running API
  or dev auth identity; real users still seed their own orgs through the web form.

## Configuration

- 100% env-driven `CHERRY_*`; no in-code defaults, missing required var fails boot. Shared
  parsing in `cherry_core::config`; server composes host/port.
- Launch vars: `CHERRY_HOST/PORT`, `CHERRY_PG_HOST/PORT/DATABASE/USERNAME/PASSWORD`,
  `CHERRY_ENCRYPTION_KEY`, `CHERRY_AUTH_ISSUER/API_URL/JWKS_URL/AUDIENCE/ADMIN_SUBJECT`.
  `CHERRY_AI_BASE_URL/API_KEY/MODEL/MAX_ATTEMPTS` are an optional boot default
  (the three provider vars must be set together or all omitted); tenant-bound models
  override it per render, and renders without a bound model fail only if no boot default
  is configured.
- Web demo DB reads the same component vars locally, in release tasks, and on Render:
  `CHERRY_WEB_DATABASE_HOST/PORT/NAME/USERNAME/PASSWORD`. The web runtime and the Cherry
  demo seed both build the URL from these components via `web-database-url.ts`;
  `provision-db.sh` and `load-demo-data.sh` consume the components and connection env
  directly.
- Migrations additionally read `CHERRY_PG_ADMIN_USERNAME/PASSWORD`. `.env` is never
  committed; `.env.example` is the single env schema with common, local-only, and
  deploy-only blocks; `.env` files are not mutated by tests.
- DB password/URL and secrets are wrapped during deserialization and exposed only at connect.
- `RUST_LOG` is the only non-`CHERRY_*` knob and is a shared runtime setting. `info` is global
  and covers every crate; `cherry=debug` additionally matches all `cherry_*` crate targets
  because `EnvFilter` target directives use prefix matching. Local `.env.example`/`.env`,
  `.env.production`, and the Render preview intentionally use `info,cherry=debug` for debugging;
  production can reduce this to `info`. `CHERRY_AI_MAX_ATTEMPTS` bounds structured-output
  attempts and is shared across local, `.env.production`, and Render server configuration.

## Frontend & client SDK

- A2UI owns rendering. `apps/cherry-web/src/ui` is the reference catalog: 22 component
  implementations, the A2UI registry, shadcn primitives, and design tokens/styles. Dynamic
  props receive A2UI setters; children go through A2UI resolved child lists. The canonical
  `catalogue.json` (`screen` is root-only via `allowedParents`) lives in
  `apps/cherry-web/fixtures/demo/` and is symlinked into `src/ui/catalogue.json`; the web
  seed task and UI share it. Docs link the UI folder as the copyable example.
- `cherry-sdk-js`: thin create → render → poll HTTP client returning `RenderedSurface`; no UI
  or parser dependencies. The client binds org + app; `createView`/`loadLayout` take the
  per-view `database` binding, while saved-view reads need none.
- `cherry-sdk-react`: per layout creates a fresh `MessageProcessor` with the catalog for
  `layout.catalogId`, sends one inline `createSurface`, renders `A2uiSurface`, intercepts
  `cherry.reloadView` → `onReload({[param]: value})`; other actions ignored; errors surface via
  `onError` or inline alert.
- Filter reload contract: server binds to `/ui/<param>` and sets action context `{param,
  value: {"@path": "/ui/<param>"}}`; host merges params, reloads the view, replaces surface.
- Catalog JSON is hand-authored A2UI v1.0; `cherry-a2ui` validates it and the
  `cherry-web:catalogue-check` moon task gates drift; `cherry-web` typechecks matching
  implementations. Clients build renderers from the surface's `catalogId`.
- `cherry-web`: Astro/Starlight + React 19 + Tailwind v4 with `@astrojs/node` standalone:
  Starlight docs stay prerendered; `/api/demo`, `/api/credentials`, `/health`, the `/v1/*`
  and `/api/docs` reverse proxies, and the client-only playground/account islands run
  on-demand. Browser API base is same-origin (empty `PUBLIC_CHERRY_API_BASE`; legacy `/api`
  is normalized away) so local `/api/*` routes do not collide with proxied `/v1`. Web owns
  the shared demo recipe and `register-oidc-app` (writes browser `PUBLIC_CHERRY_AUTH_*` plus server-only
  `CHERRY_WEB_*` provisioning config to `apps/cherry-web/.env`). Login uses OIDC Authorization
  Code + PKCE; `/v1/auth/me` is read-only; tokens and pending PKCE state live in
  `localStorage` (shared across tabs, synced via `storage`, refreshes serialized with Web
  Locks). Playground discovers `cherry-demo` through `/api/demo` using no hardcoded org/app
  IDs; the default org is seeded for the configured admin, while other users create
  organizations and initialize/reinitialize their own demo on the account page and create
  OIDC client credentials through `/api/credentials` (Zitadel machine user without secret →
  Cherry `POST /v1/auth/clients` → issue Zitadel secret once; no compensation/orphan cleanup).
  Never expose the demo DB URL, provisioning token, or client secrets to the browser or logs.
- **Docs content rule:** `apps/cherry-web/src/content/docs/**` is strictly product
  documentation. Do not add repo paths, dev/mise/compose setup, local stack instructions, or
  auth-provider/implementation nuances to page content; keep those in `README.md`/`AGENTS.md`.
  Linking the single reference UI directory (`apps/cherry-web/src/ui`) as the copyable catalog
  example is the allowed exception.

## Development workflow

- Host tooling includes `docker`, `devcontainer`, `mise`, and release-only `gh`; run normal
  workspace commands via `mise run dev:exec '<command>'`. `.mise.toml` tools are
  devcontainer-compatible image dependencies only; install host-only release tools like `gh`
  separately via Homebrew, not mise. The devcontainer mounts the workspace at `/cherry` and
  uses Docker outside-of-docker; `postStartCommand` installs deps and hooks.
- App releases use ordered `release:login`, `release:build`, `release:images`,
  `release:migrate`, `release:seed`, and `release:deploy` tasks (`release:deploy` runs
  login/build/images/migrate and triggers both deploys; `release:seed` is the explicit
  migrate + both demo seeds step: Cherry's `seed.sql` via `seed-cherry.sh`, then `cherry_web`
  provisioning and fixture load). Production values come from ignored `.env.production`
  (`.gitignore` blocks `*.env.*` and allows only `.env.example`); it includes the server
  `CHERRY_ENCRYPTION_KEY`, which is explicitly managed and mirrored manually on the Render
  server service rather than generated by the Blueprint, plus the `CHERRY_AI_*` provider
  settings required by the same seed every environment uses.
  Images are `linux/amd64`, pushed as immutable `sha-<short>`
  plus a moving `:latest` alias; Render hooks always pass the SHA. `.devcontainer/release.sh`
  owns the release build; its local arm64-host worktree fork is marked as safe to delete
  when native amd64 builds replace it.
- `stack:init` = deps + `cherry-web:up` + `db:seed` + apps; `stack:up` = deps +
  `cherry-web:up` + apps; `stack:down` stops container + all vertical containers; `stack:reset`
  resets every owned vertical, devcontainer, and shared network (`reset:all` also cleans build
  output).
- Compose profiles are **vertical closures/slices**:

  | Profile | Services |
  |---|---|
  | `cherry-db` / `cherry` | `cherry-pg` (hosts both `cherry` and `cherry_web`) |
  | `cherry-web` | `cherry-pg`, auth stack, `mailpit` |
  | `auth` | `zitadel-pg`, `traefik`, `zitadel`, `zitadel-login`, `mailpit` |
  | `mail` | `mailpit` |

- Dependencies/ownership: `auth` depends on `mail`; `cherry-web` depends on `cherry` + `auth`;
  `cherry` has no direct auth dependency. `*:up` starts the closure; `*:down`/`*:reset`
  are owned-only (`auth:*` leaves `mailpit`; `cherry:down/reset` delegates to
  `cherry-db:*`); `db:seed` runs the `cherry-web:db-seed` wrapper (`cherry-web:seed` +
  `cherry-web:load-data`), which seeds the default org from `fixtures/demo/seed.sql` and
  loads `fixtures/demo/data.sql` into the `cherry_web` database on `cherry-pg`.
  `auth:up` starts the auth stack, stages the first-instance PAT at `.auth/pat` via the
  Docker-aware `auth:pat` mise task, then runs the `cherry-core:bootstrap` Moon task, which
  chains the project shell scripts under `libs/cherry-core/scripts/` (auth bootstrap reads
  `.auth/pat`, resolves the seeded `admin@cherry.local` human admin as
  `CHERRY_AUTH_ADMIN_SUBJECT`, then mail bootstrap configures SMTP);
  `cherry-web:up` depends on `auth:up`, starts the full closure, and runs
  `register-oidc-app`. Compose images float at major/minor (`postgres:19-alpine`,
  `mailpit:v1.35`, `traefik:v3.7`); Zitadel publishes no minor tag, so both Zitadel images share
  an explicit release tag. Never use `latest` or pin the rest of the stack to patches. Volumes
  mount at `/var/lib/postgresql`.
- DB-backed task edges: `cherry-server:dev` → `cherry:up` + `auth:up`;
  `cherry-web:dev` → `cherry-web:up`; `dev:up`/`dev:shell`/`db:seed` → `cherry-db:up`;
  `test:integration` → `cherry-db:up`; `test:e2e` adds `auth:up`; `test:all` adds no extra slice
  (Rust tests do not use the web demo DB).
- Tests: nextest with `.config/nextest.toml`; all tests run in parallel under READ COMMITTED,
  sharing the `cherry` DB and cleaning up their own orgs. **Do not reintroduce
  `libs/cherry-core/src/test_support.rs` or a shared test-support module.** Domain logic is
  tested at service level via rollback `ScopedTx`; server e2e is thin routing/wiring smoke;
  shared harnesses live in `tests/utils`. `test:doc` runs first and serializes via a mutex;
  coverage suites run under `cargo-llvm-cov nextest` and merge into one report. `test:all` is
  the only gated entry; floors live in `.mise.toml`. Tests use `cache: false`.
- Lints: `unsafe_code = forbid`, `missing_docs = warn`; clippy denies `unwrap_used`,
  `expect_used`, `await_holding_lock`, `await_holding_refcell_ref`; Rust edition 2024,
  resolver 3, toolchain stable via mise.
- Gate: `.githooks/pre-commit` ensures the devcontainer and runs `gate:precommit` (SPDX
  stamping, `cargo fmt --check`, affected moon precommit). Full gate:
  `moon run :check :clippy :test-doc :test-unit :test-integration :test-e2e :build` plus
  `license:check`.
- Licenses: AGPL-3.0-or-later for server/engine, `cherry-web`, repo tooling;
  MIT OR Apache-2.0 for `cherry-a2ui`, `libs/cherry-sdk-js`, `libs/cherry-sdk-react`. Every tracked
  source file carries an SPDX header (`2026 Lucas Vasilakopoulos`); `.spdx/apply.sh` and
  `license:annotate`/`license:check` manage them.
- Rust deps: versions in `[workspace.dependencies]`; native-tls everywhere (no rustls).
- JS workspace: pnpm with one root lockfile, `workspace:*` and catalog versions; no
  `package.json` scripts — moon invokes binaries directly; `esbuild` is allowlisted for
  build scripts; `cherry-web` pins TypeScript 6.
- JS SDK publishing: `@cherrytop.ai/sdk-js` and `@cherrytop.ai/sdk-react` build ESM + declarations
  to `dist/` (exports point to `dist`, so dependents' Moon tasks depend on SDK builds). Lifecycle
  tasks are `npm:build`, `npm:pack`, `npm:login`, `npm:publish:dry-run`, `npm:publish`; they call
  Moon/pnpm directly (no wrapper scripts). Releases are lockstep minor bumps (`0.1.0`, `0.2.0`, …),
  tagged `js-v<version>` after publishing. `npm:publish` runs `npm:login` before building and
  publishing; pnpm's git checks require a clean `main`. Package license files are real copies (not
  symlinks) so pnpm includes them in tarballs.
- `clean:all` uses `git clean -Xdf -e '!.env' -e '!.env.production'` (preserves root/web
  `.env` files and the release-only `.env.production`).

## Deferred / known gaps

- Non-Postgres dialects are exploratory; core remains Postgres-specific.
- No non-React A2UI renderer host, no separate `cherry-worker`, no native
  `response_format: json_schema`, no per-test database, and no automated live-provider render.
