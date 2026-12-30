/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */

/**
 * @cherrytop.ai/sdk-js: the framework-agnostic Cherry HTTP client and A2UI
 * surface types. Rendering is handled by the official A2UI renderer via a host
 * binder (e.g. `@cherrytop.ai/sdk-react`); nothing here depends on a UI
 * framework.
 */

export type { A2uiComponent, RenderedSurface } from './types.js';
export { createCherryClient } from './client.js';

export type {
  AccessTokenSource,
  App,
  AppPatch,
  CherryClient,
  CherryClientConfig,
  Components,
  ComponentsPatch,
  ComponentsVersion,
  CreateViewOptions,
  Database,
  DatabasePatch,
  ListParams,
  LoadOptions,
  Model,
  ModelPatch,
  ModelPayload,
  Page,
  View,
  ViewPatch,
} from './client.js';
