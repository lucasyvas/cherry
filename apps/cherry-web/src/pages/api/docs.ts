/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import type { APIRoute } from 'astro';
import { proxyToCherry } from '../../lib/proxy';

export const prerender = false;

/** Proxy the OpenAPI documentation UI at `/api/docs`. */
export const GET: APIRoute = ({ request }) => proxyToCherry(request, '/api/docs');
