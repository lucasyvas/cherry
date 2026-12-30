#!/bin/sh
# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Seed Cherry's default organization from fixtures/demo/seed.sql. Shared by
# cherry-web:seed (local) and release:seed (production): connects as the
# configured admin (PG*) and reads the seed values from the environment.
set -eu

: "${PGHOST:?PGHOST is required}"
: "${PGPORT:?PGPORT is required}"
: "${PGDATABASE:?PGDATABASE is required}"
: "${PGUSER:?PGUSER is required}"
: "${PGPASSWORD:?PGPASSWORD is required}"
: "${CHERRY_SEED_DATABASE_URL:?CHERRY_SEED_DATABASE_URL is required}"
: "${CHERRY_ENCRYPTION_KEY:?CHERRY_ENCRYPTION_KEY is required}"
: "${CHERRY_AI_BASE_URL:?CHERRY_AI_BASE_URL is required}"
: "${CHERRY_AI_MODEL:?CHERRY_AI_MODEL is required}"
: "${CHERRY_AI_API_KEY:?CHERRY_AI_API_KEY is required}"

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
fixture="$script_dir/../fixtures/demo/seed.sql"
catalogue="$script_dir/../fixtures/demo/catalogue.json"

if [ ! -f "$fixture" ] || [ ! -f "$catalogue" ]; then
  echo "seed-cherry: missing fixture under $script_dir/../fixtures/demo" >&2
  exit 1
fi

CHERRY_SEED_CATALOGUE="$(cat "$catalogue")"

export PGHOST PGPORT PGDATABASE PGUSER PGPASSWORD
export CHERRY_SEED_DATABASE_URL CHERRY_SEED_CATALOGUE
export CHERRY_ENCRYPTION_KEY CHERRY_AI_BASE_URL CHERRY_AI_MODEL CHERRY_AI_API_KEY

psql -X -v ON_ERROR_STOP=1 < "$fixture"
