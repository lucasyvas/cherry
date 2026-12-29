# Cherry — Agent Notes

- Server-driven UI compiler: a model turns an intent into a validated A2UI v1.0 surface by
  querying an org's database through tools.
- Self-hosted, multi-tenant B2B OSS. In this repo Cherry is **tenant zero**; `cherry-web`
  is the web app (product documentation + playground) and dog-food consumer, talking to the
  server over HTTP.
- The code is the source of truth; below are invariants and non-obvious conventions.

## Workspace

| Package | Kind | Role |
|---|---|---|
| `cherry-a2ui` | lib | A2UI v1.0 contract: catalog validation, flat `SurfaceLayout`, `RenderedSurface` materialization, `createSurface`, output schema, `catalog validate` CLI |
| `cherry-ai` | lib | OpenAI-compatible provider facade: tools, stop conditions, schema-emulated structured output |
| `cherry-render` | lib | Intent → surface agent loop and `materialize` |
| `cherry-core` | lib + CLI | Shared app layer: domains, services, RLS/scoped transactions, secrets, config, migrations, seed; stops at the service layer (no routers) |
| `cherry-server` | bin | Axum v1 API, envelope, extractors, composition root, optional OpenAPI/Scalar docs |
| `cherry-sdk-js` | pkg | Framework-agnostic TypeScript HTTP client returning materialized surfaces |
| `cherry-sdk-react` | pkg | React host over `@a2ui/react`; builds a per-surface `MessageProcessor`, sends one `createSurface`, bridges `cherry.reloadView` |
| `cherry-web` | app | Astro/Starlight web app: product documentation + playground, plus the reference shadcn catalog and design tokens under `src/ui`; dog-food consumer of tenant zero |

```
cherry-server  → {cherry-render, cherry-core}
cherry-core    → {cherry-render, cherry-a2ui}
cherry-render  → {cherry-ai, cherry-a2ui}
cherry-ai      → reqwest (OpenAI-compatible chat completions)
cherry-web → cherry-sdk-react → cherry-sdk-js
cherry-web (src/ui) → @a2ui/react + @a2ui/web_core
cherry-sdk-react → @a2ui/react + @a2ui/web_core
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
  The scoped auth context maps every organization the principal has grants in to its
  effective scopes; the header selects the request's organization.
- One non-superuser DB role (`cherry`), `FORCE ROW LEVEL SECURITY`; compose superuser is
  only for migrations. Server handles auth + DB claims/grants; RLS is containment.
- Session vars `app.organization_id` / `app.principal_id` on every transaction; `''` is the
  admin sentinel (guarded with `NULLIF`). Two scopes: admin and org.
- Bearer `<token>` is verified for issuer/JWKS/audience; only verified `sub` maps to a Cherry
  principal (other claims ignored). Global admin is `principal_claims.admin`, seeded from
  `CHERRY_AUTH_ADMIN_SUBJECT`, and bypasses org scope.
- Non-admin org scopes are additive: direct `principal_grants` ∪ scopes from assigned live
  policies. Default policies attach explicitly via `GET /v1/auth/me` (idempotent, non-admin,
  no org header), never via generic auth middleware. `401` = missing/invalid auth; `403` =
  wrong branch/missing scope.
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

- One instance, schema `cherry`: organizations, secrets, components/catalogue versions,
  models, apps, databases, views, view_layouts. Everything is scoped by org with FKs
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
- Seeding is `cherry_core::seed` through the same CLI: project supplies authored catalog and
  stable ids into tenant zero; core carries no project values. `cherry-web` owns its seed
  invocation, datasource/policy fixtures, and demo data (`fixtures/*.sql`).

## Configuration

- 100% env-driven `CHERRY_*`; no in-code defaults, missing required var fails boot. Shared
  parsing in `cherry_core::config`; server composes host/port.
- Launch vars: `CHERRY_HOST/PORT`, `CHERRY_PG_HOST/PORT/DATABASE/USERNAME/PASSWORD`,
  `CHERRY_ENCRYPTION_KEY`, `CHERRY_AI_BASE_URL/API_KEY/MODEL/MAX_ATTEMPTS`,
  `CHERRY_AUTH_ISSUER/JWKS_URL/AUDIENCE/ADMIN_SUBJECT`.
- Migrations additionally read `CHERRY_PG_ADMIN_USERNAME/PASSWORD`. `.env` is never
  committed; `.env.example` documents app vars; `.env` files are not mutated by tests.
- DB password/URL and secrets are wrapped during deserialization and exposed only at connect.
- `RUST_LOG` is the only non-`CHERRY_*` knob (default `info`; `.env.example` enables workspace
  debug).

## Frontend & client SDK

- A2UI owns rendering. `apps/cherry-web/src/ui` is the self-contained reference catalog: 22
  component implementations, the A2UI registry, `catalogue.json` (`screen` is root-only via
  `allowedParents`), shadcn primitives, and design tokens/styles. Dynamic props receive A2UI
  setters; children go through A2UI resolved child lists. Docs link this single folder as the
  copyable example.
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
- `cherry-web`: Astro/Starlight + React 19 + Tailwind v4; playground is a client-only React
  island over HTTP, defaults to tenant zero, overridable at build time via `PUBLIC_CHERRY_*`.
  Web owns `register-datasource`, `register-policy`, `load-data`
  (customers/products/orders/order_items/expenses), and `register-oidc-app` (writes
  `PUBLIC_CHERRY_AUTH_*` to `apps/cherry-web/.env`). Playground uses OIDC Authorization Code
  + PKCE, calls `/v1/auth/me` on callback to bootstrap the principal/defaults, and keeps tokens
  and per-state pending PKCE records in `localStorage` (shared across tabs, synced via `storage`
  events, refreshes serialized with Web Locks).
- **Docs content rule:** `apps/cherry-web/src/content/docs/**` is strictly product
  documentation. Do not add repo paths, dev/mise/compose setup, local stack instructions, or
  auth-provider/implementation nuances to page content; keep those in `README.md`/`AGENTS.md`.
  Linking the single reference UI directory (`apps/cherry-web/src/ui`) as the copyable catalog
  example is the allowed exception.

## Development workflow

- Host tooling is only `docker`, `devcontainer`, and `mise`; run workspace commands via
  `mise run dev:exec '<command>'`. The devcontainer mounts the workspace at `/cherry` and uses
  Docker outside-of-docker; `postStartCommand` installs deps and hooks.
- `stack:init` = deps + `cherry-web:up` + `db:seed` + apps; `stack:up` = deps +
  `cherry-web:up` + apps; `stack:down` stops container + all vertical containers; `stack:reset`
  resets every owned vertical, devcontainer, and shared network (`reset:all` also cleans build
  output).
- Compose profiles are **vertical closures/slices**:

  | Profile | Services |
  |---|---|
  | `cherry-db` / `cherry` | `cherry-pg` |
  | `cherry-web-db` | `cherry-web-pg` (demo data) |
  | `cherry-web` | `cherry-web-pg`, `cherry-pg`, auth stack, `mailpit` |
  | `auth` | `zitadel-pg`, `traefik`, `zitadel`, `zitadel-login`, `mailpit` |
  | `mail` | `mailpit` |

- Dependencies/ownership: `auth` depends on `mail`; `cherry-web` depends on `cherry` + `auth`;
  `cherry` has no direct auth dependency. `*:up` starts the closure; `*:down`/`*:reset`
  are owned-only (`auth:*` leaves `mailpit`; `cherry:down/reset` and
  `cherry-web:down/reset` delegate to `cherry-db:*` and `cherry-web-db:*`);
  `db:seed` is cross-vertical over both DB slices. `auth:up` runs `auth bootstrap` + `mail
  bootstrap`; `cherry-web:up` depends on `auth:up`, starts the full closure, and runs
  `register-oidc-app`. Compose images float at major/minor (`postgres:19-alpine`,
  `mailpit:v1.35`, `traefik:v3.7`); Zitadel publishes no minor tag, so both Zitadel images share
  an explicit release tag. Never use `latest` or pin the rest of the stack to patches. Volumes
  mount at `/var/lib/postgresql`.
- DB-backed task edges: `cherry-server:dev` → `cherry:up` + `auth:up`;
  `cherry-web:dev` → `cherry-web:up`; `dev:up`/`dev:shell`/`db:seed` → both DB slices;
  `test:integration` → `cherry-db:up`; `test:e2e` adds `auth:up`; `test:all` adds no extra slice
  (Rust tests do not use the web demo DB). Datastore `*:up` tasks are no-ops under `CI=true`
  (runner provides services).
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
  MIT OR Apache-2.0 for `cherry-a2ui`, `cherry-sdk-js`, `cherry-sdk-react`. Every tracked
  source file carries an SPDX header (`2026 Lucas Vasilakopoulos`); `.spdx/apply.sh` and
  `license:annotate`/`license:check` manage them.
- Rust deps: versions in `[workspace.dependencies]`; native-tls everywhere (no rustls).
- JS workspace: pnpm with one root lockfile, `workspace:*` and catalog versions; no
  `package.json` scripts — moon invokes binaries directly; `esbuild` is allowlisted for
  build scripts; `cherry-web` pins TypeScript 6.
- `clean:all` uses `git clean -Xdf -e '!.env'` (preserves root/web `.env`).

## Deferred / known gaps

- GitHub Actions CI is designed in `docs/plans/github-actions-ci.md` but not currently shipped.
- Non-Postgres dialects are exploratory; core remains Postgres-specific.
- No non-React A2UI renderer host, no separate `cherry-worker`, no native
  `response_format: json_schema`, no per-test database, and no automated live-provider render.
