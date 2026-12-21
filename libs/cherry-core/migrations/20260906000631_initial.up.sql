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

-- Seed constants for the rows the migration itself seeds (the system user and
-- the tenant-zero org). Project-owned rows (app, components catalogue, model,
-- secret) are supplied by the project's seed command, not by the migration.
CREATE FUNCTION cherry.default_user_id() RETURNS uuid
LANGUAGE sql IMMUTABLE AS $$ SELECT '00000000-0000-7000-8000-000000000001'::uuid $$;
CREATE FUNCTION cherry.default_user_name() RETURNS text
LANGUAGE sql IMMUTABLE AS $$ SELECT 'cherry' $$;
CREATE FUNCTION cherry.default_org_id() RETURNS uuid
LANGUAGE sql IMMUTABLE AS $$ SELECT '00000000-0000-7000-8000-000000000002'::uuid $$;
CREATE FUNCTION cherry.default_org_name() RETURNS text
LANGUAGE sql IMMUTABLE AS $$ SELECT 'Cherry' $$;

-- Audit: created_by/updated_by = app.user_id, else the system user.
CREATE FUNCTION cherry.audit_user() RETURNS uuid
LANGUAGE sql STABLE
AS $$
    SELECT COALESCE(
        NULLIF(current_setting('app.user_id', true), '')::uuid,
        cherry.default_user_id()
    );
$$;

CREATE FUNCTION cherry.set_audit_fields() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        NEW.created_at := now();
        NEW.created_by := cherry.audit_user();
        NEW.updated_by := NEW.created_by;
    ELSIF TG_OP = 'UPDATE' THEN
        NEW.updated_at := now();
        NEW.updated_by := cherry.audit_user();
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

-- Whether any live row of a table audits the given user.
CREATE FUNCTION cherry.audit_references(table_name text, user_id uuid) RETURNS boolean
LANGUAGE plpgsql STABLE
AS $$
DECLARE
    found boolean;
BEGIN
    EXECUTE format(
        'SELECT EXISTS (SELECT 1 FROM cherry.%I WHERE deleted_at IS NULL AND (created_by = $1 OR updated_by = $1 OR deleted_by = $1))',
        table_name
    ) INTO found USING user_id;
    RETURN found;
END;
$$;

-- Soft-delete a live row (key_where names the row's key columns).
CREATE FUNCTION cherry.apply_soft_delete(table_name text, key_where text) RETURNS void
LANGUAGE plpgsql
AS $$
BEGIN
    EXECUTE format(
        'UPDATE cherry.%I SET deleted_at = now(), deleted_by = cherry.audit_user() WHERE %s AND deleted_at IS NULL',
        table_name, key_where
    );
END;
$$;

CREATE FUNCTION cherry.soft_delete_user() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = cherry
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        PERFORM cherry.apply_soft_delete(replace(TG_TABLE_NAME, 'vw_', ''), format('id = %L', OLD.id));
        RETURN NULL;
    END IF;
    IF OLD.deleted_at IS NULL AND NEW.deleted_at IS NOT NULL
       AND (cherry.audit_references('users', OLD.id)
         OR cherry.audit_references('secrets', OLD.id)
         OR cherry.audit_references('organizations', OLD.id)
         OR cherry.audit_references('models', OLD.id)
         OR cherry.audit_references('components', OLD.id)
         OR cherry.audit_references('components_versions', OLD.id)
         OR cherry.audit_references('apps', OLD.id)
         OR cherry.audit_references('views', OLD.id)
         OR cherry.audit_references('view_layouts', OLD.id)
         OR cherry.audit_references('databases', OLD.id))
    THEN
        PERFORM cherry.restrict_violation('user');
    END IF;
    RETURN NEW;
END;
$$;

CREATE TABLE cherry.users (
    id         uuid PRIMARY KEY,
    name       varchar(64) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    deleted_at timestamptz,
    created_by uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
    CONSTRAINT ck_users_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

ALTER TABLE cherry.users ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY admin_isolation ON cherry.users USING (cherry.is_admin()) WITH CHECK (cherry.is_admin());
CREATE TRIGGER set_audit_fields BEFORE INSERT OR UPDATE ON cherry.users FOR EACH ROW EXECUTE FUNCTION cherry.set_audit_fields();

CREATE VIEW cherry.vw_users WITH (security_invoker = true) AS
    SELECT id, name, created_at, updated_at, created_by, updated_by
    FROM cherry.users WHERE deleted_at IS NULL;

CREATE TRIGGER soft_delete INSTEAD OF DELETE ON cherry.vw_users
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_user();

CREATE TRIGGER guard_soft_delete BEFORE UPDATE ON cherry.users
    FOR EACH ROW EXECUTE FUNCTION cherry.soft_delete_user();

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
    created_by      uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by      uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by      uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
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
       AND (EXISTS (SELECT 1 FROM cherry.databases d WHERE d.org_id = OLD.id AND d.deleted_at IS NULL)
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
    created_by uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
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
    created_by uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
    UNIQUE (org_id, id),
    UNIQUE (org_id, name),
    CONSTRAINT ck_components_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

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
    created_by    uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by    uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by    uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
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
    created_by   uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by   uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by   uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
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
    created_by    uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by    uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by    uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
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
    created_by uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
    UNIQUE (org_id, name),
    UNIQUE (org_id, id),
    CONSTRAINT ck_databases_id_uuid_v7 CHECK (cherry.is_uuid_v7(id))
);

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
    created_by    uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by    uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by    uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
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
    created_by            uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    updated_by            uuid NOT NULL REFERENCES cherry.users (id) ON DELETE RESTRICT,
    deleted_by            uuid REFERENCES cherry.users (id) ON DELETE RESTRICT,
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

-- Seed: the migration seeds only the structurally required rows — the system
-- user (audit FKs reference it) and the tenant-zero org. The project's app,
-- catalogue, model, and secret are created by the seed command.
INSERT INTO cherry.users (id, name)
VALUES (cherry.default_user_id(), cherry.default_user_name());

INSERT INTO cherry.organizations (id, name)
VALUES (cherry.default_org_id(), cherry.default_org_name());

