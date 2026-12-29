/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import type { APIRoute } from 'astro';
import { proxyToCherry } from '../../../lib/proxy';

export const prerender = false;

const proxy: APIRoute = ({ request, params }) => {
  const suffix = typeof params.path === 'string' ? params.path : '';
  return proxyToCherry(request, `/api/docs/${suffix}`);
};

export const GET = proxy;
export const HEAD = proxy;
