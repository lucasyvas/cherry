/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { webDatabaseUrl } from '../src/lib/web-database.ts';

const url = webDatabaseUrl(process.env);

if (url === undefined) {
  console.error('CHERRY_WEB_DATABASE_* is incomplete');
  process.exit(1);
}

process.stdout.write(url);
