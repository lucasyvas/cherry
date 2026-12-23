/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/// <reference types="astro/client" />

/** The `PUBLIC_` variables the docs app reads (inlined at build time). */
interface ImportMetaEnv {
  readonly PUBLIC_CHERRY_API_BASE?: string;
  readonly PUBLIC_CHERRY_ORGANIZATION_ID?: string;
  readonly PUBLIC_CHERRY_APP_ID?: string;
  readonly PUBLIC_CHERRY_DATABASE?: string;
  readonly PUBLIC_CHERRY_AUTH_ISSUER?: string;
  readonly PUBLIC_CHERRY_AUTH_CLIENT_ID?: string;
  readonly PUBLIC_CHERRY_AUTH_REDIRECT_URI?: string;
  readonly PUBLIC_CHERRY_AUTH_POST_LOGOUT_REDIRECT_URI?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
