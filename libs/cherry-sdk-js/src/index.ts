/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */

/**
 * cherry-sdk-js: the framework-agnostic Cherry HTTP client and A2UI surface
 * types. Rendering is handled by the official A2UI renderer via a host binder
 * (e.g. `cherry-sdk-react`); nothing here depends on a UI framework.
 */

export type { A2uiComponent, RenderedSurface } from './types';
export { createCherryClient } from './client';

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
} from './client';
