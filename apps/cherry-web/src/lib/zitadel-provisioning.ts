/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/** Server-only Zitadel Management API provisioning for API client credentials. */

/** A Zitadel provisioning failure. */
export class ZitadelError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'ZitadelError';
    this.status = status;
  }
}

interface MachineSecret {
  clientId: string;
  clientSecret: string;
}

interface CreatedMachineUser {
  userId: string;
}

function apiOrigin(): string {
  return (
    process.env.CHERRY_WEB_ZITADEL_API_URL ??
    process.env.PUBLIC_CHERRY_AUTH_ISSUER ??
    'http://localhost:8080'
  ).replace(/\/+$/, '');
}

function provisioningToken(): string {
  const token = process.env.CHERRY_WEB_ZITADEL_PROVISIONING_TOKEN?.trim();

  if (token === undefined || token === '') {
    throw new ZitadelError(
      503,
      'Credential provisioning is not configured on this server.',
    );
  }

  return token;
}

async function managementCall<T>(
  method: string,
  path: string,
  body?: unknown,
): Promise<T> {
  const response = await fetch(`${apiOrigin()}${path}`, {
    method,
    headers: {
      authorization: `Bearer ${provisioningToken()}`,
      accept: 'application/json',
      ...(body === undefined ? {} : { 'content-type': 'application/json' }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
    cache: 'no-store',
  });

  const text = await response.text();

  if (!response.ok) {
    throw new ZitadelError(
      response.status >= 500 ? 502 : response.status,
      `Identity provider returned ${response.status} for ${path}: ${text.slice(0, 300)}`,
    );
  }

  return (text === '' ? {} : JSON.parse(text)) as T;
}

/**
 * Create a machine user without a secret. The returned user id is the
 * opaque external subject bound to Cherry's client principal.
 */
export async function createMachineUser(name: string): Promise<string> {
  const created = await managementCall<CreatedMachineUser>('POST', '/management/v1/users/machine', {
    userName: `cherry-client-${crypto.randomUUID()}`,
    name,
    description: 'Cherry API client',
    accessTokenType: 'ACCESS_TOKEN_TYPE_JWT',
  });

  if (typeof created.userId !== 'string' || created.userId === '') {
    throw new ZitadelError(502, 'Identity provider returned no machine user id.');
  }

  return created.userId;
}

/** Issue the client id and write-only client secret for a machine user. */
export async function issueMachineSecret(
  userId: string,
): Promise<{ clientId: string; clientSecret: string }> {
  const secret = await managementCall<MachineSecret>(
    'PUT',
    `/management/v1/users/${encodeURIComponent(userId)}/secret`,
    {},
  );

  if (
    typeof secret.clientId !== 'string' ||
    secret.clientId === '' ||
    typeof secret.clientSecret !== 'string' ||
    secret.clientSecret === ''
  ) {
    throw new ZitadelError(502, 'Identity provider returned an incomplete client secret.');
  }

  return { clientId: secret.clientId, clientSecret: secret.clientSecret };
}
