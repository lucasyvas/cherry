/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import type { APIRoute } from 'astro';
import { json } from '../lib/http';

export const prerender = false;

/** Liveness endpoint for the Node deployment; does not probe dependencies. */
export const GET: APIRoute = () => json({ status: 'ok' });
