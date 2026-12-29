/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/** Browser helpers for calling Cherry (`/v1`) and cherry-web (`/api`) routes. */

import type { AuthMe } from './api-types';
import { apiUrl } from './api-base';
import { getAccessToken } from './auth';

interface ErrorEnvelope {
  error?: { message?: string };
}

/** One browser API failure with its HTTP status and server message. */
export class BrowserApiError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'BrowserApiError';
    this.status = status;
  }
}

/** Convert an unknown thrown value into a displayable message. */
export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Parse a response body and surface API errors as a `BrowserApiError`. */
async function readPayload(response: Response): Promise<unknown> {
  const text = await response.text();

  let payload: unknown;

  try {
    payload = text === '' ? {} : JSON.parse(text);
  } catch {
    throw new BrowserApiError(response.status, `The server returned ${response.status}.`);
  }

  if (!response.ok) {
    const message = (payload as ErrorEnvelope).error?.message;
    throw new BrowserApiError(response.status, message ?? `The server returned ${response.status}.`);
  }

  return payload;
}

/** Read an envelope response as `{ data }`, or throw a `BrowserApiError`. */
export async function readEnvelope<T>(response: Response): Promise<T> {
  const payload = await readPayload(response);
  const data = (payload as { data?: T }).data;

  if (data === undefined) {
    throw new BrowserApiError(response.status, 'The server returned an unexpected response.');
  }

  return data;
}

async function authedFetch(url: string, init: RequestInit, orgId?: string): Promise<Response> {
  const token = await getAccessToken();

  if (token === null) {
    throw new BrowserApiError(401, 'Sign in to continue.');
  }

  const headers = new Headers(init.headers);

  headers.set('authorization', `Bearer ${token}`);
  headers.set('accept', 'application/json');

  if (orgId !== undefined) {
    headers.set('x-cherry-org-id', orgId);
  }

  if (init.body !== undefined && !headers.has('content-type')) {
    headers.set('content-type', 'application/json');
  }

  return fetch(url, { ...init, headers });
}

/** Fetch a Cherry API path (`/v1/...`) with the current bearer token. */
export async function cherryJson<T>(
  path: string,
  init: RequestInit = {},
  orgId?: string,
): Promise<T> {
  return readEnvelope<T>(await authedFetch(apiUrl(path), init, orgId));
}

/** Fetch a cherry-web local route (`/api/...`) with the current bearer token. */
export async function webJson<T>(path: string, init: RequestInit = {}): Promise<T> {
  return readEnvelope<T>(await authedFetch(path, init));
}

/** Follow a paginated Cherry list endpoint and collect all pages. */
export async function cherryList<T>(path: string): Promise<T[]> {
  const rows: T[] = [];
  let after: string | null = null;

  do {
    const query = new URLSearchParams({ limit: '100' });

    if (after !== null) {
      query.set('after', after);
    }

    const payload = await readPayload(
      await authedFetch(apiUrl(`${path}?${query.toString()}`), {}),
    );
    const envelope = payload as {
      data?: T[];
      meta?: { next_cursor?: string | null };
    };

    if (!Array.isArray(envelope.data)) {
      throw new BrowserApiError(502, 'The server returned an unexpected list response.');
    }

    rows.push(...envelope.data);
    after = envelope.meta?.next_cursor ?? null;
  } while (after !== null);

  return rows;
}

/** Resolve the authenticated principal for `/v1/auth/me`. */
export function authMe(): Promise<AuthMe> {
  return cherryJson<AuthMe>('/v1/auth/me');
}
