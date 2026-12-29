# Plan — Publish cherry-sdk-js and cherry-sdk-react to npm

**Status:** proposed; design review needed before publishing.

## Goal

Create a mise-managed lifecycle for building, packing, dry-running, and publishing the two
client packages to npm. Publishing is on hold until the package boundary and a light API
redesign are reviewed.

## Current state

- `libs/cherry-sdk-js` and `libs/cherry-sdk-react` are both `private: true`, version `0.1.0`,
  dual-licensed MIT OR Apache-2.0, and export source TypeScript (`./src/index.ts`) directly;
  `tsconfig` is `noEmit`, and there is no build/pack/publish task.
- `cherry-sdk-react` depends on `cherry-sdk-js: workspace:*`, `@a2ui/react`,
  `@a2ui/web_core`, `zod`, and peers on `react`/`react-dom`.
- `cherry-sdk-js` has no runtime dependencies.
- Moon currently only runs `check` and `clean` for both packages.

## Light redesign before publishing

- Review the public API surface (`CherryClient`, config/defaults, load/create methods,
  `RenderedSurface` types, React props and error handling); remove accidental internals and
  settle naming before the first npm version.
- Decide package names/scope (existing names vs a scoped name), semver starting version,
  compatibility/engines, READMEs, repository/homepage/bugs metadata, and `files` lists.
- Add real build output (ESM, and decide whether CJS is needed) plus declaration files,
  sourcemaps, and an `exports` map pointing at `dist`, not `src`. Remove `private: true`
  only at release time. Ensure licenses/READMEs are included in the tarball.
- Validate the packed tarballs in a clean temporary consumer project, not only in the
  workspace (`pnpm pack`, install, import in Node and a React host).

## Revisit the A2UI dependency boundary

This needs an explicit decision before publishing:

- `cherry-sdk-react` currently installs `@a2ui/react`, `@a2ui/web_core`, and `zod` as its
  own dependencies. Decide which are **core dependencies** and which should be **peer
  dependencies** so the host app controls one React/A2UI/Zod copy and avoids duplicate
  instances.
- Likely candidates: keep `react`/`react-dom` as peers as today; consider `@a2ui/react`,
  `@a2ui/web_core`, and `zod` as required peers (or documented optional peers if the
  package can work without them), and make `cherry-sdk-js` a dependency or peer.
- A2UI still requires Zod 3 internals (`zod ^3.25.76`); encode compatible ranges and document
  the peer install command. Test both pnpm and npm resolution.
- Consider whether any component/catalog concerns belong in a third package before freezing
  the SDK split. The reference catalog currently lives in `apps/cherry-web/src/ui`; it would
  be re-extracted if it becomes a published product.

## Mise publish lifecycle

- Add mise tasks, e.g. `js:build`, `js:pack`, `js:publish:dry-run`, `js:publish` (names TBD)
  that call pnpm/npm directly; keep real logic in one script/folder so hosted CI can later
  invoke the same tasks.
- Publish in order: `cherry-sdk-js`, then `cherry-sdk-react` (which depends on it).
- Credentials: use `NPM_TOKEN`/npm config outside the repo; never commit tokens. Local tasks
  default to `--dry-run`/`pack`; actual publish requires an explicit environment/flag and a
  clean tree after the full gate.
- Include version/tag convention and a post-publish git tag; note npm provenance can be
  enabled when publishing from hosted CI, not Render/local.

## Acceptance

- No source-only exports; packed tarballs contain only intended files and types.
- Clean consumer install works for JS and React packages with documented peer dependencies.
- Dry-run publish and local pack tasks are available through mise; no credentials in git.
- Publishing remains blocked until the A2UI boundary and API naming decisions are recorded.
