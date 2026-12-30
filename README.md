# Cherry

Cherry is a **server-driven UI compiler that produces A2UI v1.0 surfaces**: a model turns an
intent into a validated UI layout by querying an organization's database through tools, and
the surface is materialized on read from a read-only query, never stored. Cherry is B2B,
multi-tenant, and self-hosted.

[`cherry-web`](apps/cherry-web) is the web app and reference consumer — it serves the
product documentation, the playground, and an account page for onboarding, demo provisioning,
and scoped API client credentials.

- **Web app (docs + playground + account):** [`apps/cherry-web`](apps/cherry-web) (served at
  `127.0.0.1:5173` in dev; Node standalone server in production).
- **Architecture & invariants:** [`AGENTS.md`](AGENTS.md).

## Workspace

| Crate / package | Kind | Role |
|---|---|---|
| [`cherry-a2ui`](libs/cherry-a2ui) | lib | A2UI v1.0 catalog and surface contracts: JSON Schema catalogs, validated flat component surfaces, `createSurface` messages, and a `catalog validate` CLI |
| [`cherry-ai`](libs/cherry-ai) | lib | Provider-agnostic facade over any OpenAI-compatible endpoint: one `generate()` with tools, stop conditions, and schema-emulated structured output |
| [`cherry-render`](libs/cherry-render) | lib | Intent → A2UI agent loop over `cherry-ai` (AI provider, DB tools, catalog validation) plus query materialization |
| [`cherry-core`](libs/cherry-core) | lib | Shared app layer: domains, RLS + scoped transactions, secrets, config, and programmatic migrations. Stops at the service layer |
| [`cherry-server`](apps/cherry-server) | bin | Axum v1 HTTP API, envelope, extractors, composition root; also re-surfaces `migrate` |
| [`cherry-sdk-js`](libs/cherry-sdk-js) | pkg | Framework-agnostic TypeScript HTTP client returning materialized A2UI surfaces |
| [`cherry-sdk-react`](libs/cherry-sdk-react) | pkg | React host for the official `@a2ui/react` renderer, wiring `cherry.reloadView` filter actions |
| [`cherry-web`](apps/cherry-web) | app | Astro/Starlight web app with product documentation, the embedded A2UI playground, the account page, and the reference shadcn catalog under `src/ui` |

## Getting started

Prerequisites: Docker and [mise](https://mise.jdx.dev/).

Create the local environment files from their examples (both are gitignored):

```sh
cp .env.example .env
cp apps/cherry-web/.env.example apps/cherry-web/.env
```

The root `.env` configures local development — Postgres, the encryption key, and the AI
provider. Set `CHERRY_AI_API_KEY` to render layouts; the rest works as-is in the devcontainer,
which overrides the datastore hosts. `.env.example` groups the common variable names, the
local-only values, and the deploy-only values for `.env.production` and Render in separate
blocks.

Then bring everything up:

```sh
mise run stack:init   # one-time: install deps, migrate, seed demo data, run every app
mise run stack:up     # frequent: devcontainer + datastores + every app
mise run stack:down   # stop everything (containers and volumes are kept)
mise run stack:reset  # destructive: wipe the devcontainer, DB volumes, and network
```

The API serves `127.0.0.1:3000` (Scalar docs at `/api/docs`) and the web app serves
`127.0.0.1:5173`. The stack also starts local auth and mail capture: Zitadel's hosted
login/register is at `127.0.0.1:8080`, and Mailpit's inbox is at `127.0.0.1:8025`.
`cherry-web:up` starts the full web dependency closure, runs `cherry-core:bootstrap`, registers
the web OIDC client (and its server-only provisioning config), and refreshes
`apps/cherry-web/.env`.

`db:seed` runs the single `cherry-web:db-seed` moon workflow. It migrates Cherry, runs
`cherry-web:seed` with `fixtures/demo/seed.sql` to place the `cherry-demo` app, catalogue,
database binding, and model in the default `Cherry` organization using fixed ids and the
root `.env` provider settings, then runs `cherry-web:provision-db` to ensure the
`cherry_web` role/database/grants and `cherry-web:load-data` to load the shared demo
dataset into `cherry_web`. Moon talks to Postgres directly through the configured env;
mise owns the compose database and devcontainer orchestration. The local Zitadel human admin
(`admin@cherry.local`) is `CHERRY_AUTH_ADMIN_SUBJECT`; signing in as that user opens the
ready-to-go playground demo in the default organization. Other users sign up from the web
app, follow the activation email in Mailpit, then create their own organization and
initialize its playground demo from **Account** or **Playground** with their own provider key
through the shared web recipe.

Compose profiles mirror vertical dependency closures: `cherry-db` (`cherry-pg`), `cherry`
(`cherry-pg` today, hosting both the `cherry` and `cherry_web` databases), `cherry-web`
(the full web closure), `auth` (`zitadel-pg`, `zitadel`, `zitadel-login`, `traefik`, plus
`mailpit`), and `mail` (`mailpit`). `*:up` starts a closure; `*:down`/`*:reset` only tear
down the vertical's owned services; `stack:*` composes them all.

Commits run `.githooks/pre-commit` inside the devcontainer; `stack:init` (or a container
start) sets `core.hooksPath`. Host commits need Docker and the `devcontainer` CLI
(installed by `mise`).

## Testing

Tests run through moon via mise (nextest for Rust; see [`.config/nextest.toml`](.config/nextest.toml)):

```sh
mise run test:doc           # doctests only
mise run test:unit          # fast: no datastore
mise run test:integration   # cherry-core service-level rollback tests (Postgres)
mise run test:e2e           # cherry-server e2e tests against local Zitadel + Postgres
mise run test:all           # everything (gated)
```

The partial tasks accept moon flags to scope by changed projects, e.g. `mise run test:unit --affected`.
The DB-backed suites depend on `cherry-core:migrate` and start the compose datastores. E2E
tests additionally require `mise run auth:up` (local Zitadel, its provisioning PAT in
`.auth/pat`, and the web-owned OIDC client); the harness dynamically provisions and cleans
up real Zitadel machine users.
Test tasks set `cache: false` — a cached test is a silent skip — while `check`/`clippy` stay
cacheable. Every Rust task pulls in the workspace `rust-manifest` file group so a dependency
bump marks its crates affected; JS tasks do the same via `pnpm-manifest`.

## Client SDK packages

The JS SDKs publish to npm as `@cherrytop.ai/sdk-js` and `@cherrytop.ai/sdk-react`. Build, pack,
and publish through mise:

```sh
mise run npm:login              # interactive npm login in the devcontainer
mise run npm:build              # build both packages to dist/
mise run npm:pack               # pack tarballs into .tmp/js-pack/
mise run npm:publish:dry-run    # build and dry-run publish
mise run npm:publish            # login + build + publish
```

`mise run npm:publish` runs the interactive login step first, then builds and publishes both
packages; pnpm prompts for OTP. The login step prints a URL to open in your host browser.
Releases bump both minor versions together and are tagged `js-v<version>` after publishing.

## License

Cherry uses a **split license** so that the client integration surface can be embedded in
proprietary applications, while the service and engine remain copyleft.

| Path | License |
|---|---|
| `apps/cherry-server`, `libs/cherry-core`, `libs/cherry-render`, `libs/cherry-ai`, `apps/cherry-web`, and repo tooling | [AGPL-3.0-or-later](LICENSE) |
| `libs/cherry-a2ui`, `libs/cherry-sdk-js`, `libs/cherry-sdk-react` | [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE) |

The server and engine are AGPL-3.0-or-later: running a modified Cherry as a network
service obliges you to offer the corresponding source. The client SDK and the A2UI contract
crate are dual-licensed MIT OR Apache-2.0 (choose either), so you can ship them inside a
closed-source host. The permissive packages depend only on permissively licensed code,
never on the AGPL crates.

There is **no CLA**. You keep the copyright to your contributions, which are accepted
under the license already covering the files you change.
