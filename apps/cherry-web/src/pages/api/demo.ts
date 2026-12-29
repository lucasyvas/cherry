/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import type { APIRoute } from 'astro';
import type { DemoInitializeInput } from '../../lib/api-types';
import { CherryApiError, bearerToken } from '../../lib/cherry-server';
import { DemoError, discoverDemo, initializeDemo } from '../../lib/demo-recipe';
import { errorResponse, json, readJsonObject } from '../../lib/http';

export const prerender = false;

function mapError(error: unknown): Response {
  if (error instanceof DemoError || error instanceof CherryApiError) {
    return errorResponse(error.status, error.message);
  }

  return errorResponse(500, 'Demo initialization failed.');
}

/** Read the caller's demo status without creating or modifying anything. */
export const GET: APIRoute = async ({ request }) => {
  const token = bearerToken(request);

  if (token === null) {
    return errorResponse(401, 'A bearer token is required.');
  }

  try {
    return json({ data: await discoverDemo(token) });
  } catch (error) {
    return mapError(error);
  }
};

/** Initialize or fully reinitialize the caller's demo. */
export const POST: APIRoute = async ({ request }) => {
  const token = bearerToken(request);

  if (token === null) {
    return errorResponse(401, 'A bearer token is required.');
  }

  const body = await readJsonObject(request);

  if (body === null) {
    return errorResponse(400, 'The request body must be a JSON object.');
  }

  try {
    return json(
      { data: await initializeDemo(token, body as unknown as DemoInitializeInput) },
      201,
    );
  } catch (error) {
    return mapError(error);
  }
};
