/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import config from '../../fixtures/demo/config.json';

/** Recipe names shared by the demo server route, UI, and seed task. */

/** Fixed app name that marks an organization's playground demo. */
export const DEMO_APP_NAME = config.app_name;
/** Fixed database binding name for the shared demo dataset. */
export const DEMO_DATABASE_NAME = config.database_name;
/** Fixed schema queried in the shared demo dataset. */
export const DEMO_DATABASE_SCHEMA = config.database_schema;
/** Fixed SQL dialect for the shared demo dataset. */
export const DEMO_DATABASE_DIALECT = config.database_dialect;
/** Catalogue name used when the demo catalogue is created. */
export const DEMO_CATALOGUE_NAME = config.catalogue_name;
/** Display name used when initializing creates an organization. */
export const DEMO_ORGANIZATION_NAME = config.organization_name;
