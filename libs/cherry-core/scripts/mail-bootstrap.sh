#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Bootstrap the local development mail path by pointing Zitadel's SMTP
# provider at the Mailpit container, using the PAT saved by auth-bootstrap.sh.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"

ISSUER="http://localhost:8080"
API_BASE="${CHERRY_AUTH_API_URL:-$ISSUER}"
API_BASE="${API_BASE%/}"

PAT_STATE_PATH="$ROOT/.auth/pat"
SMTP_HOST="mailpit:1025"
SMTP_SENDER_ADDRESS="noreply@cherry.localhost"
SMTP_SENDER_NAME="Cherry"
SMTP_DESCRIPTION="Local Mailpit email capture"

fail() {
  printf '%s\n' "$*" >&2
  exit 1
}

trim() {
  local value="$1"

  value="${value#"${value%%[![:space:]]*}"}"
  value="${value%"${value##*[![:space:]]}"}"

  printf '%s' "$value"
}

read_pat() {
  local pat

  if [[ ! -r "$PAT_STATE_PATH" ]]; then
    fail "could not read the Zitadel PAT at $PAT_STATE_PATH"
  fi

  if ! pat="$(cat "$PAT_STATE_PATH")"; then
    fail "could not read the Zitadel PAT at $PAT_STATE_PATH"
  fi

  pat="$(trim "$pat")"

  if [[ -z "$pat" ]]; then
    fail "empty Zitadel PAT at $PAT_STATE_PATH; run 'mise run auth:up' first"
  fi

  printf '%s' "$pat"
}

api_post() {
  local pat="$1" path="$2" body="${3-}"
  local output status response_body
  local -a args=(-sS --max-time 15 -X POST -H "Authorization: Bearer $pat" -w $'\n%{http_code}')

  if [[ -n "$body" ]]; then
    args+=(-H 'Content-Type: application/json' --data "$body")
  fi

  if ! output="$(curl "${args[@]}" "$API_BASE$path")"; then
    fail "request to Zitadel failed for $path"
  fi

  status="${output##*$'\n'}"
  response_body="${output%$'\n'*}"

  if [[ ! "$status" =~ ^2[0-9][0-9]$ ]]; then
    fail "Zitadel returned $status for $path: $response_body"
  fi

  if ! jq -e . >/dev/null 2>&1 <<< "$response_body"; then
    fail "Zitadel returned invalid JSON for $path: $response_body"
  fi

  printf '%s' "$response_body"
}

activate_email_provider() {
  local pat="$1" provider_id="$2"

  api_post "$pat" "/admin/v1/email/$provider_id/_activate" >/dev/null

  printf 'local SMTP email provider activated: provider_id=%s\n' "$provider_id"
}

ensure_local_smtp() {
  local pat="$1" existing provider_id state body created

  existing="$(api_post "$pat" /admin/v1/email/_search '{}')"

  if ! jq -e '((.result // []) | type) == "array" and all((.result // [])[]; type == "object")' \
    >/dev/null 2>&1 <<< "$existing"; then
    fail "Zitadel returned invalid JSON for /admin/v1/email/_search"
  fi

  provider_id="$(jq -r '.result[0].id? // empty' <<< "$existing")"
  state="$(jq -r '.result[0].state? // ""' <<< "$existing")"

  if [[ -n "$provider_id" ]]; then
    if [[ "$state" != "EMAIL_PROVIDER_ACTIVE" ]]; then
      activate_email_provider "$pat" "$provider_id"
    fi

    return 0
  fi

  body="$(jq -n --arg senderAddress "$SMTP_SENDER_ADDRESS" \
    --arg senderName "$SMTP_SENDER_NAME" \
    --arg host "$SMTP_HOST" \
    --arg description "$SMTP_DESCRIPTION" \
    '{senderAddress:$senderAddress,senderName:$senderName,tls:false,host:$host,description:$description,none:{}}')"

  created="$(api_post "$pat" /admin/v1/email/smtp "$body")"

  if ! provider_id="$(jq -r 'if (.id | type) == "string" then .id else empty end' <<< "$created")"; then
    fail "Zitadel returned an invalid email provider response"
  fi

  if [[ -z "$provider_id" ]]; then
    fail "Zitadel returned invalid JSON for /admin/v1/email/smtp: missing id"
  fi

  activate_email_provider "$pat" "$provider_id"

  printf 'local SMTP email provider configured and activated: provider_id=%s host=%s\n' \
    "$provider_id" "$SMTP_HOST"
}

PAT="$(read_pat)"
ensure_local_smtp "$PAT"

printf 'local mail bootstrap complete: host=%s\n' "$SMTP_HOST"
