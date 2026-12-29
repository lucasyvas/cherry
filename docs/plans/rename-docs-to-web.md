# Plan — cherry-web onboarding, demo provisioning, and OIDC credentials

**Status:** rename (`58d8f41`) and `cherry-ui` fold are complete; authorization, onboarding,
demo provisioning, and credentials not started. The canonical reference catalogue lives at
`apps/cherry-web/src/ui/catalogue.json`, unblocking this plan.

## Goal

`cherry-web` is both the product documentation site and the authenticated web surface where a
new user bootstraps their own access: create an organization, initialize a playground demo
with their own AI provider credentials, and create scoped OIDC client credentials.

Remove the shared tenant-zero/default-policy demo path. A new principal has no implicit org
access; the demo is provisioned per user through a `cherry-web` backend route that calls the
main Cherry API on the user's behalf. A local mise shortcut remains for development and must
produce the same demo shape as the web onboarding flow.

## Rename (done)

- `apps/cherry-docs` → `apps/cherry-web`; package, moon tasks, OIDC client (`Cherry Web`),
  browser auth keys (`cherry-web:auth:*`), fixtures, edit links, docs, and comments updated.
- Compose service/volume/environment names settled: `cherry-web-pg`, `cherry-web-pg-data`,
  `cherry_web`, `CHERRY_WEB_DATABASE_URL`; profiles `cherry`, `cherry-web`, `cherry-web-db`.
- `cherry-web-db` remains a standalone slice because `db:seed` and `dev:up` boot the demo
  datastore without the auth stack; `test:all` does not need it.
- Product docs remain product-only under `apps/cherry-web/src/content/docs/**`; setup and
  implementation notes stay in README/AGENTS.

## Authorization model

### Retire implicit default policy assignment

- Remove `/v1/auth/me` default-policy side effects; `resolve` only provisions the principal.
- Remove `is_default`, `assign_default_policies`, their repository/API plumbing, tests, and
  OpenAPI text.
- Remove the demo policy fixture and `register-policy` task path
  (`apps/cherry-web/fixtures/policy.sql`).
- Keep the generic policy tables for explicit assignments; only automatic/default assignment
  goes away.

### Versioned JSONB policy documents

- `policies` keeps `id`, `org_id`, `name`, a versioned `document jsonb`, audit columns, and
  soft delete. `principal_policies` remains the assignment table. Drop `policy_scopes`.
- Documents are a minimal, versioned, tagged union with exactly two shapes initially:
  - `scopes`: an explicit list of org-scoped Cherry scopes;
  - `org_admin`: no scope list; full org access.
- Keep the document deliberately declarative. Do not add conditions, deny rules, attribute
  matching, or a custom DSL. If requirements exceed these two shapes before Cedar, adopt
  Cedar rather than extending the format.
- Validate documents strictly on write (known version/type, known scopes, no duplicates or
  unknown fields). On read, an invalid or unsupported document fails closed for that policy
  and is logged; it never grants access.
- Keep direct `principal_grants` relational. Effective org access is:
  - assigned live `org_admin` policy → every current and future org-scoped action;
  - otherwise direct `principal_grants` ∪ scopes from assigned live `scopes` policies.
- Put authorization behind one evaluator seam used by `AuthContext` and handlers. Handlers
  call an org/action authorization operation and never inspect grants or policy documents
  directly. Global `admin` remains a separate bypass. The current adapter reads Postgres;
  a Cedar-backed evaluator can replace it later by translating scopes to actions, orgs to
  resources, and policies/assignments to Cedar policies and entity memberships. Do not
  introduce Cedar now; keep table-driven decision tests as the migration contract.

### Migration and backfill

- Convert each existing live policy's `policy_scopes` into a versioned `scopes` document;
  retain existing `principal_policies` assignments as explicit assignments. Drop `is_default`
  and `policy_scopes`; do not auto-assign converted policies to any new principal.
- Add the `principal_scopes` storage and backfill `organization_create` to existing live
  principals (the credentials domain does not exist yet, so no credential principal is
  affected).
- Create the system `org_admin` policy for every existing organization. Assign it to the
  organization's live `created_by` principal when that creator still exists, so existing
  organizations have an org admin without any owner column.

### `org_admin` and organization lifecycle

- Each organization has one system-managed `org_admin` policy row, created atomically with
  the organization. The creator is assigned it in the same transaction.
- The policy is not editable, renameable, deletable, or assignable through generic policy
  controls. Its assignment is what stores which organizations a principal administers:
  joining live assignments to `org_admin` policies yields the set of `policies.org_id`s.
- `org_admin` is a wildcard over scopes **inside its owning organization only**, including
  future scopes. It grants nothing in other organizations and unlocks no global-admin
  routes.
- There is no owner column on `organizations`, no membership table, and no `org_admin` claim
  column. `created_by` is audit metadata only and confers no access if the policy assignment
  is removed.
- Multiple principals may hold the `org_admin` policy. Transfer is adding the assignment to
  a successor and then removing it from the predecessor. Removing the last admin is
  rejected. Admin-add/remove APIs and UI are deferred, but the data model supports them.
- `org_admin` may rename its organization. Organization deletion remains global-admin-only
  and is a support action.

### Self-serve organization creation

- Add a principal-level `organization_create` capability, because organization creation has
  no org context and cannot be represented by an org-scoped grant or org-owned policy.
- Store principal-level scopes separately from org grants/policies (for example a
  `principal_scopes` table, admin-only RLS), load them into the principal auth context, and
  expose `can_create_organization` (or the principal scopes) on `/v1/auth/me`.
- Principals provisioned through the ordinary auth flow receive `organization_create`.
  API credential principals are inserted through credential creation without it; credentials
  can never be granted this capability. The credential-assignable scope discovery endpoint
  excludes it and any future organization-management capabilities.
- `POST /v1/organizations` requires the global `admin` claim or `organization_create`.
  Creation atomically inserts the organization, its `org_admin` policy, and the creator's
  assignment. There is no approval step and no rate limit.
- Organization list/get/delete remain global-admin-only for now. Rename authorizes global
  `admin` or `org_admin` for the target organization. `/v1/auth/me` is how signed-in users
  list the organizations they can access.

### `/v1/auth/me` and scope discovery

- `GET /v1/auth/me` is side-effect free and returns the principal, global admin flag,
  create-organization capability, and accessible organizations with their `org_admin` flag
  and effective scopes. Effective scopes for an org admin may report the current scope set
  alongside `org_admin: true`; authorization still uses the wildcard.
- The app is the demo marker: an organization contains the demo when it has an app named
  `cherry-demo`. Organization rows carry no demo flag.
- Add `GET /v1/auth/scopes` backed by the Rust scope catalogue. It returns the ordered,
  credential-assignable org scopes with stable names and UI descriptions. `cherry-web` renders
  credential scope selection from this response; scope names are never hardcoded in the web
  app.
- `cherry-web` auth callback keeps calling `/v1/auth/me` to resolve the principal; update
  comments/UI expectations that assumed seeded default policies.

## Playground demo provisioning

### Discovery and lifecycle

- Identify an existing demo by the fixed app name **`cherry-demo`**. Scan the orgs returned by
  `/v1/auth/me` for an app named `cherry-demo`.
  - If found and its resource configuration equals the expected demo configuration, open the
    playground against that org/app/database.
  - If not found, show an **Initialize demo** action.
  - If found but its configuration does not match expectations, force a **Reinitialize
    demo** action. There is no partial repair mode: reinitialization tears down the demo
    resources and rebuilds the expected configuration from scratch.
  - `cherry-demo` is reserved by `cherry-web`. If an existing app with that name does not
    match, reinitialization warns that it will delete/replace the app named `cherry-demo` and
    requires explicit user confirmation before proceeding (the API requires an explicit
    confirmation flag; no accidental wipe).
- Demo is disposable and validation is **configuration equality only**:
  - the app exists, has an existing bound model, and binds a catalogue whose latest version
    equals the canonical catalogue for that catalogue id;
  - the organization has the expected `demo` database binding with `public` schema and
    `POSTGRES` dialect;
  - provider URL/model/key values are user input and are not compared with constants; the
    model/key are not exercised;
  - no database connection, table probe, model call, or secret comparison runs. Datasource
    availability, roles, and dataset seeding are operator responsibilities and are not
    reported by demo health;
  - any missing or mismatched configuration means the demo is not usable until reinitialized.
- Reinitialization is destructive only for demo-owned resources: the demo app and its views,
  plus the demo database/model/catalogue entries created for the demo. Do not delete
  unrelated user orgs or apps. Passive status checks must not mutate resources; a
  user-created `cherry-demo` app is only cleaned up on explicit reinitialization.
- Deleting or modifying the demo database binding is allowed; it makes configuration
  mismatched and reinitialization recreates it from server config.
- Playground stops relying on hardcoded `PUBLIC_CHERRY_ORGANIZATION_ID`,
  `PUBLIC_CHERRY_APP_ID`, and `PUBLIC_CHERRY_DATABASE`; it uses the org/app/database ids
  returned by the demo status/initialize API. Keep auth and API base config only.

### User inputs and provider credentials

- `cherry-web` asks the signed-in user for their own OpenAI-compatible provider config on
  demo initialization: base URL, model name, and API key (key required, write-only).
- The operator's `CHERRY_AI_API_KEY` is not used for deployed demo provisioning. Each demo
  gets a model binding created with the user's key via the main API; core encrypts it in the
  secrets store and never returns it. `cherry-web` never logs or persists the key.
- The web backend forwards the user's OIDC bearer token to the main Cherry API for normal
  org/resource calls; no shared Cherry admin credential is exposed to the browser.

### Web backend route and runtime

- Fold complete: the canonical catalogue lives at
  `apps/cherry-web/src/ui/catalogue.json` inside the single reference UI directory. A shared
  demo recipe module in `cherry-web` imports that JSON statically so Astro/Vite bundles it
  into the server build; no runtime filesystem lookup or extra image copy is needed. The
  dev wrapper imports the same module/file.
- Add `@astrojs/node` in standalone mode. Keep Starlight documentation pages prerendered and
  make `/api/demo` an on-demand route. Deploy `cherry-web` as a Node service, not a static
  site; expose `/health` for the platform check.
- Serve the browser and API same-origin without CORS: the Node server reverse-proxies
  `/v1/*` and `/api/docs` to the Cherry API (forwarding bearer tokens, status, and bodies),
  while `/api/demo` is handled locally. Normalize browser API calls to the same-origin `/v1`
  prefix so `/api/demo` does not collide with proxied paths; keep the dev proxy aligned.
- Browser-safe configuration (OIDC issuer/client/redirect URIs) is baked at build time per
  environment. Server-only values are read at runtime from the environment: the upstream
  Cherry API URL and `CHERRY_WEB_DEMO_DATABASE_URL` (read-only demo DB URL). Never send the
  demo DB URL to the browser.
- The route owns the app-specific demo recipe and orchestrates the main API:
  1. Ensure/reuse an organization (create via the self-serve org endpoint when none exists)
     and resolve the user's grants.
  2. Create the components catalogue from the canonical bundled catalogue JSON.
  3. Create the app named `cherry-demo`, bound to the catalogue.
  4. Register the `demo` database binding (`public` schema, `POSTGRES` dialect) pointing to
     the server-side read-only demo DB URL.
  5. Create a model binding from the user's provider inputs using the main API and bind it
     to the demo app.
  6. Return the resolved org/app/database/model ids to the playground.
- `POST /api/demo` either initializes a missing demo or fully reinitializes a mismatched
  one: clean up demo-owned resources, then create the expected configuration. There is no
  incremental repair path; reinitialization takes the provider config again (write-only key)
  and must leave the resulting config matching expectations, or return an error. Deleting an
  existing `cherry-demo` app requires the caller's explicit confirmation flag.
- All hardcoded demo setup belongs in this shared `cherry-web` recipe/config: app name,
  database binding name/schema/dialect, canonical catalogue source, and fixture/data recipe.
  Do not hardcode scope names or credential choices in the web app.
- `cherry-web` owns the fixture catalogue/demo recipe; core/server stay generic and gain
  only generic APIs (self-serve org creation, principal org listing, policy/organization
  authorization, scopes discovery, credential creation).

### Demo database and permissions

- The demo database is operator-owned and shared across demo orgs: one prefilled Postgres
  dataset (`cherry-web-pg` locally, managed Postgres in deployment). It is loaded out-of-band
  by dev/deploy bootstrap using a write role; Cherry renders through a **read-only role**
  URL.
- No special demo database or policy is needed: each demo org gets an ordinary org-scoped
  database binding to the shared read-only URL. Users may delete/re-point the binding or
  delete the demo app; reinitialization recreates the binding from `cherry-web` config.
- The operator owns datasource/role/dataset health. Demo status never probes the datasource
  and does not attempt to diagnose or repair the operator dataset; missing or corrupt data is
  recovered by an operator/bootstrap reseed. Reinitialization rebuilds only the Cherry
  resources and binding.

### Local development shortcut

- Keep a mise-backed development shortcut (e.g. `mise run db:seed` /
  `cherry-web:seed-demo`) as the default local bootstrap. Do not run mise scripts in the
  deployed web flow.
- Dev and web flows must intersect on everything except credential source:
  - same `cherry-demo` app name, demo database binding name/schema/dialect, catalogue source,
    model binding shape, fixture data, and resulting org scopes;
  - same shared provisioning definition/module in `cherry-web` (thin dev CLI/script wrapper
    vs server route) so names/order/cleanup cannot drift;
  - dev wrapper supplies provider config from root `.env` / mise (`CHERRY_AI_*`) and a dev
    identity/token; the web route supplies the signed-in user's bearer token and browser
    inputs;
  - remove policy registration from dev tasks; keep demo-data loading and datasource
    registration aligned with shared read-only/operator DB setup.
- Local playground discovery uses the same app-name lookup, so no hardcoded demo org/app ids
  are needed in dev either.
- The legacy `cherry-web:seed` web-demo task is not the demo provisioner after this change.
  Keep the core CLI only as a generic seed tool if still useful (its concrete sample
  invocation lives in `cherry-web`); local and deployed web demos both use the shared
  `cherry-web` recipe.

## Account page and OIDC client credentials

### Account page

- Add an authenticated account page at `/account` (inside the Starlight content tree as an
  MDX page with a client-only React island like the playground; only `/auth/callback` stays
  standalone) reusing the OIDC Authorization Code + PKCE flow in `src/lib/auth.ts`:
  1. Signed-out: explain and start sign-in.
  2. Signed-in: create/list accessible orgs, initialize/reinitialize the playground demo,
     and create scoped OIDC client credentials.
- Credentials UI is separate from the user's AI provider key. Add links from Getting Started
  and the playground to the account page. Docs may describe the user workflow as product
  docs; setup commands remain out of docs pages.

### Credential model and first-pass API

- API credentials are **OIDC clients**, not Cherry-issued API tokens. On the current Zitadel
  setup a credential is a machine user with JWT access tokens and client-credentials grant;
  each credential gets its own Cherry principal whose subject is the machine user id. The
  creating human owner does not confer access on the credential.
- Add a `credentials` domain in core (`schema`/`model`/`error`/`repository`/`service`) and a
  thin server controller/routes, plus a migration. The credential record links org, name,
  credential principal, external IdP subject, client id, granted policy, creator/audit, and
  timestamps. Do not store or log the client secret anywhere in Cherry.
- First pass exposes only scope discovery and creation:
  - `GET /v1/auth/scopes` — authenticated discovery of credential-assignable org scopes from
    the Rust scope catalogue, including names and UI descriptions; web renders the selection
    from this response.
  - `POST /v1/credentials` — org-header scoped, requires org admin (global admin bypasses);
    accepts a name and a non-empty subset of the discovered scopes.
  - listing, reading, deleting, revoking, rotating, and expiring credentials are deferred.
- Credential creation validates scopes against the Rust-owned credential-assignable set.
  Credentials cannot receive `org_admin`, `organization_create`, or any organization-level
  capability; those scopes never appear in discovery and are rejected on create.
- Creation runs in this order:
  1. create the Zitadel machine user without a secret (subject known, no token mintable yet);
  2. in one database transaction create the dedicated Cherry principal, credential record, a
     normal `scopes` policy document in the credential's organization with the selected
     scopes, and its `principal_policies` assignment;
  3. issue the Zitadel client secret server-side.
  It does not create direct grants, `org_admin`, or principal capabilities; the credential is
  authorized like any other principal through policy evaluation.
- The response returns credential metadata plus client id and client secret once. The secret
  is never returned again and is never stored or logged by Cherry. If the database step fails
  after machine-user creation, best-effort delete the unsecreted machine user. If secret
  issuance fails or the response is lost, the credential exists but has no usable secret (or
  an unrecoverable one) and the user can create another; lifecycle management is deferred.
- Server configuration needs a Zitadel Management API provisioning identity. Local uses the
  existing PAT; production uses a dedicated least-privilege service account/token supplied
  through server-only config (never the root IAM_OWNER PAT). This identity can create machine
  users and issue client secrets; it is not exposed to the browser.
- No rate limit or approval gate is introduced. Organization creation is guarded by
  `organization_create`; credentials do not receive it and cannot call `POST
  /v1/organizations`.

## Deployment wiring

- `docs/plans/render-deployment.md` must be updated from its static-web assumption: the web
  image runs the Astro Node standalone server with its built client/server output and
  production modules; `/health` is the web HTTP check.
- Browser-safe web config: same-origin API base (`/v1`), OIDC issuer/client/redirect URIs,
  and other public settings baked at build time per environment. Remove local defaults from
  production builds.
- Runtime server-only web env: upstream Cherry API URL and
  `CHERRY_WEB_DEMO_DATABASE_URL` (read-only role). Never expose the demo DB URL or any admin
  credential to the browser.
- Main Cherry server env gains Zitadel provisioning settings for credential creation if they
  are not already part of auth config. Hosted OIDC redirect/post-logout URIs point at the web
  origin. Production must not run demo seeding; demo data/role bootstrap is out-of-band.

## Deferred

- Credential listing/read metadata, deletion, revocation, rotation, overlap, expiry, and
  quotas. Creation remains safe because the credential record, policy, and principal are
  created together and secrets are never stored in Cherry.
- Organization admin add/remove/transfer APIs and UI; the `org_admin` policy-assignment model
  supports them, and last-admin protection belongs with those operations.
- Generic policy CRUD APIs. Only system-managed `org_admin` policies and credential-created
  `scopes` policies are written in the first pass.
- Cedar migration. The evaluator seam, action-like scopes, resource-like orgs, and JSONB
  policy documents are the migration contract; implementation is explicitly later.
- Demo datasource probes, render probes, dataset validation, and automatic reseeding.
- Organization-creation or credential-creation approval/rate limits. The only gate is that
  credentials cannot hold `organization_create`.

## Open questions

None blocking.

## Acceptance

- No default policies attach at sign-in; `/v1/auth/me` has no side effects; the demo policy
  fixture and `register-policy` task are gone; new interactive principals have
  `organization_create` but no implicit org scopes until granted or they create an org.
- `policies` stores a versioned JSONB document; there is no `policy_scopes` or `is_default`;
  `org_admin` is a system policy per org with no owner column/membership table; its
  assignment set determines admin orgs; global admin remains separate.
- A signed-in user can create an organization and becomes its `org_admin` through policy
  assignment; org admins can rename their own org, cannot delete it, and cannot reach other
  orgs or global-admin routes. Organization deletion stays support/global-admin only.
- A signed-in user can initialize the playground demo by supplying their own AI provider
  config; the demo is discovered by the app name `cherry-demo`, uses their key (never
  returned or logged), and renders against the shared read-only demo database via a binding
  created from the server-side URL.
- Demo status performs configuration equality checks only — no DB/model probe, no secret
  comparison; deleting the demo binding/app or misconfiguring demo resources makes validation
  fail and forces an explicit reinitialize; reinitialization requires confirmation before
  deleting an existing `cherry-demo` app, rebuilds the full expected demo config, and touches
  only demo-owned resources.
- Local mise/demo shortcut yields the same org/app/catalogue/model/database/fixture shape as
  the web route without any default policy, and the playground no longer depends on
  hardcoded tenant-zero org/app IDs.
- The account page can create a scoped OIDC credential: scopes come from
  `GET /v1/auth/scopes` (no hardcoded scope list in the web app), creation returns client id
  and client secret once, and Cherry stores no secret and no client secret in logs. The
  credential principal is authorized by a normal `scopes` policy, can use its granted org
  scopes, and cannot create organizations or receive org-level capabilities.
- `cherry-web` builds and serves documentation plus `/api/demo` from an Astro Node server;
  browser API traffic stays same-origin via proxy (no CORS dependency), and the production
  image/config work without mise or an operator AI key.
- The `cherry-ui` fold is complete; the canonical catalogue lives in the single
  `apps/cherry-web/src/ui` reference directory, its validation/seed paths are updated, and
  the shared demo recipe imports it statically.


