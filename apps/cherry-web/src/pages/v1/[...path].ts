/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import type { APIRoute } from 'astro';
import { proxyToCherry } from '../../lib/proxy';

export const prerender = false;

const proxy: APIRoute = ({ request, params }) => {
  const suffix = typeof params.path === 'string' ? params.path : '';
  const path = `/v1${suffix === '' ? '' : `/${suffix}`}`;
  return proxyToCherry(request, path);
};

export const GET = proxy;
export const HEAD = proxy;
export const POST = proxy;
export const PUT = proxy;
export const PATCH = proxy;
export const DELETE = proxy;
export const OPTIONS = proxy;
