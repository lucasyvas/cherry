/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * cherry-sdk-react: the React binder over `cherry-sdk-js`.
 *
 * Only the registry + `SduiView` walk live here; the plan types, parsing, and
 * HTTP client are re-exported from `cherry-sdk-js` so an app needs one import.
 */

export { SduiProvider, SduiView, defineComponents, useRegistry } from './render';
export type { Bound, ComponentsRenderer } from './render';

export { CherryStore, useCherryStore, useStore } from './store';

export {
  CHERRY_STORE,
  canonicalCatalogue,
  createCherryClient,
  createStore,
  initSdk,
  parseNode,
  scalar,
  storeState,
} from 'cherry-sdk-js';

export type {
  CherryClient,
  CherryClientConfig,
  Components,
  ComponentsVersion,
  PlanNode,
  PlanValue,
  Scalar,
  Store,
  View,
} from 'cherry-sdk-js';
