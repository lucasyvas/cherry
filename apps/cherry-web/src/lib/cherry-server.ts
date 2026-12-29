/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/** Server-only Cherry API client used by cherry-web's on-demand routes. */

/** An upstream Cherry API failure with its HTTP status and message. */
export class CherryApiError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'CherryApiError';
    this.status = status;
  }
}

/** An error body returned by the Cherry API. */
interface ErrorEnvelope {
  error?: { message?: string };
}

/** Options for one Cherry API request. */
interface RequestOptions {
  method?: string;
  orgId?: string;
  body?: unknown;
}

/** The configured upstream Cherry API origin. */
export function upstreamOrigin(): string {
  return (process.env.CHERRY_WEB_API_URL ?? 'http://127.0.0.1:3000').replace(/\/+$/, '');
}

/** Extract the caller's bearer token, if present. */
export function bearerToken(request: Request): string | null {
  const value = request.headers.get('authorization');

  if (value === null || !value.toLowerCase().startsWith('bearer ')) {
    return null;
  }

  const token = value.slice(7).trim();

  return token === '' ? null : token;
}

/**
 * Call the upstream API with the caller's token. Never logs headers or bodies
 * because requests may contain write-only provider keys.
 */
async function request(
  token: string,
  path: string,
  options: RequestOptions = {},
): Promise<Response> {
  const headers: Record<string, string> = {
    authorization: `Bearer ${token}`,
    accept: 'application/json',
  };

  if (options.orgId !== undefined) {
    headers['x-cherry-org-id'] = options.orgId;
  }

  if (options.body !== undefined) {
    headers['content-type'] = 'application/json';
  }

  return fetch(`${upstreamOrigin()}${path}`, {
    method: options.method ?? 'GET',
    headers,
    body: options.body === undefined ? undefined : JSON.stringify(options.body),
    cache: 'no-store',
  });
}

async function errorMessage(response: Response): Promise<string> {
  const text = await response.text();

  try {
    const parsed = JSON.parse(text) as ErrorEnvelope;

    if (parsed.error?.message !== undefined) {
      return parsed.error.message;
    }
  } catch {
    // Fall through to the raw (bounded) response text.
  }

  return text.slice(0, 300) || `Cherry API returned ${response.status}`;
}

async function ensureOk(response: Response): Promise<Response> {
  if (!response.ok) {
    throw new CherryApiError(response.status, await errorMessage(response));
  }

  return response;
}

/** Call the upstream API and unwrap the `{ data }` envelope. */
export async function cherryData<T>(
  token: string,
  path: string,
  options: RequestOptions = {},
): Promise<T> {
  const response = await ensureOk(await request(token, path, options));
  const envelope = (await response.json()) as { data?: T };

  if (envelope.data === undefined) {
    throw new CherryApiError(502, 'Cherry API returned an unexpected response.');
  }

  return envelope.data;
}

/** Call a list endpoint, following `next_cursor` until all rows are collected. */
export async function cherryList<T>(
  token: string,
  path: string,
  orgId?: string,
): Promise<T[]> {
  const rows: T[] = [];
  let after: string | null = null;

  do {
    const query = new URLSearchParams({ limit: '100' });

    if (after !== null) {
      query.set('after', after);
    }

    const response = await ensureOk(
      await request(token, `${path}?${query.toString()}`, { orgId }),
    );
    const envelope = (await response.json()) as {
      data?: T[];
      meta?: { next_cursor?: string | null };
    };

    if (!Array.isArray(envelope.data)) {
      throw new CherryApiError(502, 'Cherry API returned an unexpected list response.');
    }

    rows.push(...envelope.data);
    after = envelope.meta?.next_cursor ?? null;
  } while (after !== null);

  return rows;
}

/** Delete a Cherry resource; a 404 means it is already gone. */
export async function cherryDelete(
  token: string,
  path: string,
  orgId?: string,
): Promise<void> {
  const response = await request(token, path, { method: 'DELETE', orgId });

  if (response.status === 404) {
    return;
  }

  await ensureOk(response);
}
