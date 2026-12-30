/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * Build the web demo Postgres URL from the same component env contract used
 * locally, by release tasks, and on Render.
 */
export function webDatabaseUrl(
  env: NodeJS.ProcessEnv = process.env,
): string | undefined {
  const host = env.CHERRY_WEB_DATABASE_HOST?.trim();
  const port = env.CHERRY_WEB_DATABASE_PORT?.trim();
  const name = env.CHERRY_WEB_DATABASE_NAME?.trim();
  const username = env.CHERRY_WEB_DATABASE_USERNAME?.trim();
  const password = env.CHERRY_WEB_DATABASE_PASSWORD;

  if (!host || !port || !name || !username || !password) {
    return undefined;
  }

  const encodedName = encodeURIComponent(name);
  const encodedUsername = encodeURIComponent(username);
  const encodedPassword = encodeURIComponent(password);

  return `postgres://${encodedUsername}:${encodedPassword}@${host}:${port}/${encodedName}`;
}
