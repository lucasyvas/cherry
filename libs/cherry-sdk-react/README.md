# @cherrytop.ai/sdk-react

The React host for Cherry A2UI surfaces. It builds a fresh A2UI `MessageProcessor` per
materialized surface, sends one inline `createSurface` message, and bridges the
`cherry.reloadView` filter action to your reload callback. Rendering is delegated to the
official `@a2ui/react` renderer.

The package publishes ESM JavaScript, TypeScript declarations, and source maps under `dist/`.

## Install

Install the package together with its required peer dependencies:

```sh
npm install @cherrytop.ai/sdk-react \
  react react-dom @a2ui/react @a2ui/web_core zod
```

The package is tested with React 19, `@a2ui/react` `^0.17.3`, `@a2ui/web_core` `^0.19.1`, and
Zod `^3.25.76`. A2UI currently relies on Zod 3 internals, so do not substitute Zod 4.

## Usage

```tsx
import {
  CherrySurface,
  createCherryClient,
  type RenderedSurface,
} from '@cherrytop.ai/sdk-react';

import { createCherryCatalog } from './catalog';

const client = createCherryClient({ organizationId, appId });

function View({ surface, onReload }: {
  surface: RenderedSurface;
  onReload: (params: Record<string, string>) => void;
}) {
  return (
    <CherrySurface
      layout={surface}
      createCatalog={createCherryCatalog}
      onReload={onReload}
    />
  );
}
```

`createCherryCatalog` is your factory `(catalogId) => Catalog` that returns a React renderer
catalog matching the surface's pinned `catalogId`. `CherrySurface` also accepts optional
`onError` and `surfaceId` props.

`@cherrytop.ai/sdk-react` re-exports `createCherryClient` and the core surface/client types from
[`@cherrytop.ai/sdk-js`](https://www.npmjs.com/package/@cherrytop.ai/sdk-js).

## Package

See [the Cherry repository](https://github.com/lucasyvas/cherry/tree/main/libs/cherry-sdk-react)
for documentation and issues.

## License

Dual-licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE), at your option.
