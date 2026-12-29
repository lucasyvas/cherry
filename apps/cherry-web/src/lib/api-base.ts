/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/** Browser-facing API origin normalization shared by the SDK and auth client. */

/**
 * The same-origin API base. A legacy `/api` value from an older local env is
 * normalized to the origin root because browser traffic now uses `/v1` and
 * `/api/docs` directly; `/api/*` is reserved for cherry-web's own routes.
 */
export function apiBase(): string {
  const configured = (import.meta.env.PUBLIC_CHERRY_API_BASE ?? '').trim().replace(/\/+$/, '');
  return configured === '/api' ? '' : configured;
}

/** Build a browser API URL from a leading-slash path. */
export function apiUrl(path: string): string {
  return `${apiBase()}${path}`;
}
