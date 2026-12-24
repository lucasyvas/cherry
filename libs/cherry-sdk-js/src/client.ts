/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */

/**
 * The Cherry HTTP client: create → render → poll, then return the materialized
 * A2UI surface. Components catalogues and their versions are looked up through
 * the org-scoped `/v1/components` routes.
 */

import type { RenderedSurface } from './types';

/** Default `loadLayout` deadline. */
const DEFAULT_TIMEOUT_MS = 90_000;
/** Default `loadLayout` poll interval. */
const DEFAULT_INTERVAL_MS = 1_000;

/** Options for creating a view; the database binding is per view. */
export interface CreateViewOptions {
  /** The registered database name the created view binds to. */
  database: string;
}

/** Generation and polling options for [`CherryClient.loadLayout`]. */
export interface LoadOptions extends CreateViewOptions {
  /** Overall deadline in milliseconds. Defaults to 90 s. */
  timeoutMs?: number;
  /** Delay between polls in milliseconds. Defaults to 1 s. */
  intervalMs?: number;
  /** Called with the created view's id, so callers can reload it later. */
  onViewCreated?: (id: string) => void;
}

/**
 * A static bearer token or a (possibly async) function returning the current
 * token. The function form lets hosts refresh expiring OAuth access tokens
 * before each request.
 */
export type AccessTokenSource =
  | string
  | (() => string | null | undefined | Promise<string | null | undefined>);

/** The client configuration: the org/app to talk to. */
export interface CherryClientConfig {
  /** The `x-organization-id` header value. */
  organizationId: string;
  /** The app whose inherited catalogue and views are used. */
  appId: string;
  /** The API base; defaults to the Vite dev proxy prefix `/api`. */
  baseUrl?: string;
  /** Bearer token or token provider for `Authorization: Bearer <token>`. */
  accessToken?: AccessTokenSource;
}

/** A saved view as served over the API, with its resolved layout when present. */
export interface View {
  /** The view's stable identifier. */
  id: string;
  /** The app the view belongs to. */
  app_id: string;
  /** The components catalogue the view inherits from its app. */
  components_id: string;
  /** The intent prompt. */
  prompt: string;
  /** The database the view's query runs against. */
  database_id: string;
  /** Row creation time. */
  created_at: string;
  /** Row last-update time. */
  updated_at: string;
  /** The per-catalogue components version the returned layout is pinned to. */
  version?: number;
  /** The components version id the returned layout is pinned to. */
  components_version_id?: string;
  /** The materialized A2UI surface, absent until rendered for the resolved version. */
  layout?: RenderedSurface;
}

/** A components catalogue: a stable, named identity. */
export interface Components {
  id: string;
  name: string;
  created_at: string;
  updated_at: string;
}

/**
 * A components catalogue version. `TCatalogue` is the caller's own catalogue
 * shape (e.g. a generated type); it defaults to a loose map.
 */
export interface ComponentsVersion<TCatalogue = Record<string, unknown>> {
  id: string;
  components_id: string;
  version: number;
  catalogue: TCatalogue;
  created_at: string;
  updated_at: string;
}

/** An app: an org's application, born bound to a components catalogue. */
export interface App {
  org_id: string;
  id: string;
  name: string;
  model_id: string | null;
  components_id: string;
  created_at: string;
  updated_at: string;
}

/** A registered database definition. */
export interface Database {
  org_id: string;
  id: string;
  name: string;
  schema: string;
  dialect: string;
  created_at: string;
  updated_at: string;
}

/** An org's AI provider binding. The api key is never returned. */
export interface Model {
  org_id: string;
  id: string;
  model: string;
  open_ai_url: string;
  created_at: string;
  updated_at: string;
}

/** The payload to create a model binding. */
export interface ModelPayload {
  model: string;
  open_ai_url: string;
  api_key: string;
}

/** Fields to update on a catalogue; omitted fields are unchanged. */
export interface ComponentsPatch {
  name?: string;
}

/** Fields to update on an app; omitted fields are unchanged. */
export interface AppPatch {
  name?: string;
  model_id?: string;
}

/** Fields to update on a database; omitted fields are unchanged. */
export interface DatabasePatch {
  name?: string;
  url?: string;
  schema?: string;
  dialect?: string;
}

/** Fields to update on a model; omitted fields are unchanged. */
export interface ModelPatch {
  model?: string;
  open_ai_url?: string;
  api_key?: string;
}

/** Fields to update on a view; omitted fields are unchanged. */
export interface ViewPatch {
  prompt?: string;
  database?: string;
}

/** A keyset page: the returned `items` and the `nextCursor` for the next call. */
export interface Page<T> {
  items: T[];
  nextCursor: string | null;
}

/** Cursor-pagination parameters for a list call (`limit` 1..100, default 25). */
export interface ListParams {
  limit?: number;
  after?: string;
}

/** The API response envelope. */
interface Envelope<T> {
  data: T;
}

/** The client returned by [`createCherryClient`], generic over the catalogue. */
export interface CherryClient<TCatalogue = Record<string, unknown>> {
  /** Create a view for a prompt bound to a database. */
  createView(prompt: string, options: CreateViewOptions): Promise<View>;
  /** Kick off a background render for a view (latest version, or `version`). */
  renderView(id: string, version?: number): Promise<unknown>;
  /** Fetch a view and its layout for the catalogue's latest version.
   * Pass query parameters to bind the layout query's `{{name}}` tokens. */
  getView(id: string, params?: Record<string, string>): Promise<View>;
  /** Fetch a view and its layout for an exact components version. */
  getViewAtVersion(id: string, version: number, params?: Record<string, string>): Promise<View>;
  /** The org's components catalogues, newest first (keyset page). */
  listComponents(params?: ListParams): Promise<Page<Components>>;
  /** A catalogue within the org. */
  getComponents(id: string): Promise<Components>;
  /** A catalogue's versions, newest first (keyset page). */
  listComponentsVersions(
    componentsId: string,
    params?: ListParams,
  ): Promise<Page<ComponentsVersion<TCatalogue>>>;
  /** A catalogue version by its per-catalogue number. */
  getComponentsVersion(
    componentsId: string,
    version: number,
  ): Promise<ComponentsVersion<TCatalogue>>;
  /** Create a catalogue with its first version. */
  createComponents(name: string, catalogue: TCatalogue): Promise<ComponentsVersion<TCatalogue>>;
  /** Append a version to an existing catalogue. */
  createComponentsVersion(
    componentsId: string,
    catalogue: TCatalogue,
  ): Promise<ComponentsVersion<TCatalogue>>;
  /** Update a catalogue's mutable fields. */
  updateComponents(id: string, patch: ComponentsPatch): Promise<Components>;
  /** Soft-delete a catalogue (409 while a live app binds it). */
  deleteComponents(id: string): Promise<void>;
  /** Soft-delete a catalogue version (409 while a live layout pins it). */
  deleteComponentsVersion(componentsId: string, version: number): Promise<void>;
  /** Update a view's mutable fields. */
  updateView(id: string, patch: ViewPatch): Promise<View>;
  /** Soft-delete a view and its layouts. */
  deleteView(id: string): Promise<void>;
  /** Create an app bound to a components catalogue. */
  createApp(name: string, componentsId: string): Promise<App>;
  /** The org's apps, newest first (keyset page). */
  listApps(params?: ListParams): Promise<Page<App>>;
  /** An app within the org. */
  getApp(id: string): Promise<App>;
  /** Update an app's mutable fields (`name`, `model_id`). */
  updateApp(id: string, patch: AppPatch): Promise<App>;
  /** Soft-delete an app (409 while it owns live views). */
  deleteApp(id: string): Promise<void>;
  /** A registered database definition. */
  getDatabase(id: string): Promise<Database>;
  /** Update a database definition's mutable fields. */
  updateDatabase(id: string, patch: DatabasePatch): Promise<Database>;
  /** Soft-delete a database (409 while live views reference it). */
  deleteDatabase(id: string): Promise<void>;
  /** Create a model binding (the api key is encrypted, never returned). */
  createModel(payload: ModelPayload): Promise<Model>;
  /** The org's models, newest first (keyset page). */
  listModels(params?: ListParams): Promise<Page<Model>>;
  /** A model within the org. */
  getModel(id: string): Promise<Model>;
  /** Update a model binding's mutable fields. */
  updateModel(id: string, patch: ModelPatch): Promise<Model>;
  /** Soft-delete a model (409 while a live app binds it). */
  deleteModel(id: string): Promise<void>;
  /** Create, render, poll, and return the materialized A2UI surface. */
  loadLayout(prompt: string, options: LoadOptions): Promise<RenderedSurface>;
  /** Fetch an already-rendered view, bind params, and return its A2UI surface
   * (latest version, or `version`). */
  loadView(
    id: string,
    params?: Record<string, string>,
    version?: number,
  ): Promise<RenderedSurface>;
}

/**
 * Build a client bound to one Cherry app. Pass `TCatalogue` to type the app's
 * components catalogue; it defaults to `Record<string, unknown>`.
 */
export function createCherryClient<TCatalogue = Record<string, unknown>>(
  config: CherryClientConfig,
): CherryClient<TCatalogue> {
  const base = config.baseUrl ?? '/api';

  async function headers(extra?: HeadersInit): Promise<Headers> {
    const headers = new Headers({
      'Content-Type': 'application/json',
      'x-organization-id': config.organizationId,
    });

    const source = config.accessToken;
    const token = typeof source === 'function' ? await source() : source;

    if (token != null && token !== '') {
      headers.set('Authorization', `Bearer ${token}`);
    }

    if (extra !== undefined) {
      new Headers(extra).forEach((value, key) => headers.set(key, value));
    }

    return headers;
  }

  async function request<T>(path: string, init?: RequestInit): Promise<T> {
    const response = await fetch(`${base}${path}`, {
      ...init,
      headers: await headers(init?.headers),
    });

    const body: unknown = await response.json().catch(() => null);

    if (!response.ok) {
      throw new Error(describeError(body, response.status));
    }

    return (body as Envelope<T>).data;
  }

  function querySuffix(params?: Record<string, string>): string {
    const query = new URLSearchParams(params).toString();
    return query === '' ? '' : `?${query}`;
  }

  function listQuery(params?: ListParams): Record<string, string> {
    const query: Record<string, string> = {};

    if (params?.limit !== undefined) query['limit'] = String(params.limit);
    if (params?.after !== undefined) query['after'] = params.after;

    return query;
  }

  async function requestPage<T>(path: string): Promise<Page<T>> {
    const response = await fetch(`${base}${path}`, { headers: await headers() });
    const body: unknown = await response.json().catch(() => null);

    if (!response.ok) {
      throw new Error(describeError(body, response.status));
    }

    const envelope = body as { data: T[]; meta: { next_cursor: string | null } };

    return { items: envelope.data, nextCursor: envelope.meta.next_cursor };
  }

  function viewPath(id: string, version?: number): string {
    const path = `/v1/apps/${config.appId}/views/${id}`;
    return version === undefined ? path : `${path}/${version}`;
  }

  function createView(prompt: string, options: CreateViewOptions): Promise<View> {
    return request<View>(`/v1/apps/${config.appId}/views`, {
      method: 'POST',
      body: JSON.stringify({ prompt, database: options.database }),
    });
  }

  function renderView(id: string, version?: number): Promise<unknown> {
    const path =
      version === undefined ? `${viewPath(id)}/render` : `${viewPath(id, version)}/render`;

    return request<unknown>(path, { method: 'POST' });
  }

  function getView(id: string, params?: Record<string, string>): Promise<View> {
    return request<View>(`${viewPath(id)}${querySuffix(params)}`);
  }

  function getViewAtVersion(
    id: string,
    version: number,
    params?: Record<string, string>,
  ): Promise<View> {
    return request<View>(`${viewPath(id, version)}${querySuffix(params)}`);
  }

  function listComponents(params?: ListParams): Promise<Page<Components>> {
    return requestPage<Components>(`/v1/components${querySuffix(listQuery(params))}`);
  }

  function getComponents(id: string): Promise<Components> {
    return request<Components>(`/v1/components/${id}`);
  }

  function listComponentsVersions(
    componentsId: string,
    params?: ListParams,
  ): Promise<Page<ComponentsVersion<TCatalogue>>> {
    return requestPage<ComponentsVersion<TCatalogue>>(
      `/v1/components/${componentsId}/versions${querySuffix(listQuery(params))}`,
    );
  }

  function getComponentsVersion(
    componentsId: string,
    version: number,
  ): Promise<ComponentsVersion<TCatalogue>> {
    return request<ComponentsVersion<TCatalogue>>(
      `/v1/components/${componentsId}/versions/${version}`,
    );
  }

  function createComponents(
    name: string,
    catalogue: TCatalogue,
  ): Promise<ComponentsVersion<TCatalogue>> {
    return request<ComponentsVersion<TCatalogue>>('/v1/components', {
      method: 'POST',
      body: JSON.stringify({ name, catalogue }),
    });
  }

  function createComponentsVersion(
    componentsId: string,
    catalogue: TCatalogue,
  ): Promise<ComponentsVersion<TCatalogue>> {
    return request<ComponentsVersion<TCatalogue>>(`/v1/components/${componentsId}/versions`, {
      method: 'POST',
      body: JSON.stringify({ catalogue }),
    });
  }

  function updateComponents(id: string, patch: ComponentsPatch): Promise<Components> {
    return request<Components>(`/v1/components/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  function deleteComponents(id: string): Promise<void> {
    return remove(`/v1/components/${id}`);
  }

  function deleteComponentsVersion(componentsId: string, version: number): Promise<void> {
    return remove(`/v1/components/${componentsId}/versions/${version}`);
  }

  function updateView(id: string, patch: ViewPatch): Promise<View> {
    return request<View>(viewPath(id), {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  function deleteView(id: string): Promise<void> {
    return remove(viewPath(id));
  }

  function createApp(name: string, componentsId: string): Promise<App> {
    return request<App>('/v1/apps', {
      method: 'POST',
      body: JSON.stringify({ name, components_id: componentsId }),
    });
  }

  function listApps(params?: ListParams): Promise<Page<App>> {
    return requestPage<App>(`/v1/apps${querySuffix(listQuery(params))}`);
  }

  function getApp(id: string): Promise<App> {
    return request<App>(`/v1/apps/${id}`);
  }

  function updateApp(id: string, patch: AppPatch): Promise<App> {
    return request<App>(`/v1/apps/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  function deleteApp(id: string): Promise<void> {
    return remove(`/v1/apps/${id}`);
  }

  function getDatabase(id: string): Promise<Database> {
    return request<Database>(`/v1/databases/${id}`);
  }

  function updateDatabase(id: string, patch: DatabasePatch): Promise<Database> {
    return request<Database>(`/v1/databases/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  function deleteDatabase(id: string): Promise<void> {
    return remove(`/v1/databases/${id}`);
  }

  function createModel(payload: ModelPayload): Promise<Model> {
    return request<Model>('/v1/models', { method: 'POST', body: JSON.stringify(payload) });
  }

  function listModels(params?: ListParams): Promise<Page<Model>> {
    return requestPage<Model>(`/v1/models${querySuffix(listQuery(params))}`);
  }

  function getModel(id: string): Promise<Model> {
    return request<Model>(`/v1/models/${id}`);
  }

  function updateModel(id: string, patch: ModelPatch): Promise<Model> {
    return request<Model>(`/v1/models/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(patch),
    });
  }

  function deleteModel(id: string): Promise<void> {
    return remove(`/v1/models/${id}`);
  }

  /** DELETE a resource, discarding the `{status}` envelope. */
  function remove(path: string): Promise<void> {
    return request<unknown>(path, { method: 'DELETE' }).then(() => undefined);
  }

  function renderedSurface(view: View): RenderedSurface {
    if (view.layout === undefined) {
      throw new Error('the view has not been rendered for that components version');
    }

    return view.layout;
  }

  async function loadLayout(prompt: string, options: LoadOptions): Promise<RenderedSurface> {
    const view = await createView(prompt, { database: options.database });

    options.onViewCreated?.(view.id);

    await renderView(view.id);

    const timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;
    const intervalMs = options.intervalMs ?? DEFAULT_INTERVAL_MS;
    const deadline = Date.now() + timeoutMs;

    while (Date.now() < deadline) {
      const current = await getView(view.id);

      if (current.layout !== undefined) {
        return renderedSurface(current);
      }

      await delay(intervalMs);
    }

    throw new Error('timed out waiting for the layout');
  }

  async function loadView(
    id: string,
    params?: Record<string, string>,
    version?: number,
  ): Promise<RenderedSurface> {
    const view =
      version === undefined ? await getView(id, params) : await getViewAtVersion(id, version, params);

    return renderedSurface(view);
  }

  return {
    createView,
    renderView,
    getView,
    getViewAtVersion,
    updateView,
    deleteView,
    listComponents,
    getComponents,
    listComponentsVersions,
    getComponentsVersion,
    createComponents,
    createComponentsVersion,
    updateComponents,
    deleteComponents,
    deleteComponentsVersion,
    createApp,
    listApps,
    getApp,
    updateApp,
    deleteApp,
    getDatabase,
    updateDatabase,
    deleteDatabase,
    createModel,
    listModels,
    getModel,
    updateModel,
    deleteModel,
    loadLayout,
    loadView,
  };
}

/** A best-effort description of the error envelope. */
function describeError(body: unknown, status: number): string {
  if (body !== null && typeof body === 'object' && 'error' in body) {
    return JSON.stringify((body as { error: unknown }).error);
  }

  return `request failed with status ${status}`;
}

/** Sleep for the given milliseconds. */
function delay(ms: number): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}
