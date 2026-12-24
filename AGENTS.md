# Cherry — Architecture

Server-driven UI compiler: a model compiles intents into validated A2UI v1.0 surfaces by
querying an org's database through tools. B2B multi-tenant, self-hosted OSS; Cherry is
**tenant zero**, and `cherry-docs` is the product documentation site and dog-food reference
consumer — it renders tenant zero's seeded `cherry` app, with its own datastore, and embeds
the playground. This is a map of the invariants;
the code itself is the source of the patterns.

## Workspace

| Crate / package | Kind | Role |
|---|---|---|
| `cherry-a2ui` | lib | A2UI v1.0 contract crate (producer subset): JSON Schema catalogs with Cherry query-param metadata, validated flat `SurfaceLayout`, `RenderedSurface` materialization, `createSurface` message assembly, static output schema, and a `catalog validate <path>` bin (`cli` feature) |
| `cherry-ai` | lib | Provider-agnostic facade over any OpenAI-compatible endpoint: one `generate()` with tools, stop conditions, and schema-emulated structured output |
| `cherry-render` | lib | Intent → A2UI surface agent loop over `cherry-ai` (AI provider, DB tools, catalog/surface validation, filter/query checks) + `materialize` |
| `cherry-core` | lib (+ `cli` bin) | Shared app layer: `{domain}/v1/{error, model, schema, repository, service}.rs`, RLS + scoped txs, secrets store, config, programmatic migrations, seed, and an optional `cherry-core` CLI (`cli` feature) with `migrate` + `seed`. **Stops at the service layer — no routers** |
| `cherry-server` | bin | Axum app: v1 HTTP API, envelope, extractors, composition root; serves by default, plus `migrate` (re-surfacing `cherry_core::cli`) |
| `cherry-sdk-js` | pkg | Framework-agnostic TypeScript HTTP client returning materialized A2UI surfaces |
| `cherry-sdk-react` | pkg | React host over the official `@a2ui/react` renderer: builds a per-surface `MessageProcessor`, sends one `createSurface` message, intercepts `cherry.reloadView` |
| `cherry-ui` | pkg | shadcn (Base UI) implementations of Cherry's 22-component A2UI catalog (`createCherryCatalog`), plus the design tokens (`tokens.css`, imported without preflight by `cherry-docs`) |
| `cherry-docs` | app | Astro/Starlight documentation site with the embedded A2UI playground and local OIDC login (dog-food consumer of tenant zero's `cherry` app; talks to the server over HTTP only) |

```
cherry-server  → {cherry-render, cherry-core}
cherry-core    → cherry-render
cherry-render  → {cherry-ai, cherry-a2ui}
cherry-ai      → reqwest (OpenAI-compatible chat completions)
cherry-core    → cherry-a2ui
cherry-docs → cherry-sdk-react → cherry-sdk-js
cherry-docs → cherry-ui → @a2ui/react + @a2ui/web_core
cherry-sdk-react → @a2ui/react + @a2ui/web_core
```

## Domain stack (cherry-core)

- `schema.rs` — Idens, row entities, per-table **column consts** (read/written columns
  in row order).
- `model.rs` — API-facing models + `From<entity>` conversions.
- `error.rs` — the domain's `thiserror` enum. Derive comes from `use crate::error::Error;`
  (the single re-export of `thiserror::Error`). Each enum has its expected variants plus
  an opaque `Error(#[source] Box<dyn StdError + Send + Sync>)` catch-all
  (`#[error("an unexpected error occurred")]`) — the unknown channel. Variants carry ids
  as **data**, never in messages.
- `repository.rs` — owns the pool (`pool()` getter); methods take the **raw underlying
  tx**, are scope-agnostic, and are **model-typed** (models in, models out; writes
  re-fetch the persisted row rather than `RETURNING`). The repository is the **sqlx
  boundary**: driver errors convert at the boundary via the enum's
  `From<sqlx::Error>` / `From<(sqlx::Error, Id)>` / `From<crate::db::Error>` impls and
  named helpers (`ComponentsError::from_components_insert` `23505` → `NameConflict`,
  `from_version_insert` `23503` → `NotFound`, `from_delete`/`from_version_delete`
  `23001` → `Bound`/`VersionPinned`) — **services never see `sqlx::Error`**.
- `service.rs` — owns scope + orchestration, returns models; repos are DI'd
  (`XService::new(repository)`); scoped txs begin from `self.<domain>.pool()`.

**Child tables live in the parent's domain.** `view_layouts` lives in views (the view
owns its artifacts); a `views` row is an app-owned child (`views.app_id`), its repository
and service stay in the views domain. A `components` **catalogue** is a named identity;
its `components_versions` are append-only children (both live in the components domain).
Renderer domain = repository (pool holder only) +
service + error over `views`/`apps`/`components`/`databases`/`models` + the cherry engine. Secrets is
a leaf: its repository owns the pool **and the encryption key**; domains resolve their own
secret ids and delegate decryption by id — never the other way around. No secrets
router (write-only, admin scope, nothing serialized). Organizations is a leaf too:
`create`/`list` run in admin scope, while get/rename/delete scope to the addressed
org id; an organization is soft-deleted only when it has no live dependents.

## Services & routes

- **DI from main.** `create_services(args, pool) -> Services` (cherry-core) builds each
  repository (each cloning the pool) and the services once. Every `XService::new(...)`
  returns `Arc<Self>`; cross-domain deps are `Arc<...>`; `Services`/`V1Services` keep
  `#[derive(Clone)]` — cloning state is a reference-count bump, never a service clone.
- **Routes are a server concern.** `cherry-server/src/api/v1/routes/{domain}.rs` holds
  thin handlers over `services.v1.<domain>`. Each route module owns its root path (a
  single `nest("/apps", …)`); parents `merge` — `v1/mod.rs` roots `/v1`, `api/mod.rs`
  and `app.rs` merge. Axum state is `V1Services`; handlers destructure it inline
  (`State(V1Services { apps, .. })`), call a **single service method**, and **map
  their own errors** to the envelope — unexpected failures fall through `?` into a
  logged 500 (server runs on `anyhow`).
- **Request bodies are router DTOs.** `Create*`/`Update*`/`Register*`/`ModelPayload`
  types live beside their handlers (they carry serde/HTTP concerns like
  `deny_unknown_fields` and secret-at-deserialization); `cherry-core`'s `model.rs` holds
  only the domain representations. Services take domain-typed arguments — a partial
  update passes `Option<Field>` per mutable field, and `None` means unchanged.
- `cherry-server`'s `main` is the composition root: load config → connect pool → build
  services → hand `services.v1` to the router.

## Tenancy & transactions

- Org arrives per request via `X-Organization-Id`, read directly by the server-side
  `OrgId` extractor (validated v7; 400 envelope on missing/malformed) — no
  middleware, no task-local. App-resource routes take the app id in the path. Scope is
  the org (`org_id`); there is no app transaction scope.
- **One DB role** (`cherry`, non-superuser), `FORCE ROW LEVEL SECURITY`; the compose
  superuser is only for migrations (the `cherry-core:migrate` pre-run). Authorization is
  bearer auth + DB claims/grants at the server; RLS is containment + route scoping only.
- Session vars `app.organization_id` / `app.principal_id` are set on every transaction;
  `''` is the admin sentinel (guarded with `NULLIF` so the uuid cast never sees it). Two
  scopes: Admin `''` and Org `<org>`. The org var is the master switch; there is no app
  scoping.
- **Auth.** Verified bearer `sub` resolves to a `cherry.principals` row. Global admin is a
  DB claim (`principal_claims.admin`, seeded from `CHERRY_AUTH_ADMIN_SUBJECT`) and bypasses
  tenant scope checks. Non-admins' effective scopes for an org are direct additive
  `principal_grants(principal_id, org_id, scope)` rows unioned with scopes from assigned
  live policies (`principal_policies` → `policies` + `policy_scopes`). A policy is an
  org-scoped named scope bundle; policies with `is_default` are attached **explicitly** by
  `GET /v1/auth/me` (idempotently, for non-admin principals), never implicitly by the
  generic auth middleware or `AuthService::resolve`. The docs sign-in callback calls
  `/v1/auth/me` once to bootstrap the principal and its defaults. Core and server know only
  these generic concepts; consumers own their policy rows (docs seeds `playground` with
  `views_read`/`views_write`). `GET /v1/auth/me` needs no organization header and returns
  `principal_id` and `admin`. `AdminContext`/`ScopedContext`/`AuthContext`/
  `PrincipalContext` extractors enforce admin-only, org-scoped, or principal-only branches;
  missing/invalid auth is 401, wrong branch or missing scope is 403. Token claims other
  than `sub` are ignored.
- **Scoped transactions:** `ScopedTx` is the root — `begin(pool, org)` always implies
  org, and `as_org()`/`as_admin()` derive scoped views of the *same* transaction (one
  connection, one commit; admin is a transient dip). `OrgTx`/`AdminTx` are leaves with
  full lifecycle and **no conversion** (admin is a dead-end). Only repos see the raw
  `&mut PgTransaction` (via `tx.inner()`).
- Services take the optional transaction as their first arg: `Option<&mut OrgTx>`,
  `Option<&mut AdminTx>`, or `&mut ScopedTx` when a call reads org rows *and* admin-only
  secrets. `None` lazily begins + commits; `Some(&mut tx)` runs inside the caller's tx
  without committing.
- **At most one transaction per scope per request** — a sub-call runs on the caller's
  held tx; a second `pool.begin()` in the same scope is a bug. Cross-scope existence
  checks fold into FK constraints (e.g. an app's `components_id` FK maps a missing
  catalogue to `ComponentsNotFound`) instead of a second connection.
- **Admin is a seam, not a fallback.** Org resources read RLS-contained on the org
  scope; only the secrets store is admin-only, reached by a dip. The router never
  manages transactions or sequences services — every service method verifies its own
  preconditions, so a route is a single call with `None`.

## Secrets contract

- `cherry.secrets` is RLS admin-only; values are `pgp_sym_encrypt`/`pgp_sym_decrypt`
  with `CHERRY_ENCRYPTION_KEY` as a bind parameter. Nothing plaintext at rest, nothing
  plaintext returned over the API. Secrets attach to entities by id (`databases.secret_id`,
  `models.open_ai_key`).
- **Wrapped until the boundary.** Secrets travel as `SecretValue` (= `secrecy::SecretString`,
  redacted `Debug`, no `PartialEq`/`Eq`) from the moment they're parsed/built — the
  encryption key and DB password (config deserialization), a registered DB's URL
  (`ConnectionUrl` wraps at deserialization), decrypted tenant URLs/API keys. Exposed
  only where they leave our code: the provider HTTP call, sqlx connects, and the
  pgcrypto queries (repository-owned key exposed there).

## Render engine — `cherry-render`

- **Stateless** `Cherry` built once from boot-env config (sync build); tenant inputs
  travel per call in `GenerateArgs { dialect, database_url, schema, components, ai }`,
  where `components` is the view's inherited `cherry_a2ui::Catalog` (non-optional) and
  `Catalog::query_params` supplies the declared SQL filter parameters.
- `generate_text` runs the agentic loop through `cherry-ai`, validates the final answer
  against the catalog as an A2UI v1.0 `SurfaceLayout` (`components` flat graph rooted at
  `id: "root"` with `component: "screen"`, optional static `dataModel`; model output must not
  contain a top-level `data` key), and returns `View { layout: SurfaceLayout, query: String }`.
  The whole-result parser also sees every tool call, so it rejects a layout whose `filter`
  is not bound by a bare `{{param}}` token in the winning query and re-asks via the
  structured-output corrective loop. The system prompt teaches flat components, `/data`
  and `/ui/<param>` paths, child-list templates, and filter normalization.
- `materialize(dialect, url, sql, &SurfaceLayout, &Catalog, &Params) -> RenderedSurface`
  runs the winning read-only query, parses its single JSON column, composes the data model
  with SQL results at `/data` and filter state at `/ui/<param>`, normalizes each `filter`
  component (`value` bound to `/ui/<param>`; `cherry.reloadView` action with context
  `{param, value: {"@path": "/ui/<param>"}}`), validates against the pinned catalog, and
  returns `{ catalogId, components, dataModel }`. Filter params must appear as bare
  `{{name}}` tokens in the query (never inside a string literal); a supplied request
  parameter the stored query does not reference is a `400` rather than a silent no-op.
  Tokens are rewritten by `regex` to bound dialect placeholders (`$1…`, or `?`).
- Four tools: `get_db_schema` (information_schema introspection),
  `get_ui_components_index` (a runtime `name -> description` map of the view's catalog),
  `get_ui_component` (one component's full definition, by name), and `query_db` (single
  read-only `SELECT`, exactly one row with one JSON column — no semicolons, no `?` markers;
  any `{{name}}` tokens bind to the declared defaults for a preview). Tools are
  `cherry_ai::Tool`s; async closures bridge `cherry-ai`'s sync executor via
  `block_in_place` (multi-threaded runtime required).
- Driver boundary: cherry-render → `sqlx::Any` + `Dialect` (Postgres only for launch; the
  enum stays for future backends); access control is the per-org connection string. The
  dialect is canonical SCREAMING_SNAKE (`POSTGRES` — CHECK `cherry.is_enum`); strum parses
  only that form. cherry-core → `sqlx::Postgres` + sea-query; the one time crate is `time`
  (RFC 3339 via `cherry_core::utils::time::serde`).

## AI layer — `cherry-ai`

- One provider-agnostic entry point, `generate(Request<T, E>) -> GenerateResult<T>`,
  shaped like the Vercel AI SDK: system + prompt, `tools`, an optional `stop_when`,
  and an `Output<T, E>` (a named JSON Schema plus a parser). Transport is a
  small internal OpenAI-compatible client (`client.rs`, `reqwest`); no SDK types cross the
  crate boundary, and provider quirks are absorbed here.
- **DeepSeek reasoning.** Every request sends `thinking: {"type": "disabled"}`. The
  field is DeepSeek-specific and sent unconditionally (assuming other OpenAI-compatible
  endpoints ignore it), and `reasoning_content` is never parsed — so a provider that
  ignores the flag breaks the tool loop. Hardcoded, no config knob; the deliberate trade
  for not sniffing the base URL.
- **Structured output.** The schema is injected into the system prompt, parsed, and the
  model is re-asked with a corrective message until it validates or the
  `max_output_attempts` budget runs out — the lowest common denominator, so endpoints
  without native structured output still yield a typed value. There is no native
  `response_format: json_schema` mode. The parser is a closure that receives the final
  text plus the conversation's tool calls (`Output::with_tool_calls`), so validity may
  depend on the tools as well as the answer.
- **Retries are scoped.** `max_retries` retries transient provider failures (same
  request); `max_output_attempts` bounds the structured-output re-ask loop. The
  corrective text is caller-supplied, keeping domain wording in `cherry-render`.
- The layout schema handed to the model is the **static A2UI surface output schema**
  (`cherry_a2ui::output_schema()`): a small constant for `{components, dataModel?}` that
  enumerates no components. The model discovers them through the catalog tools; catalog
  and surface validation remain the authority.

## HTTP API — `cherry-server`

- Envelope: `{"data": ...}` / `{"error": {"message", "context"}}`; lists add
  `{"meta": {"next_cursor"}}` and take `?limit=&after=` (keyset; default 25, max
  100, `next_cursor` null on the last page). **Every** list/resource call that can
  return an unbounded set threads `cherry_core::Pagination<K>`/`Page` from the
  repository up, where `K` is the listing's `Keyset` (its id newtype today). A
  cursor is opaque — base64url of a versioned, kind-tagged envelope around `K` — so
  it is bound to the listing (and sort) that minted it and can grow sort/filter
  keys later (see `cherry_core::pagination`). The **message is a static string**
  (never interpolated); the **`context` object carries machine detail** (ids,
  offending values). `OrgId` reads the org header (400 on missing/malformed) on
  tenant-scoped routes; `ValidJson`/`ValidPath`/`ValidQuery` funnel bad input to one
  400 envelope.
- Routes (all except organizations take `x-organization-id`): `GET /health`;
  **organizations** (no header: `POST /organizations` creates an organization and mints
  its id, `{name}`; `GET /organizations` lists every organization;
  `GET|PATCH|DELETE /organizations/{organization_id}`; delete is `409` while live
  dependents exist);
  **databases** (`POST /databases`
  registers or updates by name, `{name, url, schema, dialect}`; `GET /databases`; and
  `GET|PATCH|DELETE /databases/{database_id}`); **components catalogues**
  (`POST|GET /components`, `{name, catalogue}` where `catalogue` is an A2UI v1.0 catalog,
  creating the catalogue and its first version atomically; `GET|PATCH|DELETE /components/{components_id}`) and their
  versions (`GET|POST /components/{components_id}/versions`,
  `GET|DELETE /components/{components_id}/versions/{version}`);   **models**
  (`POST|GET /models`, `{model, open_ai_url, api_key}`; `GET|PATCH|DELETE /models/{model_id}`);
  **apps** (`POST|GET /apps`, `{name, components_id}`; `GET|PATCH|DELETE /apps/{app_id}`;
  `PATCH` fields are `{name?, model_id?}`, so binding a model is a field update, not a
  sub-resource route). An app is born bound to a catalogue (`apps.components_id`), so a
  view inherits its catalogue and there are no binding routes. **Views** are folded into
  the apps router: `GET|POST /apps/{app_id}/views` (`{prompt, database}` creates; the
  list is newest-first and keyset-paginated),
  `GET|PATCH|DELETE /apps/{app_id}/views/{view_id}`, plus a view's layout addressed by
  catalogue version — `GET .../views/{view_id}` (newest already-rendered) and
  `GET .../views/{view_id}/{version}` — and renders taking the same optional version
  (`POST .../views/{view_id}/render`, `POST .../views/{view_id}/{version}/render`).
  Every mutable resource exposes a single `PATCH` that accepts a patch object (`None`
  leaves a field unchanged); every delete is a soft delete that returns `409` while a
  live dependent exists.
- **Rendering is background and version-pinned.** A view is pure intent
  (`app_id`, `prompt`, `database_id`) that inherits its app's catalogue; its compiled
  layouts are `view_layouts` rows, one per `(view, components version)`, pinned to the
  catalogue version the query was generated and validated against. Each row stores the
  winning `query` and the validated A2UI `SurfaceLayout` (flat components + optional static
  data model); reads materialize a `RenderedSurface { catalogId, components, dataModel }`.
  `POST /apps/{app_id}/views/{view_id}/render` (or the versioned `.../{version}/render`)
  is validated synchronously before returning `202`: the view/app must exist and a
  version must resolve within the app's catalogue (explicit must exist → `404`; default
  is the catalogue's latest). The engine runs in the background and upserts the winning
  `query` onto the layout for the resolved version. `GET .../views/{view_id}` returns the
  newest version **that already has a layout** (so an unrendered new catalogue version
  does not blank the view), falling back to the catalogue's latest version with
  `layout: null` when none has one; `GET .../views/{view_id}/{version}` returns that
  exact rendered surface or `404`. The query runs on each read and the data model is
  composed fresh (`/data` + `/ui`); the **pinned** catalog is used, never "latest".
  Any `{{name}}` tokens bind from the request's query string.
- Error mapping: malformed input / unknown dialect / a missing referenced row in a body
  (database, catalogue, model), or an invalid catalogue → 400; a duplicate name, a
   catalogue/database/model/app with a live dependent, an organization with live
   dependents, a pinned catalogue version, or
   deleting a catalogue's last version → 409; domain `NotFound` variants and an absent
  versioned layout → 404; a stored layout that cannot be run or parsed against its
  pinned catalogue → 500 (an internal defect, not a conflict); anything else → 500,
  generic message, logged.
- **Transport.** The whole app is wrapped in
  `NormalizePathLayer::trim_trailing_slash()` so a trailing slash routes to the
  same path.
- **Observability.** A single `tower_http::TraceLayer` at the `Router` boundary opens an
  `http` span (`method`, `path`, `request_id` only — never the query string, bodies, or
  headers) and logs each outcome: `info` for 2xx/3xx with `status`/`duration`, `debug` for
  4xx, `error` for 5xx and inner-service failures. A request id is honored from the
  `x-request-id` header when a client sends one and a uuid v7 is generated otherwise,
  propagated back on the response. Background renders run in an instrumented `render` span
  (`request_id`/`org_id`/`app_id`/`view_id`): `info` when the render resolves and
  materializes, `error` on failure. `cherry-ai` logs the loop and its recoverable events at
  `debug` (agent steps, tool calls and results by name/length, provider round-trips, tool
  failure, provider retry, schema re-ask). Ids are structured fields, never interpolated
  into messages; secrets and payloads are never logged.
- **OpenAPI docs.** With the compile-time `openapi` feature (on by default; a release can
  drop it with `--no-default-features`), every v1 route is documented with `utoipa` and the
  merged spec is served as a Scalar UI at `/api/docs` — one view over all API versions
  (v1 nests under `/v1`; a future version nests alongside). `cherry-core` mirrors its
  models and newtypes behind its own opt-in `openapi` feature (never required by a default
  build); router DTOs stay in the server.

## Database — one instance, `cherry` schema

- Tables, in dependency (creation) order: `users`, `organizations`, `secrets`,
  `components` (a catalogue: named identity, `UNIQUE (org_id, name)`),
  `components_versions` (append-only snapshots → components, `UNIQUE (org_id,
  components_id, version)`, `MAX(version)+1` BEFORE INSERT trigger; `version` is
  `bigint`, mirrored as the non-zero `Version` newtype),
  `models` (`open_ai_key` → secrets),
  `apps` (→ models; `components_id` → components, **required** — an app is born
  bound, so both FKs are declared inline),
  `databases` (`UNIQUE (org_id, name)`, `secret_id` → secrets),
  `views` (→ apps and the app's `components_id`, prompt, `database_id` → databases),
  `view_layouts` (→ views, `components_id` + `components_version_id` → components
  versions; one per view+version, holds the winning `query` and the validated A2UI
  `layout jsonb NOT NULL`). The initial migration owns the A2UI schema directly;
  there is no follow-up migration.
- Every table: audit cols (`created_/updated_/deleted_` + `*_by` → `users`, trigger-fed),
  a `vw_<table>` view (`security_invoker`, live rows only, no tombstone cols) that the
  app reads/writes **exclusively** — `DELETE` on a view soft-deletes via `INSTEAD OF`
  trigger; a `guard_soft_delete` BEFORE UPDATE trigger restrains raw SQL soft-deletes.
  Dependent guards are pure mirrors of the RESTRICT FKs: a soft delete is rejected
  (`restrict_violation` → `409`) while any live row references the resource, so the
  invariant is impossible to violate. Owned children (a catalogue's versions, a view's
  layouts) are instead tombstoned with the parent (an AFTER trigger). Cardinality rules
  that are not FK mirrors — a live catalogue must keep at least one version — live in the
  service, which locks the catalogue row (`FOR NO KEY UPDATE`) so concurrent deletes
  cannot both pass.
- Invariants: **FKs are `ON DELETE RESTRICT` everywhere** (no FK cascades; deletion is
  explicit); every id is **uuid v7** (CHECK `cherry.is_uuid_v7` + mirrored semantic
  newtypes via `utils::uuid::newtype!`, validated at every construction); strings are
  **bounded `varchar(n)`** mirrored by `utils::string::newtype!` (`OpenAiUrl`/`ConnectionUrl`
  parse, not just measure — the URL is stored encrypted, so its bound is a domain
  decision); partial indexes over not-deleted rows sit on FK/scope columns.
- Migrations: **programmatic** (sqlx `Migrator` over `cherry-core/migrations/`), no
  `sqlx-cli`. `cherry-core::cli` defines `migrate up|down|info`, with `--target-version`
  and `--dry-run` (the initial migration is reversible: `.up.sql`/`.down.sql`); cherry-core's
  optional `cli` bin runs it as the admin
  role and then syncs the app role password from config. `cherry-server` re-surfaces
  `migrate` for operators of that app. The single initial migration creates the schema,
  extension, role, tables + RLS policies + `vw_*` views, and seeds the system user + cherry
  org. Model bindings/keys are runtime, not seeded. RLS policies are one-liners over
  `cherry.is_admin()` / `cherry.org_scope(org_id)` (inlined SQL functions, `FORCE` on every
  table). Seeding is `cherry_core::seed` behind the same `cli` bin: the project passes the
  authored catalogue and the stable app/components/secret/model ids, always into tenant
  zero — so cherry-core carries no project values. A consumer owns its own datastore
  registration: `cherry-docs` applies `fixtures/datasource.sql` to upsert its
  `demo` secret and `databases` row as the compose superuser (dev-only), and
  `fixtures/policy.sql` to upsert its default `playground` authorization policy.

## Configuration

100% environment-driven via `CHERRY_*` (moon loads the workspace `.env`; no in-code
defaults, a missing var fails boot): `CHERRY_HOST/PORT`, `CHERRY_PG_HOST/PORT/DATABASE/
USERNAME/PASSWORD` (password wrapped at parse; the `postgres://` URL is built and
wrapped immediately, exposed only at the sqlx connect), `CHERRY_ENCRYPTION_KEY`,
`CHERRY_AI_BASE_URL/API_KEY/MODEL/MAX_ATTEMPTS`. Shared parsing lives in
`cherry_core::config`; the server composes the HTTP `host`/`port`. Migrations also read
`CHERRY_PG_ADMIN_USERNAME/PASSWORD` (admin creds). `.env.example` documents the app
variables; `.env` is never committed; the superuser lives only in the moon
`cherry-core:migrate` task. Log filtering is the one non-`CHERRY_*` knob: `RUST_LOG`
drives `tracing_subscriber` (in-code default `info`); `.env.example` enables `debug`
for the workspace crates (`cherry=debug`).

## Frontend & client SDK

- **A2UI owns rendering.** `cherry-ui` exposes `createCherryCatalog(catalogId)` — a
  `@a2ui/web_core` `Catalog` for protocol `1.0` built from 22 `createComponentImplementation`
  components that mirror `libs/cherry-ui/catalogue.json` (Zod schemas match the JSON catalog;
  `screen` is root-only via `allowedParents`). Children are rendered with A2UI's resolved
  child list (`string | {id, basePath}` tokens) through `buildChild`. Dynamic props such as
  filter `value` receive A2UI setters (`setValue`).
- `cherry-sdk-js` is a thin HTTP client (`create` → render → poll); it returns
  `RenderedSurface { catalogId, components, dataModel }` and has no WASM, parser, store, or
  UI dependency.
- `cherry-sdk-react` exports `CherrySurface`: for each `layout` it builds a fresh v1.0
  `MessageProcessor([createCatalog(layout.catalogId)])`, sends one inline `createSurface`
  message (`components` + `dataModel`), renders with `A2uiSurface`, and intercepts the
  `cherry.reloadView` action to call `onReload({[param]: value})`. Other actions are ignored
  by the default host; errors surface via `onError` or an inline alert.
- **Filter reload contract:** server normalization binds the filter input to `/ui/<param>`
  and sets action context `{ param, value: {"@path": "/ui/<param>"} }`; the host merges the
  value into its params, calls `loadView(id, params)`, and replaces the surface (new
  `MessageProcessor`). Query params bind the view query's `{{param}}` tokens server-side.
- `cherry-ui` vendors the shadcn (Base UI) primitives (`components.json` style `base-nova`,
  theme in `styles.css`) plus the catalog renderers and `tokens.css`.
- The catalog (`libs/cherry-ui/catalogue.json`) is authored by hand as an A2UI v1.0 catalog
  (JSON Schema components + `catalogId`, `protocolVersion`, `instructions`, A2UI common-type
  `$ref`s). `cherry-a2ui` validates it (with vendored v1.0 common types) and
  `cherry-a2ui catalog validate` (task `cherry-a2ui:catalogue-check`) gates drift; `cherry-ui`
  typechecks its React catalog against the same component set.
- Seed pins seeded catalog ids to stable `urn:cherry:catalog:{components_id}`; API-authored
  catalogs keep their authored `catalogId`. Clients build their catalog from the surface's
  `catalogId`.
- `cherry-docs` (Astro + Starlight + React 19 + Tailwind v4) is the product documentation
  site and dog-food consumer of tenant zero's seeded `cherry` app. Its playground is a
  client-only React island (`src/components/Playground.tsx`) that imports
  `createCherryCatalog` and `CherrySurface` and renders A2UI surfaces over HTTP only; the rest
  of the site is Starlight MDX. The Astro dev server keeps port 5173 and proxies `/api` →
  `127.0.0.1:3000`; targets default to tenant zero and can be overridden with the
  `PUBLIC_CHERRY_*` build vars or at runtime in the island's Settings (persisted in
  localStorage). It either generates from a prompt (`loadLayout`) or opens a saved view by id
  (`loadView`, via the view-id field or `?view=<uuid>`). Its `register-datasource` task
  registers its `demo` datasource into tenant zero with a docs-owned SQL file;
  `register-policy` bootstraps the docs-owned default `playground` policy
  (`views_read`, `views_write`); `load-data` loads its `data.sql` fixture
  (customers, products, orders, order_items, expenses) into the docs datastore.
  `register-oidc-app` (a docs-owned TS script) registers the public browser OIDC client in
  local Zitadel and writes `PUBLIC_CHERRY_AUTH_*` to `apps/cherry-docs/.env`. The docs
  playground uses Authorization Code + PKCE with Zitadel's hosted login/register UI, keeps
  tokens in `sessionStorage`, calls `/v1/auth/me` from the `/auth/callback` page to
  bootstrap the principal and attach defaults, and passes an async token provider to the SDK.
  Tailwind
  is layered under Starlight, and `cherry-ui` exports `tokens.css` (design tokens without
  preflight) for exactly this host.

## Tooling & conventions

- **Gate:** `.githooks/pre-commit` runs `gate:precommit` inside the devcontainer: on the
  host it ensures the container via `devcontainer up` and runs `devcontainer exec`; inside
  the container it runs `mise exec -- mise run gate:precommit` directly. The task filters
  staged files by the same extension sets, stamps SPDX and re-stages, runs
  `cargo fmt --all -- --check` for Rust, then
  `moon run :precommit --affected --status=staged` (each project's `precommit` picks its
  gate — Rust `clippy`, JS `check`); docs-only changes skip the checks, although a host
  commit still ensures the container is up. The full local gate is
  `moon run :check :clippy :test-doc :test-unit :test-integration :test-e2e :build` plus
  `license:check`, all green. Pure system toolchain; tool versions pinned via mise (`rust`
  stable, node, pnpm, `moon` — `latest` must be ≥2.6 for the `:ready` tasks' `deps` `wait` type — nextest,
  `addlicense`, the `devcontainer` CLI; mise's
  `npm:` tools install via pnpm, selected by `[settings.npm] package_manager`).
- **Lints:** `unsafe_code = forbid`, `missing_docs = warn`; clippy denies `unwrap_used`,
  `expect_used`, `await_holding_lock`, `await_holding_refcell_ref`. Edition 2024,
  resolver 3, no `rust-version` (the compiler tracks mise `stable`).
- **License:** split (see `README.md`). The server/engine (`cherry-server`, `cherry-core`,
  `cherry-render`, `cherry-ai`), `cherry-ui`, `cherry-docs`, and repo tooling are
  **AGPL-3.0-or-later** (`LICENSE`); the client SDK and A2UI contract crate (`cherry-a2ui`,
  `cherry-sdk-js`, `cherry-sdk-react`) are **MIT OR Apache-2.0**
  (`LICENSE-MIT` / `LICENSE-APACHE`, symlinked into each package). The permissive crates set
  `license` inline instead of `license.workspace = true`; permissive packages set it in
  `package.json`. There is no CLA: a contributor keeps copyright and contributes under the
  license already covering the files they change.
- **SPDX headers:** every tracked source file carries a header (`2026 Lucas Vasilakopoulos`).
  `.spdx/apply.sh` picks the template from `.spdx/permissive-paths`
  (`.spdx/header.tmpl` vs `.spdx/header.permissive.tmpl`); `gate:precommit` stamps changed
  files and re-stages them, `license:annotate` rewrites all tracked files, and
  `license:check` verifies the expected license per path.
  Files with no comment syntax (JSON, Markdown) are skipped and `pnpm-lock.yaml` is ignored.
  Zed runs the same task on save via `.zed/settings.json` + `.zed/spdx-format.sh`, passing
  the real buffer path so a permissive file keeps its license.
- **Testing:** nextest (`mise exec --`) with `.config/nextest.toml` (both suites run in
  parallel under READ COMMITTED; no serial test group). Every Rust crate has `test-doc`
  (which sources `cargo llvm-cov show-env --no-cfg-coverage` and runs `cargo test --doc`
  against the same instrumented `target/llvm-cov-target` build the coverage tasks use —
  `LLVM_PROFILE_FILE=/dev/null` keeps doctests out of the profile) and `test-unit` (a
  coverage run); `mise run test:doc` runs every `test-doc` once before the coverage
  fan-out, so `test-unit` no longer depends on it, and because all builds in the tree
  carry the same wrapper flags they compile once and cannot clobber each other. The
  DB-backed suites add `test-integration`
  (cherry-core's service-level rollback tests) and `test-e2e` (cherry-server's real-router
  smoke). Shared
  harnesses live in `tests/utils`; the e2e harness hands out a
  `reqwest`-shaped client whose subdomain endpoints are properties (`session.apps.get(id)`),
  tracks the orgs it mints, and tombstones their subtrees on drop — one admin transaction of
  `DELETE FROM vw_*` statements built from cherry-core's public Idens (blocking the Tokio
  worker, so its tests use the multi-thread flavor). Tests are organized per domain with one
  behavior each. Domain logic belongs at the **service level**: `cherry-core` integration
  tests exercise it through a `ScopedTx` that is never committed (so each test rolls back),
  and `cherry-server` e2e stays a thin status-code smoke test of routing/wiring over the
  migrated database. Tests run instrumented under `cargo-llvm-cov nextest`; each suite
  collects profile data with `--no-report` and `mise run test:unit|test:integration|test:e2e`
  merges the whole workspace into one html report (append `--affected` to scope a partial
  run). `test:all` runs `mise run test:doc` first, then every coverage suite, and is the
  only **gated** entry: it enforces an honest total floor per metric
  (`--fail-under-regions 84 --fail-under-functions 86
  --fail-under-lines 87`) — a baseline ratchet that counts the three allowed gaps against it
  (entrypoint binaries and the DB-mutating migrate/seed CLIs; live-provider AI paths;
  branches left unreachable behind a service precondition), so there is no per-file gate (a
  0% binary would fail any threshold) — and takes `--lcov` to
  emit `target/llvm-cov/lcov.info` instead of html for CI. The partial runs stay ungated — a
  scoped run legitimately leaves code unmeasured. Every coverage entry resets profraw only
  (`cargo llvm-cov clean --profraw-only`), so the instrumented build is reused between runs
  (only changed crates rebuild). The `test-doc` tasks share a `doctests` mutex so the doc
  phase serializes; the coverage tasks fan out concurrently after it, on the same tree and
  with the same wrapper flags. Each run's totals come from freshly collected data.
  `tools:install` installs the `llvm-tools-preview` rustup component
  cargo-llvm-cov needs. Test tasks set `cache: false` — a cached test is a silent skip — while
  `check`/`clippy` stay cacheable
  (deterministic), and every Rust task pulls in the workspace `rust-manifest` file group
  (`.moon/tasks/all.yml`: the crate and workspace manifests plus `/Cargo.lock`) so a
  dependency bump marks its crates affected. Host runs need
  `set -a; . ./.env; set +a`.
- **Rust deps:** crate versions are declared once in `[workspace.dependencies]`; members
  inherit with `.workspace = true` and add per-crate features (e.g. `sqlx`, `tokio`).
  TLS is **native-tls** everywhere: `reqwest`'s default (rustls) is disabled at the
  workspace root in favor of its `native-tls` feature, and `sqlx` uses `tls-native-tls`.
  rustls is not built by any task.
- **JS workspace:** pnpm workspace (`pnpm-workspace.yaml`: `apps/cherry-docs`,
  `libs/cherry-ui`, `libs/cherry-sdk-js`, `libs/cherry-sdk-react`) with one root
  `pnpm-lock.yaml`; inter-package deps use `workspace:*` and versions live in the workspace
  `catalog:`. There are **no `package.json` scripts** — moon invokes the binaries directly
  (`pnpm exec tsc -p tsconfig.json …`, `pnpm exec astro …`). pnpm 12 blocks dependency build
  scripts by default, so `esbuild` is allowlisted via `allowBuilds`. `cherry-docs` pins TypeScript 6
  (`~6.0.3`) because `astro check` does not yet support TypeScript 7.
- **Compose services & profiles:** all services share the external `cherry` Docker network
  (created by `mise run docker:network`, or the devcontainer's `initializeCommand`), so
  peers resolve by service name. Profiles are **vertical dependency closures/slices**, not
  a horizontal tier: `cherry-db` → `cherry-pg` (the `cherry` schema); `cherry-deps` →
  `cherry-pg` today (future Cherry Compose deps); `docs-db` → `cherry-docs-pg` (the docs
  app's own datastore, `cherry_docs`); `docs-deps` → the full docs closure
  (`cherry-docs-pg`, `cherry-pg`, the auth stack, and `mailpit`); `auth` → `zitadel-pg`,
  `zitadel`, `zitadel-login`, `traefik`, and `mailpit`; `mail` → `mailpit` (SMTP
  `mailpit:1025`, UI `:8025`). Ownership/dependencies: `auth` owns Zitadel and depends on
  `mail` (signup verification needs SMTP); `docs-deps` depends on `cherry` and `auth`;
  `cherry-deps` does **not** directly depend on `auth` (Cherry's runtime/bootstrap auth
  needs are mise-task concerns), and `db:seed` is a cross-vertical action over
  `cherry-db:up` + `docs-db:up`. `*:up` starts the profile closure; `*:down`/`*:reset` are
  **owned-only** (`auth:down` stops Zitadel-owned services and leaves Mailpit for
  `mail:down` or `stack:down`; `cherry-deps:down/reset` and `docs-deps:down/reset` delegate
  to their `*-db` tasks); `stack:*` composes all verticals. Zitadel v4 serves its hosted
  login UI from the separate `zitadel-login` service; `traefik` routes `/ui/v2/login` there
  and everything else to `zitadel` on `localhost:8080`. Inside the container,
  `CHERRY_AUTH_API_URL=http://traefik` points bootstrap and docs OIDC registration at that
  internal service (Traefik rewrites Host/X-Forwarded-Host to `localhost:8080`), while the
  public issuer stays `http://localhost:8080`. `auth:up` keeps only the Compose
  orchestration on the host, then runs `auth bootstrap` and `mail bootstrap` through one
  `dev:exec` inside the container. `docs-deps:up` depends on `auth:up`, starts the docs
  closure, then runs `register-oidc-app` through `dev:exec` so docs OIDC registration is a
  docs-owned bootstrap concern. Zitadel's `mail bootstrap` configures and activates the
  SMTP provider pointing at Mailpit so signup verification emails are captured; mail
  delivery remains its own bootstrap concern. `cherry-db:reset`/`docs-db:reset` remove only
  their explicit service and named volume (`rm -sf` + `docker volume rm -f`), then
  `*:up`/`stack:init` recreates them; `stack:reset` also removes the shared network via
  `docker:network:reset`. Postgres 18+ moved `PGDATA` into a versioned dir, so the volumes
  mount at `/var/lib/postgresql` (not `/var/lib/postgresql/data`).
- **Seed:** `moon run cherry-core:seed` bootstraps tenant zero's default app (catalogue,
  app, model, api-key secret); `moon run cherry-docs:register-datasource` registers
  only its `demo` datasource into tenant zero; `cherry-docs:register-policy` registers
  its default `playground` policy; and `cherry-docs:load-data` loads its data fixture.
  cherry-core bakes in no project values, and no application binary is involved.
- **Run:** `mise run stack:init` is the from-scratch entry point — it installs deps,
  migrates + seeds (`db:seed`), then runs every app (`stack:apps`). `mise run stack:up` is
  the frequent command: install deps, start the full docs dependency closure (and auth/mail
  bootstrap + docs OIDC registration), then run every app's `dev` task in the devcontainer
  (`moon run :dev`); `mise run stack:down` stops it all. `mise run stack:reset` is the
  destructive one (owned-only vertical resets → `dev:reset` → `docker:network:reset`);
  `mise run reset:all` is the master reset (that plus `clean:all`).
  Run `stack:init` after either.
  Seeding is never in the frequent path. The `dev` tasks are run-only (they no longer
  migrate or seed): `moon run cherry-server:dev` serves
  `127.0.0.1:3000` and `moon run cherry-docs:dev` starts Astro, both assuming `db:seed`
  has run. Each app also declares an internal `:ready` task that `wait`s on its own
  `dev` task and polls its health endpoint, so depending on `:<app>:ready` brings the
  app up and waits until it serves; `cherry-docs:dev` depends on `cherry-server:ready`.
- **Dev container & mise tasks.** `.devcontainer/` builds Debian + PGDG `psql` + mise as a
  non-root `dev` user (uid 1001, matching GitHub-hosted runners, with passwordless sudo) —
  the image's final `USER`, so neither `devcontainer.json` nor CI sets a user — joins
  the shared `cherry` network (so `cherry-pg`/`cherry-docs-pg` resolve
  by service name — `containerEnv` overrides the DB host and the docs database URL, which win
  over `.env`), and takes the Docker CLI + host socket from the `docker-outside-of-docker`
  feature so compose runs from either side without touching the host socket's permissions, and
  publishes 3000/5173 to the
  host (`runArgs`; Astro binds `0.0.0.0` by default and runs on port 5173). `.mise.toml` owns the toolchain
  (Rust, Node, pnpm, `moon`, nextest, cargo-llvm-cov, `addlicense`, the `devcontainer` CLI) and the DX tasks,
  namespaced `area:action`. The dev container image bakes the toolchain in (`tools:install`
  runs `mise install --locked` at build — `build.context` is the repo root so the image can
  read `.mise.toml` and `mise.lock`), so `deps:*` cover only application packages and
  `tools:update` bumps the toolchain and refreshes `mise.lock` (`update:all` runs both update
  tasks). That lock pins the resolved
  versions for both `linux-x64` (CI/deploy arch) and `linux-arm64` (local) so `--locked`
  works on either and a tool bump invalidates the image. `dev:exec` is the one isomorphic wrapper — inside the container
  it runs tasks under `mise exec` with a **non-login** `bash -c` (the container has no mise
  activation, so this is what puts `pnpm`/`moon`/etc. on `PATH`; a login shell would reset
  `PATH` via Debian's `/etc/profile`), and on the host it starts the container and runs the
  same through `devcontainer exec`. `postStartCommand` re-runs
  `deps:install` (app packages + `core.hooksPath`) on every start. `tools:*`, `deps:*`,
  and the project run tasks route through `dev:exec`; `.githooks/pre-commit` is the
  exception, invoking `devcontainer up`/`devcontainer exec` directly on the host so it
  needs no host mise. `stack:init` (one-time
  bootstrap: deps + `db:seed`) and `stack:up`/`stack:down` (frequent: devcontainer +
  datastores + every app's `dev` task) are the defaults; all app processes run in the
  devcontainer via `moon run :dev`, each app `dev` task persistent. The `dev:*` and
  vertical `cherry-db:*`/`cherry-deps:*`/`docs-db:*`/`docs-deps:*`/`auth:*`/`mail:*` tasks
  remain for granular control. `*:down` only stops containers (kept for fast restarts);
  `*:reset` destroys the owned containers/volumes and `stack:reset` also removes the shared
  network (`docker:network:reset`) for `stack:init` to recreate. Guard tasks make an
  out-of-place command bail with a clear message instead of failing obscurely:
  `check:host`
  (not inside the container, `devcontainer` CLI present) gates
  `dev:up`/`dev:down`/`dev:shell`, and `docker:network`
  (which depends on `check:docker`) creates the `cherry` network and gates the vertical
  `*:up`/`dev:up`/`dev:shell` tasks. Cleanup is layered: every project has a `clean` task (Rust
  `cargo clean -p <crate>`, JS drops `dist`/`*.tsbuildinfo`, and `cherry-docs` also drops `.astro/`),
  `<project>:clean` references each via `moon run <project>:clean` through `dev:exec`,
  `clean:projects` runs them all through `dev:exec`, and `clean:all` removes every
  gitignored path with `git clean -Xdf -e '!.env'` — sparing only `.env` (root and
  docs). Tasks that actually need Postgres depend on slices (`cherry-db:up`/`docs-db:up`)
  or closures (`cherry-deps:up`/`docs-deps:up`): `cherry-server:dev` uses
  `cherry-deps:up` + `auth:up`, `cherry-docs:dev` uses `docs-deps:up`, `dev:up`/`dev:shell`
  use both DB slices, and `test:integration` uses `cherry-db:up`; `test:e2e` adds
  `auth:up`. `dev:exec`,
  `tools:*`, `deps:*`, and `test-unit` stay datastore-free. `dev:shell` is marked `interactive` so mise
  hands it the TTY rather than capturing/prefixing its I/O.

## Deferred / known gaps

- **GitHub Actions CI.** Designed and previously implemented, but not currently shipped: an
  `image` job pre-built the dev-container image and a `gate` job ran the gated coverage suite
  inside it. The full workflow and its rationale are preserved in
  [`docs/plans/github-actions-ci.md`](docs/plans/github-actions-ci.md) for recreation.
- **Non-Postgres dialects (exploratory).** `cherry-render` runs on `sqlx::Any` and
  `Dialect` is enum-shaped for future backends, but cherry-core's repositories,
  sea-query builder, migrations, and `ConnectionUrl` are Postgres-specific.
- **Other A2UI renderers.** Cherry ships a React host (`@a2ui/react`); other official A2UI
  renderer hosts can consume the same `RenderedSurface` wrapped in a v1.0 `createSurface`
  message, but no non-React host is implemented here.
- **`cherry-worker`.** Renders run in-process via `tokio::spawn` and work is discovered
  by polling the view; a separate worker process is not built (cherry-core is
  consumer-agnostic and could be reused).
- **Native structured output.** `cherry-ai` injects the schema into the prompt and
  re-asks; it never sends `response_format: json_schema`. `Output::name` is prompt-only.
- **No per-test database.** `CREATE ROLE` is unguarded in the migration, so integration tests
  share the `cherry` database and clean up their own organizations. End-to-end rendering
  against a live provider is not part of the automated suites.
