#!/bin/sh
# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Load fixtures/demo/data.sql into the configured database. Default is a
# destructive reload for local development; --if-empty skips when the demo
# schema is already present (release bootstrap).
set -eu

if_empty=0
if [ "$#" -gt 0 ]; then
  case "$1" in
    --if-empty)
      if_empty=1
      ;;
    *)
      echo "usage: $0 [--if-empty]" >&2
      exit 2
      ;;
  esac
fi

if [ "$#" -gt 1 ]; then
  echo "usage: $0 [--if-empty]" >&2
  exit 2
fi

: "${PGHOST:?PGHOST is required}"
: "${PGPORT:?PGPORT is required}"
: "${PGDATABASE:?PGDATABASE is required}"
: "${PGUSER:?PGUSER is required}"
: "${PGPASSWORD:?PGPASSWORD is required}"

export PGHOST PGPORT PGDATABASE PGUSER PGPASSWORD

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
fixture="$script_dir/../fixtures/demo/data.sql"

if [ ! -f "$fixture" ]; then
  echo "load-demo-data: missing fixture: $fixture" >&2
  exit 1
fi

if [ "$if_empty" -eq 1 ]; then
  loaded="$(psql -X -Atqc "select to_regclass('public.customers') is not null")"

  if [ "$loaded" = "t" ]; then
    echo "load-demo-data: data already loaded; skipping" >&2
    exit 0
  fi
fi

psql -X -v ON_ERROR_STOP=1 < "$fixture"
