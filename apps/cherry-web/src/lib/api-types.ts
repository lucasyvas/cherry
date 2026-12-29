/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/** Types shared by the web server routes and browser components. */

/** One client-assignable scope from `/v1/auth/scopes`. */
export interface ScopeInfo {
  name: string;
  description: string;
}

/** An organization accessible to the signed-in principal. */
export interface AccessibleOrganization {
  organization_id: string;
  name: string;
  org_admin: boolean;
  scopes: string[];
}

/** The signed-in principal returned by `/v1/auth/me`. */
export interface AuthMe {
  principal_id: string;
  subject: string;
  admin: boolean;
  can_create_organization: boolean;
  organizations: AccessibleOrganization[];
}

/** The resolved demo resources used by the playground. */
export interface DemoConfig {
  organization_id: string;
  app_id: string;
  components_id: string;
  database_id: string;
  model_id: string;
  database: string;
}

/** Passive demo discovery result. */
export type DemoStatus =
  | { status: 'ready'; demo: DemoConfig }
  | { status: 'mismatch'; organization_id: string; app_id: string }
  | { status: 'missing' };

/** User-supplied OpenAI-compatible provider configuration (key write-only). */
export interface ProviderInput {
  base_url: string;
  model: string;
  api_key: string;
}

/** Request body for `POST /api/demo`. */
export interface DemoInitializeInput {
  provider: ProviderInput;
  organization_id?: string;
  confirm_replace?: boolean;
}

/** Cherry client metadata returned by `/v1/auth/clients`. */
export interface CherryClient {
  org_id: string;
  id: string;
  name: string;
  principal_id: string;
  subject: string;
  scopes: string[];
  created_at: string;
  updated_at: string;
}

/** Request body for `POST /api/credentials`. */
export interface CredentialInput {
  organization_id: string;
  name: string;
  scopes: string[];
}

/** One-time provider credential response from `POST /api/credentials`. */
export interface CredentialResult {
  client_id: string;
  client_secret: string;
  cherry_client: CherryClient;
}
