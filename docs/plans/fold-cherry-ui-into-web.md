# Note — Fold cherry-ui into cherry-web

**Status:** exploratory; not decided.

## Question

Should `cherry-ui` stop being a workspace library and live inside `cherry-web` instead?

The aim is a cleaner end-to-end example: one app folder users can inspect to see how
Cherry is adopted (docs + playground + the 22 shadcn/A2UI component implementations and
catalog), rather than a demo split across `apps/` and `libs/`. Product docs can point at the
repository as the reference implementation.

## Current state

- `libs/cherry-ui` contains the 22 component implementations, `catalogue.json`, the catalog
  factory, design tokens, and styles.
- Only `apps/cherry-web` consumes it today (components, `Playground.tsx`, CSS
  `@source`/tokens, docs import samples and `cherry-ui:check` dependencies).
- The Rust side also depends on the catalog file's path:
  `libs/cherry-a2ui/moon.yml` validates it and `libs/cherry-core/moon.yml` seeds it.
- `cherry-sdk-js` and `cherry-sdk-react` are separate packages intended for independent
  consumption/publishing; they should remain separate.

## Option A — keep `cherry-ui` as its own lib

- Pros: reusable package; docs can import `createCherryCatalog`; a future user can install
  or copy it independently.
- Cons: the reference app is not self-contained; extra package/moon/pnpm plumbing; it is
  not published today, so users still copy from a lib.

## Option B — fold it into `cherry-web`

- Move components, registry, `catalogue.json`, styles/tokens into a clearly named folder
  under `apps/cherry-web` (e.g. `src/ui/`); delete the workspace package.
- Update all imports, Tailwind `@source`, package deps, moon tasks (`cherry-ui:check`
  dependencies), `cherry-a2ui` catalog validation path, and `cherry-core` seed path.
- Rewrite docs examples (`sdk/react.mdx`, `guides/embed-the-sdk.mdx`) to either inline a
  minimal catalog factory or point readers to the `cherry-web` repository folder instead
  of `import ... from 'cherry-ui'`.
- Update README/AGENTS workspace and license tables; keep the catalog JSON canonical and
  gated by `cherry-a2ui` so drift is still caught.

## Recommendation / revisit points

- Lean toward folding now that the app is renamed `cherry-web`, provided no external consumer
  is expected to import `cherry-ui` as a package.
- Revisit after the npm-publishing design decides whether a reusable component catalog is
  itself a product; if so, keep or re-extract `cherry-ui` rather than losing the package
  boundary.
- This is intentionally a note, not a committed refactor.
