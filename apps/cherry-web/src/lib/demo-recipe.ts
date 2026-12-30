/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * The shared playground demo recipe. `/api/demo` uses these fixtures, shapes,
 * and operations for per-user demo initialization.
 */

import catalogue from '../ui/catalogue.json' with { type: 'json' };

import type {
  AccessibleOrganization,
  AuthMe,
  DemoConfig,
  DemoInitializeInput,
  DemoStatus,
} from './api-types.ts';

import { CherryApiError, cherryData, cherryDelete, cherryList } from './cherry-server.ts';
import { webDatabaseUrl } from './web-database.ts';

import {
  DEMO_APP_NAME,
  DEMO_CATALOGUE_NAME,
  DEMO_DATABASE_DIALECT,
  DEMO_DATABASE_NAME,
  DEMO_DATABASE_SCHEMA,
  DEMO_ORGANIZATION_NAME,
} from './demo-config.ts';

/** The canonical catalogue, bundled statically with the server build. */
export const DEMO_CATALOGUE: unknown = catalogue;

interface UpstreamApp {
  org_id: string;
  id: string;
  name: string;
  model_id: string | null;
  components_id: string;
}

interface UpstreamComponentsVersion {
  components_id: string;
  version: number;
  catalogue: unknown;
}

interface UpstreamDatabase {
  org_id: string;
  id: string;
  name: string;
  schema: string;
  dialect: string;
}

interface UpstreamModel {
  id: string;
}

interface UpstreamOrganization {
  id: string;
  name: string;
}

/** An expected failure with an HTTP status for the web route. */
export class DemoError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'DemoError';
    this.status = status;
  }
}

/** Deep JSON equality that ignores object key order (Postgres jsonb reorders keys). */
function jsonEqual(left: unknown, right: unknown): boolean {
  if (left === right) {
    return true;
  }

  if (Array.isArray(left) || Array.isArray(right)) {
    return (
      Array.isArray(left) &&
      Array.isArray(right) &&
      left.length === right.length &&
      left.every((item, index) => jsonEqual(item, right[index]))
    );
  }

  if (
    typeof left !== 'object' ||
    left === null ||
    typeof right !== 'object' ||
    right === null
  ) {
    return false;
  }

  const leftRecord = left as Record<string, unknown>;
  const rightRecord = right as Record<string, unknown>;
  const leftKeys = Object.keys(leftRecord);
  const rightKeys = Object.keys(rightRecord);

  return (
    leftKeys.length === rightKeys.length &&
    leftKeys.every(
      (key) =>
        Object.prototype.hasOwnProperty.call(rightRecord, key) &&
        jsonEqual(leftRecord[key], rightRecord[key]),
    )
  );
}

async function listApps(token: string, orgId: string): Promise<UpstreamApp[]> {
  return cherryList<UpstreamApp>(token, '/v1/apps', orgId);
}

async function latestComponentsVersion(
  token: string,
  orgId: string,
  componentsId: string,
): Promise<UpstreamComponentsVersion | undefined> {
  const versions = await cherryList<UpstreamComponentsVersion>(
    token,
    `/v1/components/${componentsId}/versions`,
    orgId,
  );

  return versions.reduce<UpstreamComponentsVersion | undefined>((latest, candidate) => {
    if (latest === undefined || candidate.version > latest.version) {
      return candidate;
    }

    return latest;
  }, undefined);
}

async function listDatabases(token: string, orgId: string): Promise<UpstreamDatabase[]> {
  return cherryList<UpstreamDatabase>(token, '/v1/databases', orgId);
}

async function listComponents(
  token: string,
  orgId: string,
): Promise<Array<{ id: string; name: string }>> {
  return cherryList<{ id: string; name: string }>(token, '/v1/components', orgId);
}

async function validateDemoApp(
  token: string,
  orgId: string,
  app: UpstreamApp,
): Promise<DemoConfig | null> {
  if (app.model_id === null) {
    return null;
  }

  try {
    await cherryData<UpstreamModel>(token, `/v1/models/${app.model_id}`, { orgId });
  } catch (error) {
    if (error instanceof CherryApiError && error.status === 404) {
      return null;
    }

    throw error;
  }

  const version = await latestComponentsVersion(token, orgId, app.components_id);

  if (version === undefined || !jsonEqual(version.catalogue, DEMO_CATALOGUE)) {
    return null;
  }

  const databases = await listDatabases(token, orgId);
  const database = databases.find((candidate) => candidate.name === DEMO_DATABASE_NAME);

  if (
    database === undefined ||
    database.schema !== DEMO_DATABASE_SCHEMA ||
    database.dialect !== DEMO_DATABASE_DIALECT
  ) {
    return null;
  }

  return {
    organization_id: orgId,
    app_id: app.id,
    components_id: app.components_id,
    database_id: database.id,
    model_id: app.model_id,
    database: DEMO_DATABASE_NAME,
  };
}

async function visibleOrganizations(
  token: string,
  me: AuthMe,
): Promise<AccessibleOrganization[]> {
  if (!me.admin) {
    return me.organizations;
  }

  const organizations = await cherryList<UpstreamOrganization>(token, '/v1/organizations');

  return organizations.map((organization) => ({
    organization_id: organization.id,
    name: organization.name,
    org_admin: true,
    scopes: [],
  }));
}

/** Passive discovery: never mutates resources and never probes the datasource. */
export async function discoverDemo(token: string): Promise<DemoStatus> {
  const me = await cherryData<AuthMe>(token, '/v1/auth/me');
  const organizations = await visibleOrganizations(token, me);
  let mismatch: { organization_id: string; app_id: string } | null = null;

  for (const organization of organizations) {
    const apps = await listApps(token, organization.organization_id);
    const app = apps.find((candidate) => candidate.name === DEMO_APP_NAME);

    if (app === undefined) {
      continue;
    }

    const demo = await validateDemoApp(token, organization.organization_id, app);

    if (demo !== null) {
      return { status: 'ready', demo };
    }

    mismatch ??= { organization_id: organization.organization_id, app_id: app.id };
  }

  if (mismatch !== null) {
    return { status: 'mismatch', ...mismatch };
  }

  return { status: 'missing' };
}

function selectOrganization(
  me: AuthMe,
  requested: string | undefined,
): string | null {
  if (me.admin) {
    return requested !== undefined && requested !== '' ? requested : null;
  }

  const administrable = me.organizations.filter((organization) => organization.org_admin);

  if (requested !== undefined && requested !== '') {
    const match = administrable.find(
      (organization) => organization.organization_id === requested,
    );

    if (match === undefined) {
      throw new DemoError(403, 'You do not administer the requested organization.');
    }

    return match.organization_id;
  }

  return administrable[0]?.organization_id ?? null;
}

async function createOrganization(token: string): Promise<string> {
  try {
    const organization = await cherryData<UpstreamOrganization>(token, '/v1/organizations', {
      method: 'POST',
      body: { name: DEMO_ORGANIZATION_NAME },
    });
    return organization.id;
  } catch (error) {
    if (error instanceof CherryApiError) {
      throw new DemoError(error.status, error.message);
    }

    throw error;
  }
}

async function deleteDemoApp(
  token: string,
  orgId: string,
  app: UpstreamApp,
  otherApps: UpstreamApp[],
): Promise<void> {
  const views = await cherryList<{ id: string }>(token, `/v1/apps/${app.id}/views`, orgId);

  for (const view of views) {
    await cherryDelete(token, `/v1/apps/${app.id}/views/${view.id}`, orgId);
  }

  await cherryDelete(token, `/v1/apps/${app.id}`, orgId);

  if (app.model_id !== null) {
    await cherryDelete(token, `/v1/models/${app.model_id}`, orgId);
  }

  // A catalogue another app still uses is not demo-owned; leave it alone.
  if (otherApps.some((candidate) => candidate.components_id === app.components_id)) {
    return;
  }

  await cherryDelete(token, `/v1/components/${app.components_id}`, orgId);
}

async function assertDatabaseUnused(
  token: string,
  orgId: string,
  databaseId: string,
): Promise<void> {
  for (const app of await listApps(token, orgId)) {
    const views = await cherryList<{ database_id: string }>(
      token,
      `/v1/apps/${app.id}/views`,
      orgId,
    );

    if (views.some((view) => view.database_id === databaseId)) {
      throw new DemoError(
        409,
        'The demo database is used by views outside the demo app; remove those views before reinitializing.',
      );
    }
  }
}

/** Remove only the demo app, its views, its bound model, and demo-named resources. */
export async function cleanupDemoResources(token: string, orgId: string): Promise<void> {
  const apps = await listApps(token, orgId);
  const demoApps = apps.filter((candidate) => candidate.name === DEMO_APP_NAME);
  const otherApps = apps.filter((candidate) => candidate.name !== DEMO_APP_NAME);

  for (const app of demoApps) {
    await deleteDemoApp(token, orgId, app, otherApps);
  }

  const databases = await listDatabases(token, orgId);

  for (const database of databases.filter(
    (candidate) => candidate.name === DEMO_DATABASE_NAME,
  )) {
    await assertDatabaseUnused(token, orgId, database.id);
    await cherryDelete(token, `/v1/databases/${database.id}`, orgId);
  }
}

async function ensureCatalogue(token: string, orgId: string): Promise<string> {
  const existing = (await listComponents(token, orgId)).find(
    (components) => components.name === DEMO_CATALOGUE_NAME,
  );

  if (existing !== undefined) {
    const latest = await latestComponentsVersion(token, orgId, existing.id);

    if (latest !== undefined && jsonEqual(latest.catalogue, DEMO_CATALOGUE)) {
      return existing.id;
    }

    throw new DemoError(
      409,
      `The catalogue named "${DEMO_CATALOGUE_NAME}" exists with different contents; remove or rename it before initializing the demo.`,
    );
  }

  const version = await cherryData<UpstreamComponentsVersion>(token, '/v1/components', {
    method: 'POST',
    orgId,
    body: { name: DEMO_CATALOGUE_NAME, catalogue: DEMO_CATALOGUE },
  });

  return version.components_id;
}

function providerInputError(input: DemoInitializeInput): string | null {
  const provider = input.provider;

  if (provider === undefined || provider === null || typeof provider !== 'object') {
    return 'Provider configuration is required.';
  }

  if (typeof provider.base_url !== 'string' || provider.base_url.trim() === '') {
    return 'Provider base URL is required.';
  }

  if (typeof provider.model !== 'string' || provider.model.trim() === '') {
    return 'Provider model name is required.';
  }

  if (typeof provider.api_key !== 'string' || provider.api_key.trim() === '') {
    return 'Provider API key is required.';
  }

  return null;
}

/**
 * Create or fully reinitialize the caller's demo. The provider key is only
 * forwarded to Cherry and is never stored, logged, or returned by cherry-web.
 */
export async function initializeDemo(
  token: string,
  input: DemoInitializeInput,
): Promise<DemoConfig> {
  const invalid = providerInputError(input);

  if (invalid !== null) {
    throw new DemoError(400, invalid);
  }

  const demoDatabaseUrl = webDatabaseUrl();

  if (demoDatabaseUrl === undefined) {
    throw new DemoError(503, 'Demo storage is not configured on this server.');
  }

  const me = await cherryData<AuthMe>(token, '/v1/auth/me');

  let orgId = selectOrganization(me, input.organization_id);

  if (orgId === null) {
    orgId = await createOrganization(token);
  }

  const existingApp = (await listApps(token, orgId)).find(
    (app) => app.name === DEMO_APP_NAME,
  );

  if (existingApp !== undefined && input.confirm_replace !== true) {
    throw new DemoError(
      409,
      `An app named "${DEMO_APP_NAME}" already exists and does not match the demo configuration. Confirm replacement to delete and rebuild it.`,
    );
  }

  try {
    await cleanupDemoResources(token, orgId);

    const componentsId = await ensureCatalogue(token, orgId);

    const app = await cherryData<UpstreamApp>(token, '/v1/apps', {
      method: 'POST',
      orgId,
      body: { name: DEMO_APP_NAME, components_id: componentsId },
    });

    const database = await cherryData<UpstreamDatabase>(token, '/v1/databases', {
      method: 'POST',
      orgId,
      body: {
        name: DEMO_DATABASE_NAME,
        url: demoDatabaseUrl,
        schema: DEMO_DATABASE_SCHEMA,
        dialect: DEMO_DATABASE_DIALECT,
      },
    });

    const model = await cherryData<UpstreamModel>(token, '/v1/models', {
      method: 'POST',
      orgId,
      body: {
        model: input.provider.model.trim(),
        open_ai_url: input.provider.base_url.trim(),
        api_key: input.provider.api_key,
      },
    });

    await cherryData<UpstreamApp>(token, `/v1/apps/${app.id}`, {
      method: 'PATCH',
      orgId,
      body: { model_id: model.id },
    });

    return {
      organization_id: orgId,
      app_id: app.id,
      components_id: componentsId,
      database_id: database.id,
      model_id: model.id,
      database: DEMO_DATABASE_NAME,
    };
  } catch (error) {
    // Best-effort cleanup of partially created demo-owned resources so a retry
    // starts from a clean recipe state. Never masks the original error.
    try {
      await cleanupDemoResources(token, orgId);
    } catch {
      // The next explicit initialization will clean up by name.
    }

    if (error instanceof DemoError) {
      throw error;
    }

    if (error instanceof CherryApiError) {
      throw new DemoError(error.status, error.message);
    }

    throw error;
  }
}
