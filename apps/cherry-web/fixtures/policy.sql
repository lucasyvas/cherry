-- SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
-- SPDX-License-Identifier: AGPL-3.0-or-later

-- Register the playground's default authorization policy in tenant zero.
--
-- Applied to the `cherry` database as the compose superuser by the
-- playground's `register-policy` moon task. The policy is ordinary generic
-- auth data: the core/server know only policies marked `is_default` are
-- assigned to non-admin principals during authentication. Idempotent:
-- re-running refreshes the policy metadata and replaces its scope set.

BEGIN;

INSERT INTO cherry.policies (org_id, id, name, is_default)
VALUES (
    '00000000-0000-7000-8000-000000000002',
    '00000000-0000-7000-8000-000000000011',
    'playground',
    true
)
ON CONFLICT (id) DO UPDATE
SET org_id = EXCLUDED.org_id,
    name = EXCLUDED.name,
    is_default = EXCLUDED.is_default,
    deleted_at = NULL,
    deleted_by = NULL;

DELETE FROM cherry.policy_scopes
WHERE org_id = '00000000-0000-7000-8000-000000000002'
  AND policy_id = '00000000-0000-7000-8000-000000000011';

INSERT INTO cherry.policy_scopes (org_id, policy_id, scope)
VALUES
    (
        '00000000-0000-7000-8000-000000000002',
        '00000000-0000-7000-8000-000000000011',
        'views_read'
    ),
    (
        '00000000-0000-7000-8000-000000000002',
        '00000000-0000-7000-8000-000000000011',
        'views_write'
    );

COMMIT;
