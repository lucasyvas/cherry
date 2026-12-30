-- SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
-- SPDX-License-Identifier: AGPL-3.0-or-later

-- Seed the playground demo into cherry-core's default organization with
-- fixed ids. Applied to Cherry's database by seed-cherry.sh (shared by
-- cherry-web:seed and release:seed) using the configured Postgres admin and
-- environment-driven values. Idempotent: re-running refreshes the catalogue,
-- database binding, and model.

\getenv catalogue CHERRY_SEED_CATALOGUE
\getenv url CHERRY_SEED_DATABASE_URL
\getenv key CHERRY_ENCRYPTION_KEY
\getenv base_url CHERRY_AI_BASE_URL
\getenv model CHERRY_AI_MODEL
\getenv api_key CHERRY_AI_API_KEY

BEGIN;

INSERT INTO cherry.components (org_id, id, name)
VALUES (
    '00000000-0000-7000-8000-000000000002',
    '00000000-0000-7000-8000-000000000021',
    'cherry-ui'
)
ON CONFLICT (org_id, id) DO UPDATE
SET name = EXCLUDED.name;

INSERT INTO cherry.components_versions (org_id, id, components_id, catalogue)
VALUES (
    '00000000-0000-7000-8000-000000000002',
    '00000000-0000-7000-8000-000000000022',
    '00000000-0000-7000-8000-000000000021',
    :'catalogue'::jsonb
)
ON CONFLICT (org_id, id) DO UPDATE
SET catalogue = EXCLUDED.catalogue;

INSERT INTO cherry.secrets (id, name, encrypted_value)
VALUES (
    '00000000-0000-7000-8000-000000000023',
    'database_url',
    cherry.pgp_sym_encrypt(:'url', :'key')
)
ON CONFLICT (id) DO UPDATE
SET encrypted_value = EXCLUDED.encrypted_value;

INSERT INTO cherry.databases (org_id, id, name, schema, dialect, secret_id)
VALUES (
    '00000000-0000-7000-8000-000000000002',
    '00000000-0000-7000-8000-000000000024',
    'demo',
    'public',
    'POSTGRES',
    '00000000-0000-7000-8000-000000000023'
)
ON CONFLICT (org_id, id) DO UPDATE
SET name = EXCLUDED.name,
    schema = EXCLUDED.schema,
    dialect = EXCLUDED.dialect,
    secret_id = EXCLUDED.secret_id;

INSERT INTO cherry.secrets (id, name, encrypted_value)
VALUES (
    '00000000-0000-7000-8000-000000000025',
    'open_ai_key',
    cherry.pgp_sym_encrypt(:'api_key', :'key')
)
ON CONFLICT (id) DO UPDATE
SET encrypted_value = EXCLUDED.encrypted_value;

INSERT INTO cherry.models (org_id, id, model, open_ai_url, open_ai_key)
VALUES (
    '00000000-0000-7000-8000-000000000002',
    '00000000-0000-7000-8000-000000000026',
    :'model',
    :'base_url',
    '00000000-0000-7000-8000-000000000025'
)
ON CONFLICT (org_id, id) DO UPDATE
SET model = EXCLUDED.model,
    open_ai_url = EXCLUDED.open_ai_url,
    open_ai_key = EXCLUDED.open_ai_key;

INSERT INTO cherry.apps (org_id, id, name, model_id, components_id)
VALUES (
    '00000000-0000-7000-8000-000000000002',
    '00000000-0000-7000-8000-000000000027',
    'cherry-demo',
    '00000000-0000-7000-8000-000000000026',
    '00000000-0000-7000-8000-000000000021'
)
ON CONFLICT (org_id, id) DO UPDATE
SET name = EXCLUDED.name,
    model_id = EXCLUDED.model_id,
    components_id = EXCLUDED.components_id;

COMMIT;
