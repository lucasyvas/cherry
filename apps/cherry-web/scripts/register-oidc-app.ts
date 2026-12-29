// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * Register the web-only public OIDC client in the local Zitadel instance.
 *
 * This is consumer-owned bootstrap: core/server stay generic while the web
 * app owns its browser client, redirect URIs, and public `PUBLIC_CHERRY_AUTH_*`
 * settings. Run after `mise run auth:up` has provisioned the PAT and project.
 */

import { readFile, writeFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');
const PAT_PATH = resolve(ROOT, '.auth/pat');
const ROOT_ENV_PATH = resolve(ROOT, '.env');
const WEB_ENV_PATH = resolve(ROOT, 'apps/cherry-web/.env');
const WEB_ENV_EXAMPLE_PATH = resolve(ROOT, 'apps/cherry-web/.env.example');

const ISSUER = 'http://localhost:8080';
const API_ORIGIN = (process.env.CHERRY_AUTH_API_URL ?? ISSUER).replace(/\/+$/, '');
const WEB_ORIGIN = 'http://localhost:5173';
const REDIRECT_URI = `${WEB_ORIGIN}/auth/callback`;
const POST_LOGOUT_REDIRECT_URI = `${WEB_ORIGIN}/`;
const APP_NAME = 'Cherry Web';

interface ProjectSearchResponse {
  result?: Array<{ id: string; name: string }>;
}

interface AppSummary {
  id: string;
  name: string;
  oidcConfig?: { clientId: string };
}

interface AppSearchResponse {
  result?: AppSummary[];
}

interface CreateAppResponse {
  appId: string;
  clientId: string;
}

const APP_CONFIG = {
  redirectUris: [REDIRECT_URI],
  responseTypes: ['OIDC_RESPONSE_TYPE_CODE'],
  grantTypes: ['OIDC_GRANT_TYPE_AUTHORIZATION_CODE', 'OIDC_GRANT_TYPE_REFRESH_TOKEN'],
  appType: 'OIDC_APP_TYPE_USER_AGENT',
  authMethodType: 'OIDC_AUTH_METHOD_TYPE_NONE',
  postLogoutRedirectUris: [POST_LOGOUT_REDIRECT_URI],
  version: 'OIDC_VERSION_1_0',
  devMode: true,
  accessTokenType: 'OIDC_TOKEN_TYPE_JWT',
  additionalOrigins: [WEB_ORIGIN],
} as const;

async function api<T>(
  pat: string,
  method: string,
  path: string,
  body?: unknown,
): Promise<T> {
  const response = await fetch(`${API_ORIGIN}${path}`, {
    method,
    headers: {
      authorization: `Bearer ${pat}`,
      ...(body === undefined ? {} : { 'content-type': 'application/json' }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });

  const text = await response.text();

  if (!response.ok) {
    throw new Error(`Zitadel returned ${response.status} for ${path}: ${text}`);
  }

  return (text === '' ? {} : JSON.parse(text)) as T;
}

async function readPat(): Promise<string> {
  const pat = (await readFile(PAT_PATH, 'utf8')).trim();

  if (pat === '') {
    throw new Error(`empty PAT at ${PAT_PATH}; run 'mise run auth:up' first`);
  }

  return pat;
}

async function findProject(pat: string, expectedAudience: string | undefined): Promise<string> {
  const projects = await api<ProjectSearchResponse>(pat, 'POST', '/management/v1/projects/_search', {});
  const project = projects.result?.find((candidate) => candidate.name === 'ZITADEL') ?? projects.result?.[0];

  if (project === undefined) {
    throw new Error('no Zitadel project found; run \'mise run auth:up\' first');
  }

  if (expectedAudience !== undefined && expectedAudience !== '' && expectedAudience !== project.id) {
    throw new Error(
      `CHERRY_AUTH_AUDIENCE (${expectedAudience}) does not match the Zitadel project id (${project.id}); run 'mise run auth:up' to refresh .env`,
    );
  }

  return project.id;
}

async function findApp(pat: string, projectId: string): Promise<AppSummary | undefined> {
  const apps = await api<AppSearchResponse>(
    pat,
    'POST',
    `/management/v1/projects/${projectId}/apps/_search`,
    {},
  );

  return apps.result?.find((app) => app.name === APP_NAME);
}

async function ensureApp(pat: string, projectId: string): Promise<string> {
  const existing = await findApp(pat, projectId);

  if (existing !== undefined) {
    try {
      await api(
        pat,
        'PUT',
        `/management/v1/projects/${projectId}/apps/${existing.id}/oidc_config`,
        APP_CONFIG,
      );
    } catch (error) {
      // Zitadel answers 400 "No changes" when the app already matches.
      if (!(error instanceof Error) || !error.message.includes('No changes')) {
        throw error;
      }
    }

    if (existing.oidcConfig?.clientId !== undefined && existing.oidcConfig.clientId !== '') {
      return existing.oidcConfig.clientId;
    }

    throw new Error(`existing app ${APP_NAME} has no OIDC client id`);
  }

  const created = await api<CreateAppResponse>(
    pat,
    'POST',
    `/management/v1/projects/${projectId}/apps/oidc`,
    { name: APP_NAME, ...APP_CONFIG },
  );

  return created.clientId;
}

async function upsertEnv(path: string, updates: Record<string, string>): Promise<void> {
  let contents = '';

  try {
    contents = await readFile(path, 'utf8');
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'ENOENT') {
      throw error;
    }

    // Seed a missing web env from its example so it keeps the non-auth keys.
    try {
      contents = await readFile(WEB_ENV_EXAMPLE_PATH, 'utf8');
    } catch (exampleError) {
      if ((exampleError as NodeJS.ErrnoException).code !== 'ENOENT') {
        throw exampleError;
      }
    }
  }

  const seen = new Set<string>();

  const lines = contents.split('\n').flatMap((line) => {
    const stripped = line.trimStart();
    const eq = line.indexOf('=');
    const key = !stripped.startsWith('#') && eq >= 0 ? line.slice(0, eq).trim() : '';

    if (key in updates) {
      if (seen.has(key)) {
        return [];
      }

      seen.add(key);
      return [`${key}=${updates[key]}`];
    }

    return [line];
  });

  // Drop the trailing empty element from the split if the file ended in a newline.
  if (lines.at(-1) === '') {
    lines.pop();
  }

  for (const [key, value] of Object.entries(updates)) {
    if (!seen.has(key)) {
      lines.push(`${key}=${value}`);
    }
  }

  await writeFile(path, `${lines.join('\n')}\n`);
}

async function main(): Promise<void> {
  const pat = await readPat();

  let rootEnv = '';

  try {
    rootEnv = await readFile(ROOT_ENV_PATH, 'utf8');
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== 'ENOENT') {
      throw error;
    }
  }

  const expectedAudience = rootEnv
    .split('\n')
    .find((line) => line.startsWith('CHERRY_AUTH_AUDIENCE='))
    ?.slice('CHERRY_AUTH_AUDIENCE='.length)
    .trim();

  const projectId = await findProject(pat, expectedAudience);
  const clientId = await ensureApp(pat, projectId);

  await upsertEnv(WEB_ENV_PATH, {
    PUBLIC_CHERRY_API_BASE: '',
    PUBLIC_CHERRY_AUTH_ISSUER: ISSUER,
    PUBLIC_CHERRY_AUTH_CLIENT_ID: clientId,
    PUBLIC_CHERRY_AUTH_REDIRECT_URI: REDIRECT_URI,
    PUBLIC_CHERRY_AUTH_POST_LOGOUT_REDIRECT_URI: POST_LOGOUT_REDIRECT_URI,
    CHERRY_WEB_API_URL: process.env.CHERRY_WEB_API_URL ?? 'http://127.0.0.1:3000',
    CHERRY_WEB_ZITADEL_API_URL: API_ORIGIN,
    CHERRY_WEB_ZITADEL_PROVISIONING_TOKEN: pat,
  });

  console.log(`web OIDC client ready (${APP_NAME}, client_id=${clientId})`);
}

await main();
