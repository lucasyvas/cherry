/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * cherry-sdk-js: the framework-agnostic JS layer over the `cherry-sdk` WASM
 * core. It owns the render-plan types, catalogue/tree parsing, and the HTTP
 * create → render → poll client. UI binders (e.g. `cherry-sdk-react`) build on
 * this; nothing here depends on a UI framework.
 */

export type { PlanNode, PlanValue, Scalar } from './types';
export { scalar } from './types';

export { CHERRY_STORE, createStore, storeState } from './store';
export type { Store } from './store';

export { initSdk, canonicalCatalogue, parseNode } from './sdk';
export { createCherryClient } from './client';

export type {
  App,
  AppPatch,
  CherryClient,
  CherryClientConfig,
  Components,
  ComponentsPatch,
  ComponentsVersion,
  Database,
  DatabasePatch,
  ListParams,
  Model,
  ModelPatch,
  ModelPayload,
  Page,
  View,
  ViewPatch,
} from './client';
