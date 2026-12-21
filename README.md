# Cherry

Cherry is a **server-driven UI (SDUI) compiler**: a model turns an intent into a validated UI
layout by querying an organization's database through tools, and the layout is reconstructed
on read from a read-only query, never stored. Cherry is B2B, multi-tenant, and self-hosted.

The project is **tenant zero**: [`cherry-docs`](apps/cherry-docs) is the product
documentation site and dog-food reference consumer — it renders tenant zero's seeded `cherry`
app over HTTP, with a playground built in.

- **Product documentation:** [`apps/cherry-docs`](apps/cherry-docs) (served at
  `127.0.0.1:5173` in dev).
- **Architecture & invariants:** [`AGENTS.md`](AGENTS.md).

## Workspace

| Crate / package | Kind | Role |
|---|---|---|
| [`cherry-sdui`](libs/cherry-sdui) | lib | The open SDUI schema: typed `Catalogue`, loosely-typed node trees, parse-don't-validate conversion, a static node schema, and a `catalogue validate` CLI |
| [`cherry-ai`](libs/cherry-ai) | lib | Provider-agnostic facade over any OpenAI-compatible endpoint: one `generate()` with tools, stop conditions, and schema-emulated structured output |
| [`cherry-render`](libs/cherry-render) | lib | Intent → SDUI agent loop over `cherry-ai` (AI provider, DB tools, catalogue type-checking) plus `materialize` |
| [`cherry-core`](libs/cherry-core) | lib | Shared app layer: domains, RLS + scoped transactions, secrets, config, programmatic migrations, and seed. Stops at the service layer |
| [`cherry-server`](apps/cherry-server) | bin | Axum v1 HTTP API, envelope, extractors, composition root; also re-surfaces `migrate` |
| [`cherry-sdk`](libs/cherry-sdk) | lib | Client SDK core in Rust: parses a catalogue and tree into a render plan; compiled to WASM |
| [`cherry-sdk-js`](libs/cherry-sdk-js) | pkg | Framework-agnostic TS layer over the WASM core: plan types, `CherryStore` runtime, parsing, HTTP client |
| [`cherry-sdk-react`](libs/cherry-sdk-react) | pkg | React binder: component registry, `SduiView`, and the `CherryStore` binding |
| [`cherry-ui`](libs/cherry-ui) | pkg | shadcn (Base UI) components, the slug → renderer registry, and the design tokens |
| [`cherry-docs`](apps/cherry-docs) | app | Astro/Starlight documentation site with the embedded SDUI playground; dog-food consumer of tenant zero |

## Getting started

Prerequisites: Docker and [mise](https://mise.jdx.dev/).

Create the local environment files from their examples (both are gitignored):

```sh
cp .env.example .env
cp apps/cherry-docs/.env.example apps/cherry-docs/.env
```

The root `.env` configures the server — Postgres, the encryption key, and the AI provider.
Set `CHERRY_AI_API_KEY` to render layouts; the rest works as-is in the devcontainer, which
overrides the datastore hosts.

Then bring everything up:

```sh
mise run stack:init   # one-time: install deps, migrate, seed, run every app
mise run stack:up     # frequent: devcontainer + datastores + every app
mise run stack:down   # stop everything (containers and volumes are kept)
mise run stack:reset  # destructive: wipe the devcontainer, DB volumes, and network
```

The API serves `127.0.0.1:3000` (Scalar docs at `/api/docs`) and the docs site serves
`127.0.0.1:5173`.

Commits run `.githooks/pre-commit` inside the devcontainer; `stack:init` (or a container
start) sets `core.hooksPath`. Host commits need Docker and the `devcontainer` CLI
(installed by `mise`).

## Testing

Tests run through moon via mise (nextest for Rust; see [`.config/nextest.toml`](.config/nextest.toml)):

```sh
mise run test:doc           # doctests only
mise run test:unit          # fast: no datastore
mise run test:integration   # cherry-core service-level rollback tests (Postgres)
mise run test:e2e           # cherry-server real-router smoke tests (Postgres)
mise run test:all           # everything (gated)
```

The partial tasks accept moon flags to scope by changed projects, e.g. `mise run test:unit --affected`.
The DB-backed suites depend on `cherry-core:migrate` and start the compose datastores. Test
tasks set `cache: false` — a cached test is a silent skip — while `check`/`clippy` stay
cacheable. Every Rust task pulls in the workspace `rust-manifest` file group so a dependency
bump marks its crates affected; JS tasks do the same via `pnpm-manifest`.

## License

Cherry uses a **split license** so that the client integration surface can be embedded in
proprietary applications, while the service and engine remain copyleft.

| Path | License |
|---|---|
| `apps/cherry-server`, `libs/cherry-core`, `libs/cherry-render`, `libs/cherry-ai`, `libs/cherry-ui`, `apps/cherry-docs`, and repo tooling | [AGPL-3.0-or-later](LICENSE) |
| `libs/cherry-sdk`, `libs/cherry-sdui`, `libs/cherry-sdk-js`, `libs/cherry-sdk-react` | [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE) |

The server and engine are AGPL-3.0-or-later: running a modified Cherry as a network
service obliges you to offer the corresponding source. The client SDK and the open SDUI
schema are dual-licensed MIT OR Apache-2.0 (choose either), so you can ship them inside a
closed-source host. The permissive packages depend only on permissively licensed code,
never on the AGPL crates.

There is **no CLA**. You keep the copyright to your contributions, which are accepted
under the license already covering the files you change.
