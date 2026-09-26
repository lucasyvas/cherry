# Cherry

Cherry is a **server-driven UI (SDUI) compiler**. A model compiles an intent into a
validated UI layout by querying an organization's database through tools; the layout is
reconstructed on read from a read-only query, never stored. Cherry is B2B, multi-tenant,
and self-hosted. The project is **tenant zero**: [`cherry-playground`](apps/cherry-playground)
is the dog-food reference consumer that renders tenant zero's seeded `cherry` app over HTTP.

See [`AGENTS.md`](AGENTS.md) for the architecture and the invariants the code is built around.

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
| [`cherry-ui`](libs/cherry-ui) | pkg | shadcn (Base UI) components and the slug → renderer registry |
| [`cherry-playground`](apps/cherry-playground) | app | Vite/React pure SDUI renderer; dog-food consumer of tenant zero |

## Getting started

Prerequisites: Docker and [mise](https://mise.jdx.dev/).

Create the local environment files from their examples (both are gitignored):

```sh
cp .env.example .env
cp apps/cherry-playground/.env.example apps/cherry-playground/.env
```

The root `.env` configures the server — Postgres, the encryption key, and the AI provider.
Set `CHERRY_AI_API_KEY` to render layouts; the rest works as-is in the devcontainer, which
overrides the datastore hosts. `apps/cherry-playground/.env` points the playground at tenant
zero's seeded app.

Then bring everything up:

```sh
mise run stack:init   # one-time: install deps, migrate, seed, run every app
mise run stack:up     # frequent: devcontainer + datastores + every app
mise run stack:down   # stop everything (containers and volumes are kept)
mise run stack:reset  # destructive: wipe the devcontainer, DB volumes, and network
```

The API serves `127.0.0.1:3000` (Scalar docs at `/api/docs`) and the playground serves
`127.0.0.1:5173`.

## License

Cherry uses a **split license** so that the client integration surface can be embedded in
proprietary applications, while the service and engine remain copyleft.

| Path | License |
|---|---|
| `apps/cherry-server`, `libs/cherry-core`, `libs/cherry-render`, `libs/cherry-ai`, `libs/cherry-ui`, `apps/cherry-playground`, and repo tooling | [AGPL-3.0-or-later](LICENSE) |
| `libs/cherry-sdk`, `libs/cherry-sdui`, `libs/cherry-sdk-js`, `libs/cherry-sdk-react` | [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE) |

The server and engine are AGPL-3.0-or-later: running a modified Cherry as a network
service obliges you to offer the corresponding source. The client SDK and the open SDUI
schema are dual-licensed MIT OR Apache-2.0 (choose either), so you can ship them inside a
closed-source host. The permissive packages depend only on permissively licensed code,
never on the AGPL crates.

There is **no CLA**. You keep the copyright to your contributions, which are accepted
under the license already covering the files you change.
