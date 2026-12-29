/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/** JSON response and request helpers shared by cherry-web's server routes. */

/** Build a JSON response with the cherry-web content type. */
export function json(data: unknown, status = 200): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { 'content-type': 'application/json; charset=utf-8' },
  });
}

/** Build the standard `{ error: { message } }` response envelope. */
export function errorResponse(status: number, message: string): Response {
  return json({ error: { message } }, status);
}

/** Read a request body only when it is a JSON object (not null or an array). */
export async function readJsonObject(
  request: Request,
): Promise<Record<string, unknown> | null> {
  try {
    const body: unknown = await request.json();

    if (typeof body !== 'object' || body === null || Array.isArray(body)) {
      return null;
    }

    return body as Record<string, unknown>;
  } catch {
    return null;
  }
}
