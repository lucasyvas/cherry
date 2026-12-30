#!/bin/sh
# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Ensure the cherry_web role, database, and schema grants exist. Connects as
# the configured admin (PGHOST/PGPORT/PGDATABASE/PGUSER/PGPASSWORD) and reads
# the target identity from CHERRY_WEB_DATABASE_NAME/USERNAME/PASSWORD.
set -eu

: "${PGHOST:?PGHOST is required}"
: "${PGPORT:?PGPORT is required}"
: "${PGDATABASE:?PGDATABASE is required}"
: "${PGUSER:?PGUSER is required}"
: "${PGPASSWORD:?PGPASSWORD is required}"
: "${CHERRY_WEB_DATABASE_NAME:?CHERRY_WEB_DATABASE_NAME is required}"
: "${CHERRY_WEB_DATABASE_USERNAME:?CHERRY_WEB_DATABASE_USERNAME is required}"
: "${CHERRY_WEB_DATABASE_PASSWORD:?CHERRY_WEB_DATABASE_PASSWORD is required}"

export PGHOST PGPORT PGDATABASE PGUSER PGPASSWORD
export CHERRY_WEB_DATABASE_NAME CHERRY_WEB_DATABASE_USERNAME CHERRY_WEB_DATABASE_PASSWORD

psql -X -v ON_ERROR_STOP=1 <<'SQL'
\getenv web_db CHERRY_WEB_DATABASE_NAME
\getenv web_user CHERRY_WEB_DATABASE_USERNAME
\getenv web_password CHERRY_WEB_DATABASE_PASSWORD
SELECT format('CREATE ROLE %I LOGIN', :'web_user')
WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = :'web_user') \gexec
SELECT format('ALTER ROLE %I WITH LOGIN PASSWORD %L', :'web_user', :'web_password') \gexec
SELECT format('CREATE DATABASE %I', :'web_db')
WHERE NOT EXISTS (SELECT FROM pg_database WHERE datname = :'web_db') \gexec
SQL

PGDATABASE="$CHERRY_WEB_DATABASE_NAME" psql -X -v ON_ERROR_STOP=1 <<'SQL'
\getenv web_db CHERRY_WEB_DATABASE_NAME
\getenv web_user CHERRY_WEB_DATABASE_USERNAME
SELECT format('GRANT USAGE, CREATE ON SCHEMA public TO %I', :'web_user') \gexec
SELECT format('GRANT ALL PRIVILEGES ON DATABASE %I TO %I', :'web_db', :'web_user') \gexec
-- Legacy local volumes may have demo tables created by the admin role;
-- hand them to the runtime role so destructive reloads remain possible.
SELECT format('ALTER TABLE public.%I OWNER TO %I', tablename, :'web_user')
FROM pg_tables
WHERE schemaname = 'public'
  AND tableowner = current_user
\gexec
SELECT format('ALTER SEQUENCE public.%I OWNER TO %I', sequencename, :'web_user')
FROM pg_sequences
WHERE schemaname = 'public'
  AND sequenceowner = current_user
\gexec
SQL
