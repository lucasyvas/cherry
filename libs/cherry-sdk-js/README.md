# @cherrytop.ai/sdk-js

The framework-agnostic TypeScript HTTP client for Cherry. It creates views, starts
renders, polls for materialized **A2UI v1.0** surfaces, and returns them as
`RenderedSurface` values.

The package targets modern ESM runtimes (Node.js 18+) with no runtime dependencies.

## Install

```sh
npm install @cherrytop.ai/sdk-js
```

## Usage

```ts
import { createCherryClient } from '@cherrytop.ai/sdk-js';

const client = createCherryClient({
  organizationId: '<organization-id>',
  appId: '<app-id>',
  baseUrl: '', // optional; defaults to the same origin
  accessToken: '<access-token>', // or an async token provider
});

const surface = await client.loadLayout('list my recent orders', {
  database: '<database-name>',
});

// Open a saved view, optionally binding query parameters.
const saved = await client.loadView('<view-id>', { country: 'United States' });
```

`accessToken` accepts either a static bearer token or a synchronous/asynchronous provider called
before each request, which is useful for refreshing expiring OAuth tokens.

## Rendering

`@cherrytop.ai/sdk-js` returns raw A2UI surfaces and does not depend on a UI framework. Use
[`@cherrytop.ai/sdk-react`](https://www.npmjs.com/package/@cherrytop.ai/sdk-react) to render them
with the official `@a2ui/react` renderer, or wrap the returned surface in an A2UI v1.0
`createSurface` message for another renderer.

## Package

The package publishes ESM JavaScript, TypeScript declarations, and source maps under `dist/`.
See [the Cherry repository](https://github.com/lucasyvas/cherry/tree/main/libs/cherry-sdk-js) for
documentation and issues.

## License

Dual-licensed under [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE), at your option.
