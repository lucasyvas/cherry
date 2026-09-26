-- SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
-- SPDX-License-Identifier: AGPL-3.0-or-later

-- Revert the initial schema. Everything it creates lives in the `cherry`
-- schema (including the pgcrypto extension), and the app role owns nothing, so
-- dropping the schema and the role is a complete teardown.
DROP SCHEMA IF EXISTS cherry CASCADE;
DROP ROLE IF EXISTS cherry;
