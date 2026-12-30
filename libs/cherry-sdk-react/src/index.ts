/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */

/**
 * @cherrytop.ai/sdk-react: the Cherry host over the official `@a2ui/react`
 * renderer, plus re-exports of the framework-agnostic HTTP client and surface
 * types.
 */

export { CherrySurface } from './surface.js';
export type { CherryCatalogFactory, CherrySurfaceProps } from './surface.js';

export { createCherryClient } from '@cherrytop.ai/sdk-js';

export type {
  A2uiComponent,
  CherryClient,
  CherryClientConfig,
  Components,
  ComponentsVersion,
  RenderedSurface,
  View,
} from '@cherrytop.ai/sdk-js';
