/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** The org whose app/database this playground talks to. */
  readonly VITE_CHERRY_ORGANIZATION_ID?: string;
  /** The app whose bound catalogue and views are used. */
  readonly VITE_CHERRY_APP_ID?: string;
  /** The database name a created view binds to. */
  readonly VITE_CHERRY_DATABASE?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
