-- SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
-- SPDX-License-Identifier: AGPL-3.0-or-later

-- Register the playground's `demo` datasource in tenant zero.
--
-- Applied to the `cherry` database as the compose superuser by the
-- playground's `register-datasource` moon task, which passes `url` and `key`
-- as psql variables. Idempotent: re-running refreshes the secret and the
-- registration.

INSERT INTO cherry.secrets (id, name, encrypted_value)
VALUES (
    '00000000-0000-7000-8000-00000000000f',
    'database_url',
    cherry.pgp_sym_encrypt(:'url', :'key')
)
ON CONFLICT (id) DO UPDATE
SET encrypted_value = EXCLUDED.encrypted_value;

INSERT INTO cherry.databases (org_id, id, name, schema, dialect, secret_id)
VALUES (
    '00000000-0000-7000-8000-000000000002',
    '00000000-0000-7000-8000-000000000010',
    'demo',
    'public',
    'POSTGRES',
    '00000000-0000-7000-8000-00000000000f'
)
ON CONFLICT (org_id, name) DO UPDATE
SET schema = EXCLUDED.schema,
    dialect = EXCLUDED.dialect,
    secret_id = EXCLUDED.secret_id;
