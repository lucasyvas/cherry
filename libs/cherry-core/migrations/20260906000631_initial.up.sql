-- SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
-- SPDX-License-Identifier: AGPL-3.0-or-later

CREATE SCHEMA IF NOT EXISTS cherry;
CREATE EXTENSION IF NOT EXISTS pgcrypto WITH SCHEMA cherry;

-- App role: non-superuser so FORCE RLS binds.
CREATE ROLE cherry WITH LOGIN;
GRANT USAGE ON SCHEMA cherry TO cherry;
ALTER DEFAULT PRIVILEGES IN SCHEMA cherry GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO cherry;
ALTER DEFAULT PRIVILEGES IN SCHEMA cherry GRANT EXECUTE ON FUNCTIONS TO cherry;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA cherry TO cherry; -- pgcrypto
ALTER ROLE cherry SET search_path TO cherry;

-- Every id is a uuid v7 (RFC 9562): version nibble 7, RFC 4122 variant.
CREATE FUNCTION cherry.is_uuid_v7(id uuid) RETURNS boolean
LANGUAGE sql IMMUTABLE
AS $$
    SELECT (get_byte(uuid_send(id), 6) >> 4) = 7
       AND (get_byte(uuid_send(id), 8) >> 6) = 2
$$;

-- Canonical enum form (SCREAMING_SNAKE), reusable across enum-valued columns.
CREATE FUNCTION cherry.is_enum(value text) RETURNS boolean
LANGUAGE sql IMMUTABLE
AS $$ SELECT value ~ '^[A-Z]+(_[A-Z]+)*$' $$;

-- Seed constants for the rows the migration itself seeds (the system principal and
-- the default org). Project-owned rows (database, app, components catalogue, model)
-- are supplied outside the migration, not by cherry-core.
CREATE FUNCTION cherry.default_principal_id() RETURNS uuid
LANGUAGE sql IMMUTABLE AS $$ SELECT '00000000-0000-7000-8000-000000000001'::uuid $$;
CREATE FUNCTION cherry.default_org_id() RETURNS uuid
LANGUAGE sql IMMUTABLE AS $$ SELECT '00000000-0000-7000-8000-000000000002'::uuid $$;
CREATE FUNCTION cherry.default_org_name() RETURNS text
LANGUAGE sql IMMUTABLE AS $$ SELECT 'Cherry' $$;
CREATE FUNCTION cherry.default_org_admin_policy_id() RETURNS uuid
LANGUAGE sql IMMUTABLE AS $$ SELECT '00000000-0000-7000-8000-000000000003'::uuid $$;

-- Audit: created_by/updated_by = app.principal_id, else the system principal.
CREATE FUNCTION cherry.audit_principal() RETURNS uuid
LANGUAGE sql STABLE
AS $$
    SELECT COALESCE(
        NULLIF(current_setting('app.principal_id', true), '')::uuid,
        cherry.default_principal_id()
    );
$$;

CREATE FUNCTION cherry.set_audit_fields() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        NEW.created_at := now();
        NEW.created_by := cherry.audit_principal();
        NEW.updated_by := NEW.created_by;
    ELSIF TG_OP = 'UPDATE' THEN
        NEW.updated_at := now();
        NEW.updated_by := cherry.audit_principal();
    END IF;
    RETURN NEW;
END;
$$;

-- RLS: app.organization_id = tenant ('' = admin). Every table is either
-- org-isolated (`org_scope`) or admin-only (`is_admin`); there is no per-app
-- scoping.
CREATE FUNCTION cherry.is_admin() RETURNS boolean
LANGUAGE sql STABLE
AS $$ SELECT current_setting('app.organization_id', true) = '' $$;

CREATE FUNCTION cherry.org_id() RETURNS uuid
LANGUAGE sql STABLE
AS $$ SELECT NULLIF(current_setting('app.organization_id', true), '')::uuid $$;

CREATE FUNCTION cherry.is_org(org_id uuid) RETURNS boolean
LANGUAGE sql STABLE
AS $$ SELECT org_id = cherry.org_id() $$;

CREATE FUNCTION cherry.org_scope(org_id uuid) RETURNS boolean
LANGUAGE sql STABLE
AS $$ SELECT cherry.is_admin() OR cherry.is_org(org_id) $$;

-- Soft-delete machinery: a DELETE on a vw_* view, or a base-table UPDATE that
-- sets deleted_at, soft-deletes the row but RESTRICTs while live children
-- reference it. Enforcement lives in the base BEFORE UPDATE trigger; the view
-- trigger only turns DELETE into that UPDATE. Guards are SECURITY DEFINER so
-- child checks see all live rows regardless of the caller's scope (the
-- security_invoker views limit which rows the caller can target).
CREATE FUNCTION cherry.restrict_violation(entity text) RETURNS void
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'soft delete of % blocked: still referenced by live rows', entity
        USING ERRCODE = 'restrict_violation';
END;
$$;

-- Whether any live row of a table audits the given principal.
CREATE FUNCTION cherry.audit_references(table_name text, principal_id uuid) RETURNS boolean
LANGUAGE plpgsql STABLE
AS $$
DECLARE
    found boolean;
BEGIN
    EXECUTE format(
        'SELECT EXISTS (SELECT 1 FROM cherry.%I WHERE deleted_at IS NULL AND (created_by = $1 OR updated_by = $1 OR deleted_by = $1))',
        table_name
    ) INTO found USING principal_id;
    RETURN found;
END;
$$;

-- Soft-delete a live row (key_where names the row's key columns).
CREATE FUNCTION cherry.apply_soft_delete(table_name text, key_where text) RETURNS void
LANGUAGE plpgsql
AS $$
BEGIN
    EXECUTE format(
        'UPDATE cherry.%I SET deleted_at = now(), deleted_by = cherry.audit_principal() WHERE %s AND deleted_at IS NULL',
        table_name, key_where
    );
END;
$$;

CREATE FUNCTION cherry.soft_delete_principal() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
       AND (cherry.audit_references('principals', OLD.id)
         OR cherry.audit_references('secrets', OLD.id)
         OR cherry.audit_references('organizations', OLD.id)
         OR cherry.audit_references('policies', OLD.id)
         OR cherry.audit_references('models', OLD.id)
         OR cherry.audit_references('components', OLD.id)
         OR cherry.audit_references('components_versions', OLD.id)
         OR cherry.audit_references('apps', OLD.id)
         OR cherry.audit_references('views', OLD.id)
         OR cherry.audit_references('view_layouts', OLD.id)
         OR cherry.audit_references('databases', OLD.id)
         OR cherry.audit_references('clients', OLD.id))
    THEN
        PERFORM cherry.restrict_violation('principal');
    END IF;
    RETURN NEW;
END;
$$;

CREATE TABLE cherry.principals (
    id         uuid PRIMARY KEY,
    subject    varchar(255),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz,
    created_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    CONSTRAINT ck_principals_id_uuid_v7 CHECK (cherry.is_uuid_v7(id)),
    CONSTRAINT ck_principals_subject CHECK (subject IS NULL OR subject <> '')
);

-- One Cherry instance trusts one issuer, so an external subject uniquely
-- identifies a principal. The seeded system principal has no subject, so partial
-- uniqueness leaves it out.
CREATE UNIQUE INDEX uq_principals_subject
    ON cherry.principals (subject)
    WHERE subject IS NOT NULL AND deleted_at IS NULL;

ALTER TABLE cherry.principals ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY admin_isolation ON cherry.principals USING (cherry.is_admin()) WITH CHECK (cherry.is_admin());
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.principals FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_principals WITH (security_invoker = true) AS
    SELECT id, subject, created_at, updated_at, created_by, updated_by
    FROM cherry.principals WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_principals
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_principal();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.principals
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_principal();

-- Typed authorization claims assembled into the request auth context. Claims
-- never come from access tokens. The global admin claim bypasses tenant scope
-- checks; it is intentionally not replicated as per-tenant grants. A missing
-- row or NULL admin means no admin claim.
CREATE TABLE cherry.principal_claims (
    principal_id uuid PRIMARY KEY REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    admin        boolean,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE cherry.principal_claims ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY admin_isolation ON cherry.principal_claims USING (cherry.is_admin()) WITH CHECK (cherry.is_admin());

CREATE VIEW cherry.vw_principal_claims WITH (security_invoker = true) AS
    SELECT principal_id, admin, created_at, updated_at
    FROM cherry.principal_claims;

CREATE FUNCTION cherry.soft_delete_secret() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
       AND (EXISTS (SELECT 1 FROM cherry.models m WHERE m.open_ai_key = OLD.id AND m.deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM cherry.databases d WHERE d.secret_id = OLD.id AND d.deleted_at IS NULL))
    THEN
        PERFORM cherry.restrict_violation('secret');
    END IF;
    RETURN NEW;
END;
$$;

CREATE TABLE cherry.secrets (
    id              uuid PRIMARY KEY,
    name            varchar(64) NOT NULL,
    encrypted_value bytea NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    deleted_at      timestamptz,
    created_by      uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by      uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by      uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    CONSTRAINT ck_secrets_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

ALTER TABLE cherry.secrets ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY admin_isolation ON cherry.secrets USING (cherry.is_admin()) WITH CHECK (cherry.is_admin());
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.secrets FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_secrets WITH (security_invoker = true) AS
    SELECT id, name, encrypted_value, created_at, updated_at, created_by, updated_by
    FROM cherry.secrets WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_secrets
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_secret();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.secrets
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_secret();

CREATE FUNCTION cherry.soft_delete_organization() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
       AND (EXISTS (SELECT 1 FROM cherry.policies p WHERE p.org_id = OLD.id AND p.deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM cherry.clients c WHERE c.org_id = OLD.id AND c.deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM cherry.databases d WHERE d.org_id = OLD.id AND d.deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM cherry.models m WHERE m.org_id = OLD.id AND m.deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM cherry.components c WHERE c.org_id = OLD.id AND c.deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM cherry.components_versions cv WHERE cv.org_id = OLD.id AND cv.deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM cherry.apps a WHERE a.org_id = OLD.id AND a.deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM cherry.views v WHERE v.org_id = OLD.id AND v.deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM cherry.view_layouts vl WHERE vl.org_id = OLD.id AND vl.deleted_at IS NULL))
    THEN
        PERFORM cherry.restrict_violation('organization');
    END IF;
    RETURN NEW;
END;
$$;

CREATE TABLE cherry.organizations (
    id         uuid PRIMARY KEY,
    name       varchar(64) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz,
    created_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    CONSTRAINT ck_organizations_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

ALTER TABLE cherry.organizations ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.organizations USING (cherry.org_scope(id)) WITH CHECK (cherry.org_scope(id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.organizations FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_organizations WITH (security_invoker = true) AS
    SELECT id, name, created_at, updated_at, created_by, updated_by
    FROM cherry.organizations WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_organizations
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_organization();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.organizations
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_organization();

-- Tenant-scoped authorization grants: one row per (principal, org, scope).
-- The global admin claim above is separate and bypasses these grants. Grants
-- are additive/idempotent and are read only in admin-scoped auth transactions.
CREATE TABLE cherry.principal_grants (
    principal_id uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    org_id       uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    scope        varchar(64) NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (principal_id, org_id, scope),
    CONSTRAINT ck_principal_grants_scope CHECK (scope <> '')
);

ALTER TABLE cherry.principal_grants ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY admin_isolation ON cherry.principal_grants USING (cherry.is_admin()) WITH CHECK (cherry.is_admin());

CREATE VIEW cherry.vw_principal_grants WITH (security_invoker = true) AS
    SELECT principal_id, org_id, scope, created_at
    FROM cherry.principal_grants;

CREATE INDEX idx_principal_grants_org_id ON cherry.principal_grants (org_id);

-- Principal-level capabilities: not tied to an organization and therefore not
-- representable by org-scoped grants or policies. Only auth/admin transactions
-- read or write them.
CREATE TABLE cherry.principal_scopes (
    principal_id uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    scope        varchar(64) NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (principal_id, scope),
    CONSTRAINT ck_principal_scopes_scope CHECK (scope <> '')
);

ALTER TABLE cherry.principal_scopes ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY admin_isolation ON cherry.principal_scopes USING (cherry.is_admin()) WITH CHECK (cherry.is_admin());

CREATE VIEW cherry.vw_principal_scopes WITH (security_invoker = true) AS
    SELECT principal_id, scope, created_at
    FROM cherry.principal_scopes;

-- Authorization policies: org-owned named documents. The application strictly
-- validates each document on write; when reading, an invalid or unsupported
-- document fails closed for that policy. Effective org access is the union of
-- direct grants and assigned live policies; an assigned org_admin policy is a
-- wildcard over its owning organization only. Soft-deleting a policy makes it
-- ineffective for every assignee and clears its assignments.
CREATE TABLE cherry.policies (
    org_id     uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    id         uuid PRIMARY KEY,
    name       varchar(64) NOT NULL,
    document   jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz,
    created_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    CONSTRAINT ck_policies_id_uuid_v7 CHECK (cherry.is_uuid_v7(id)),
    CONSTRAINT ck_policies_name CHECK (name <> ''),
    CONSTRAINT ck_policies_document CHECK (jsonb_typeof(document) = 'object')
);

CREATE UNIQUE INDEX uq_policies_org_id_name_live
    ON cherry.policies (org_id, name) WHERE deleted_at IS NULL;

ALTER TABLE cherry.policies ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.policies USING (cherry.org_scope(org_id)) WITH CHECK (cherry.org_scope(org_id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.policies FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_policies WITH (security_invoker = true) AS
    SELECT org_id, id, name, document, created_at, updated_at, created_by, updated_by
    FROM cherry.policies WHERE deleted_at IS NULL;

CREATE INDEX idx_policies_org_id_not_deleted
    ON cherry.policies (org_id) WHERE deleted_at IS NULL;

-- Policies assigned to principals. Assignments are explicit; there is no
-- implicit/default attachment during authentication.
CREATE TABLE cherry.principal_policies (
    principal_id uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    policy_id    uuid NOT NULL REFERENCES cherry.policies (id) ON DELETE RESTRICT,
    created_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (principal_id, policy_id)
);

ALTER TABLE cherry.principal_policies ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY admin_isolation ON cherry.principal_policies USING (cherry.is_admin()) WITH CHECK (cherry.is_admin());

CREATE VIEW cherry.vw_principal_policies WITH (security_invoker = true) AS
    SELECT principal_id, policy_id, created_at
    FROM cherry.principal_policies;

CREATE INDEX idx_principal_policies_policy_id ON cherry.principal_policies (policy_id);

-- Client bindings: an org-scoped auth record binding an external subject to a
-- dedicated Cherry principal and, when org scopes are selected, a managed scopes
-- policy. Cherry owns the client's uuid v7 id; external provider client ids and
-- secrets never live here.
CREATE TABLE cherry.clients (
    org_id       uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    id           uuid PRIMARY KEY,
    name         varchar(64) NOT NULL,
    principal_id uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    policy_id    uuid,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    deleted_at   timestamptz,
    created_by   uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by   uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by   uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    FOREIGN KEY (org_id, policy_id) REFERENCES cherry.policies (org_id, id) ON DELETE RESTRICT,
    CONSTRAINT ck_clients_id_uuid_v7 CHECK (cherry.is_uuid_v7(id)),
    CONSTRAINT ck_clients_name CHECK (name <> '')
);

CREATE UNIQUE INDEX uq_clients_org_id_name_live
    ON cherry.clients (org_id, name) WHERE deleted_at IS NULL;

CREATE UNIQUE INDEX uq_clients_principal_id
    ON cherry.clients (principal_id)
    WHERE deleted_at IS NULL;

ALTER TABLE cherry.clients ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.clients USING (cherry.org_scope(org_id)) WITH CHECK (cherry.org_scope(org_id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.clients FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_clients WITH (security_invoker = true) AS
    SELECT org_id, id, name, principal_id, policy_id, created_at, updated_at, created_by, updated_by
    FROM cherry.clients WHERE deleted_at IS NULL;

CREATE INDEX idx_clients_org_id_not_deleted
    ON cherry.clients (org_id) WHERE deleted_at IS NULL;

CREATE INDEX idx_clients_policy_id_not_deleted
    ON cherry.clients (policy_id) WHERE deleted_at IS NULL;

-- A policy cannot be soft-deleted while a live client still references it as
-- its managed policy; other assignments are cleared so the policy is inert.
CREATE FUNCTION cherry.soft_delete_policy() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL THEN
        IF EXISTS (SELECT 1 FROM cherry.clients c
                   WHERE c.org_id = OLD.org_id AND c.policy_id = OLD.id AND c.deleted_at IS NULL)
        THEN
            PERFORM cherry.restrict_violation('policy');
        END IF;
        DELETE FROM cherry.principal_policies WHERE policy_id = OLD.id;
    END IF;
    RETURN NEW;
END;
$$;

CREATE FUNCTION cherry.soft_delete_client() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_policies
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_policy();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.policies
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_policy();

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_clients
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_client();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.clients
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_client();

-- Components: an org's consumer-defined UI catalogues. A catalogue is a stable,
-- named identity; its definitions are append-only `components_versions`
-- snapshots (`catalogue` is a `<slug>: <definition>` map). Updating the
-- catalogue appends a version; an app binds the catalogue (not a version), and
-- each view's artifact pins the exact version it was compiled against.

CREATE FUNCTION cherry.components_version() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    NEW.version := COALESCE(
        (SELECT MAX(version) FROM cherry.components_versions
         WHERE org_id = NEW.org_id AND components_id = NEW.components_id),
        0
    ) + 1;
    RETURN NEW;
END;
$$;

CREATE FUNCTION cherry.soft_delete_components_version() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
       AND EXISTS (SELECT 1 FROM cherry.view_layouts vl
                   WHERE vl.components_version_id = OLD.id AND vl.deleted_at IS NULL)
    THEN
        PERFORM cherry.restrict_violation('components version');
    END IF;
    RETURN NEW;
END;
$$;

CREATE FUNCTION cherry.soft_delete_components() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
       AND EXISTS (SELECT 1 FROM cherry.apps a WHERE a.components_id = OLD.id AND a.deleted_at IS NULL)
    THEN
        PERFORM cherry.restrict_violation('components catalogue');
    END IF;
    RETURN NEW;
END;
$$;

-- A catalogue's versions are its children: tombstone them once the catalogue
-- itself is soft-deleted. The catalogue guard already rejects a delete while a
-- live app binds it, so no live view layout can reference these versions.
CREATE FUNCTION cherry.cascade_components_versions() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    PERFORM cherry.apply_soft_delete('components_versions', format('components_id = %L', OLD.id));
    RETURN NULL;
END;
$$;

CREATE TABLE cherry.components (
    org_id     uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    id         uuid PRIMARY KEY,
    name       varchar(64) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz,
    created_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    CONSTRAINT ck_components_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

CREATE UNIQUE INDEX uq_components_org_id_name_live
    ON cherry.components (org_id, name) WHERE deleted_at IS NULL;

ALTER TABLE cherry.components ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.components USING (cherry.org_scope(org_id)) WITH CHECK (cherry.org_scope(org_id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.components FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_components WITH (security_invoker = true) AS
    SELECT org_id, id, name, created_at, updated_at, created_by, updated_by
    FROM cherry.components WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_components
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_components();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.components
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_components();

CREATE TRIGGER cascade_soft_delete_versions
    AFTER UPDATE ON cherry.components
    FOR EACH ROW
    WHEN (OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL)
    EXECUTE FUNCTION cherry.cascade_components_versions();

CREATE INDEX idx_components_org_id_not_deleted ON cherry.components (org_id) WHERE deleted_at IS NULL;

-- A catalogue's immutable versions. `version` is numbered per catalogue
-- (MAX + 1, tombstones included so numbers are never reused); concurrent
-- creates race on UNIQUE (org_id, components_id, version).
CREATE TABLE cherry.components_versions (
    org_id        uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    id            uuid PRIMARY KEY,
    components_id uuid NOT NULL,
    version       bigint NOT NULL,
    catalogue     jsonb NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    deleted_at    timestamptz,
    created_by    uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by    uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by    uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    UNIQUE (org_id, components_id, version),
    UNIQUE (org_id, components_id, id),
    FOREIGN KEY (org_id, components_id) REFERENCES cherry.components (org_id, id) ON DELETE RESTRICT,
    CONSTRAINT ck_components_versions_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

ALTER TABLE cherry.components_versions ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.components_versions USING (cherry.org_scope(org_id)) WITH CHECK (cherry.org_scope(org_id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.components_versions FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();
CREATE TRIGGER components_version BEFORE INSERT ON cherry.components_versions FOR EACH ROW EXECUTE FUNCTION cherry.components_version();

CREATE VIEW cherry.vw_components_versions WITH (security_invoker = true) AS
    SELECT org_id, id, components_id, version, catalogue, created_at, updated_at, created_by, updated_by
    FROM cherry.components_versions WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_components_versions
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_components_version();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.components_versions
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_components_version();

CREATE INDEX idx_components_versions_org_components_not_deleted
    ON cherry.components_versions (org_id, components_id) WHERE deleted_at IS NULL;

-- Models: an org's AI provider configuration, binding a secret by id.
CREATE FUNCTION cherry.soft_delete_model() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
       AND EXISTS (SELECT 1 FROM cherry.apps a WHERE a.model_id = OLD.id AND a.deleted_at IS NULL)
    THEN
        PERFORM cherry.restrict_violation('model');
    END IF;
    RETURN NEW;
END;
$$;

CREATE TABLE cherry.models (
    org_id       uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    id           uuid PRIMARY KEY,
    model        varchar(128) NOT NULL,
    open_ai_url  varchar(2048) NOT NULL,
    open_ai_key  uuid NOT NULL REFERENCES cherry.secrets (id) ON DELETE RESTRICT,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    deleted_at   timestamptz,
    created_by   uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by   uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by   uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    CONSTRAINT ck_models_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

ALTER TABLE cherry.models ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.models USING (cherry.org_scope(org_id)) WITH CHECK (cherry.org_scope(org_id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.models FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_models WITH (security_invoker = true) AS
    SELECT org_id, id, model, open_ai_url, open_ai_key, created_at, updated_at, created_by, updated_by
    FROM cherry.models WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_models
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_model();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.models
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_model();

CREATE INDEX idx_models_org_id_not_deleted ON cherry.models (org_id) WHERE deleted_at IS NULL;
CREATE INDEX idx_models_open_ai_key_not_deleted ON cherry.models (open_ai_key) WHERE deleted_at IS NULL;

CREATE FUNCTION cherry.soft_delete_app() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
       AND EXISTS (SELECT 1 FROM cherry.views v WHERE v.org_id = OLD.org_id AND v.app_id = OLD.id AND v.deleted_at IS NULL)
    THEN
        PERFORM cherry.restrict_violation('app');
    END IF;
    RETURN NEW;
END;
$$;

-- An app is born bound: `components_id` is required, so a view always inherits a
-- catalogue. The composite unique is the FK target for `views`.
CREATE TABLE cherry.apps (
    org_id        uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    id            uuid PRIMARY KEY,
    name          varchar(64) NOT NULL,
    model_id      uuid,
    components_id uuid NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    deleted_at    timestamptz,
    created_by    uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by    uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by    uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    UNIQUE (org_id, id, components_id),
    FOREIGN KEY (org_id, model_id) REFERENCES cherry.models (org_id, id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, components_id) REFERENCES cherry.components (org_id, id) ON DELETE RESTRICT,
    CONSTRAINT ck_apps_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

ALTER TABLE cherry.apps ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.apps USING (cherry.org_scope(org_id)) WITH CHECK (cherry.org_scope(org_id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.apps FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_apps WITH (security_invoker = true) AS
    SELECT org_id, id, name, model_id, components_id, created_at, updated_at, created_by, updated_by
    FROM cherry.apps WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_apps
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_app();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.apps
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_app();

CREATE INDEX idx_apps_org_id_not_deleted ON cherry.apps (org_id) WHERE deleted_at IS NULL;
CREATE INDEX idx_apps_model_id_not_deleted ON cherry.apps (model_id) WHERE deleted_at IS NULL;
CREATE INDEX idx_apps_components_id_not_deleted ON cherry.apps (org_id, components_id) WHERE deleted_at IS NULL;

-- Databases: an org's reusable database definitions, defined once and bound by
-- views (each view's query runs against a particular database).
CREATE FUNCTION cherry.soft_delete_database() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
       AND EXISTS (SELECT 1 FROM cherry.views v WHERE v.database_id = OLD.id AND v.deleted_at IS NULL)
    THEN
        PERFORM cherry.restrict_violation('database');
    END IF;
    RETURN NEW;
END;
$$;

CREATE TABLE cherry.databases (
    org_id     uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    id         uuid PRIMARY KEY,
    name       varchar(64) NOT NULL,
    schema     varchar(64) NOT NULL,
    dialect    varchar(64) NOT NULL CONSTRAINT ck_databases_dialect CHECK (cherry.is_enum(dialect)),
    secret_id  uuid NOT NULL REFERENCES cherry.secrets (id) ON DELETE RESTRICT,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz,
    created_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    CONSTRAINT ck_databases_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

CREATE UNIQUE INDEX uq_databases_org_id_name_live
    ON cherry.databases (org_id, name) WHERE deleted_at IS NULL;

ALTER TABLE cherry.databases ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.databases USING (cherry.org_scope(org_id)) WITH CHECK (cherry.org_scope(org_id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.databases FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_databases WITH (security_invoker = true) AS
    SELECT org_id, id, name, schema, dialect, secret_id, created_at, updated_at, created_by, updated_by
    FROM cherry.databases WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_databases
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_database();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.databases
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_database();

CREATE INDEX idx_databases_org_id_not_deleted ON cherry.databases (org_id) WHERE deleted_at IS NULL;
CREATE INDEX idx_databases_secret_id_not_deleted ON cherry.databases (secret_id) WHERE deleted_at IS NULL;

CREATE FUNCTION cherry.soft_delete_view() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL THEN
        -- A view's layouts are its artifacts; tombstone them with the view so
        -- they stop pinning versions and never surface on a deleted view.
        PERFORM cherry.apply_soft_delete('view_layouts', format('view_id = %L', OLD.id));
    END IF;
    RETURN NEW;
END;
$$;

-- A view inherits its app's catalogue: `components_id` is required and must
-- equal the app's, enforced by the composite FK. The composite unique is the FK
-- target for `view_layouts`.
CREATE TABLE cherry.views (
    org_id        uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    id            uuid PRIMARY KEY,
    app_id        uuid NOT NULL,
    components_id uuid NOT NULL,
    prompt        varchar(16384) NOT NULL,
    database_id   uuid NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    deleted_at    timestamptz,
    created_by    uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by    uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by    uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    UNIQUE (org_id, id, components_id),
    FOREIGN KEY (org_id, app_id, components_id) REFERENCES cherry.apps (org_id, id, components_id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, database_id) REFERENCES cherry.databases (org_id, id) ON DELETE RESTRICT,
    CONSTRAINT ck_views_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

ALTER TABLE cherry.views ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.views USING (cherry.org_scope(org_id)) WITH CHECK (cherry.org_scope(org_id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.views FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_views WITH (security_invoker = true) AS
    SELECT org_id, id, app_id, components_id, prompt, database_id, created_at, updated_at, created_by, updated_by
    FROM cherry.views WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_views
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_view();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.views
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_view();

CREATE INDEX idx_views_org_id_not_deleted ON cherry.views (org_id) WHERE deleted_at IS NULL;
CREATE INDEX idx_views_app_id_not_deleted ON cherry.views (org_id, app_id) WHERE deleted_at IS NULL;
CREATE INDEX idx_views_components_id_not_deleted ON cherry.views (org_id, components_id) WHERE deleted_at IS NULL;
CREATE INDEX idx_views_database_id_not_deleted ON cherry.views (database_id) WHERE deleted_at IS NULL;

-- View layouts: a view's compiled artifacts. Each row pins the exact catalogue
-- version the winning query and validated A2UI surface layout were generated
-- against; the two composite FKs guarantee the version belongs to the view's
-- (== its app's) catalogue. One row per (view, version); a re-render upserts it.
CREATE FUNCTION cherry.soft_delete_view_layout() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TABLE cherry.view_layouts (
    org_id                uuid NOT NULL REFERENCES cherry.organizations (id) ON DELETE RESTRICT,
    id                    uuid PRIMARY KEY,
    view_id               uuid NOT NULL,
    components_id         uuid NOT NULL,
    components_version_id uuid NOT NULL,
    query                 text NOT NULL,
    layout                jsonb NOT NULL,
    created_at            timestamptz NOT NULL DEFAULT now(),
    updated_at            timestamptz NOT NULL DEFAULT now(),
    deleted_at            timestamptz,
    created_by            uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    updated_by            uuid NOT NULL REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    deleted_by            uuid REFERENCES cherry.principals (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    UNIQUE (org_id, view_id, components_version_id),
    FOREIGN KEY (org_id, view_id, components_id) REFERENCES cherry.views (org_id, id, components_id) ON DELETE RESTRICT,
    FOREIGN KEY (org_id, components_id, components_version_id) REFERENCES cherry.components_versions (org_id, components_id, id) ON DELETE RESTRICT,
    CONSTRAINT ck_view_layouts_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

ALTER TABLE cherry.view_layouts ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY org_isolation ON cherry.view_layouts USING (cherry.org_scope(org_id)) WITH CHECK (cherry.org_scope(org_id));
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.view_layouts FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_view_layouts WITH (security_invoker = true) AS
    SELECT org_id, id, view_id, components_id, components_version_id, query, layout, created_at, updated_at, created_by, updated_by
    FROM cherry.view_layouts WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_view_layouts
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_view_layout();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.view_layouts
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_view_layout();

CREATE INDEX idx_view_layouts_org_view_not_deleted ON cherry.view_layouts (org_id, view_id) WHERE deleted_at IS NULL;
CREATE INDEX idx_view_layouts_version_id_not_deleted ON cherry.view_layouts (org_id, components_version_id) WHERE deleted_at IS NULL;

-- Seed: the migration seeds platform bootstrap rows — the system principal
-- (audit FKs reference it), the default org, and its system org_admin policy.
-- Startup assigns that policy to the configured admin. The project's database,
-- app, catalogue, and model are created by project seed tooling.
INSERT INTO cherry.principals (id)
VALUES (cherry.default_principal_id());

INSERT INTO cherry.organizations (id, name)
VALUES (cherry.default_org_id(), cherry.default_org_name());

INSERT INTO cherry.policies (org_id, id, name, document)
VALUES (
    cherry.default_org_id(),
    cherry.default_org_admin_policy_id(),
    'org_admin',
    '{"version":1,"type":"org_admin"}'::jsonb
);
