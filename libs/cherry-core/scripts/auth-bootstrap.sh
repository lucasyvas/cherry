#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Bootstrap the local Zitadel development instance. Finds the first-instance
# PAT, provisions the cherry-dev service account, resolves the seeded human
# admin subject, and writes the resulting CHERRY_AUTH_* values to .env.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"

ISSUER="http://localhost:8080"
JWKS_URL="http://localhost:8080/oauth/v2/keys"
API_BASE="${CHERRY_AUTH_API_URL:-$ISSUER}"
API_BASE="${API_BASE%/}"

PAT_STATE_PATH="$ROOT/.auth/pat"
ENV_PATH="$ROOT/.env"
ENV_EXAMPLE_PATH="$ROOT/.env.example"

SERVICE_USERNAME="cherry-dev"
ADMIN_USERNAME="admin@cherry.local"
SERVICE_NAME="Cherry Dev"
SERVICE_DESCRIPTION="Local Cherry API service account"
AUDIENCE_SCOPE="urn:zitadel:iam:org:project:id:zitadel:aud"

READY_ATTEMPTS=60
TOKEN_ATTEMPTS=30
RETRY_DELAY=1

API_STATUS=""
API_BODY=""
SERVICE_CLIENT_ID=""
SERVICE_AUDIENCE=""
SERVICE_SUBJECT=""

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

wait_for_ready() {
  local attempt

  for ((attempt = 1; attempt <= READY_ATTEMPTS; attempt++)); do
    if curl -fsS --max-time 15 -o /dev/null "$API_BASE/.well-known/openid-configuration" 2>/dev/null; then
      return 0
    fi

    sleep "$RETRY_DELAY"
  done

  fail "Zitadel did not become ready at $API_BASE"
}

docker_logs() {
  local output

  if ! output="$(docker compose logs --no-log-prefix zitadel)"; then
    fail "failed to read Zitadel logs with docker compose"
  fi

  printf '%s' "$output"
}

is_pat_candidate() {
  local LC_ALL=C
  local line="$1"

  (( ${#line} >= 64 )) && [[ "$line" =~ ^[A-Za-z0-9._-]+$ ]]
}

extract_pat() {
  local logs="$1" line

  while IFS= read -r line || [[ -n "$line" ]]; do
    line="$(trim "$line")"

    if is_pat_candidate "$line"; then
      printf '%s' "$line"
      return 0
    fi
  done <<< "$logs"
}

pat_is_valid() {
  local pat="$1" status

  if ! status="$(curl -sS --max-time 15 -o /dev/null -w '%{http_code}' -X POST \
    -H "Authorization: Bearer $pat" \
    -H 'Content-Type: application/json' \
    --data '{}' \
    "$API_BASE/management/v1/projects/_search" 2>/dev/null)"; then
    return 1
  fi

  [[ "$status" =~ ^2[0-9][0-9]$ ]]
}

secure_pat_file() {
  local path="$1"

  if ! chmod 600 "$path"; then
    fail "failed to access $path: could not set permissions"
  fi
}

load_pat() {
  local saved="" logs pat

  if [[ -r "$PAT_STATE_PATH" ]]; then
    saved="$(cat "$PAT_STATE_PATH" 2>/dev/null || true)"
    saved="$(trim "$saved")"

    if [[ -n "$saved" ]] && pat_is_valid "$saved"; then
      secure_pat_file "$PAT_STATE_PATH"
      printf '%s' "$saved"
      return 0
    fi
  fi

  logs="$(docker_logs)"
  pat="$(extract_pat "$logs")"

  if [[ -z "$pat" ]] || ! pat_is_valid "$pat"; then
    fail "could not find a valid first-instance PAT in Zitadel logs; run 'mise run auth:reset && mise run auth:up'"
  fi

  if ! mkdir -p "$(dirname "$PAT_STATE_PATH")"; then
    fail "failed to access $(dirname "$PAT_STATE_PATH"): could not create directory"
  fi

  if ! printf '%s\n' "$pat" > "$PAT_STATE_PATH"; then
    fail "failed to access $PAT_STATE_PATH: could not write PAT"
  fi

  secure_pat_file "$PAT_STATE_PATH"
  printf '%s' "$pat"
}

api_call() {
  local pat="$1" method="$2" path="$3" body="${4-}"
  local output
  local -a args=(-sS --max-time 15 -X "$method" -H "Authorization: Bearer $pat" -w $'\n%{http_code}')

  if [[ -n "$body" ]]; then
    args+=(-H 'Content-Type: application/json' --data "$body")
  fi

  if ! output="$(curl "${args[@]}" "$API_BASE$path")"; then
    fail "request to Zitadel failed for $path"
  fi

  API_STATUS="${output##*$'\n'}"
  API_BODY="${output%$'\n'*}"
}

api_request() {
  local pat="$1" method="$2" path="$3" body="${4-}"

  api_call "$pat" "$method" "$path" "$body"

  if [[ ! "$API_STATUS" =~ ^2[0-9][0-9]$ ]]; then
    fail "Zitadel returned $API_STATUS for $path: $API_BODY"
  fi

  if ! jq -e . >/dev/null 2>&1 <<< "$API_BODY"; then
    fail "Zitadel returned invalid JSON for $path: $API_BODY"
  fi

  printf '%s' "$API_BODY"
}

find_user() {
  local pat="$1" username="$2" body response id

  body="$(jq -n --arg username "$username" \
    '{queries:[{userNameQuery:{userName:$username,method:"TEXT_QUERY_METHOD_EQUALS"}}]}')"

  response="$(api_request "$pat" POST /management/v1/users/_search "$body")"

  if ! id="$(jq -r 'if (.result | type) == "array" then (.result[0].id // empty) else empty end' \
    <<< "$response")"; then
    fail "Zitadel returned an invalid user search response"
  fi

  printf '%s' "$id"
}

request_client_credentials_token() {
  local client_id="$1" client_secret="$2"
  local attempt output status body access_token last_error=""

  for ((attempt = 1; attempt <= TOKEN_ATTEMPTS; attempt++)); do
    if output="$(curl -sS --max-time 15 -u "$client_id:$client_secret" \
      --data-urlencode "grant_type=client_credentials" \
      --data-urlencode "scope=openid $AUDIENCE_SCOPE" \
      -w $'\n%{http_code}' \
      "$API_BASE/oauth/v2/token" 2>/dev/null)"; then
      status="${output##*$'\n'}"
      body="${output%$'\n'*}"

      if [[ "$status" =~ ^2[0-9][0-9]$ ]]; then
        if access_token="$(jq -r 'if (.access_token | type) == "string" then .access_token else empty end' \
          <<< "$body" 2>/dev/null)" && [[ -n "$access_token" ]]; then
          printf '%s' "$access_token"
          return 0
        fi

        fail "client-credentials access token is not a usable JWT: token response is missing access_token"
      fi

      last_error="HTTP $status: $body"
    else
      last_error="request failed"
    fi

    sleep "$RETRY_DELAY"
  done

  fail "could not obtain a client-credentials token for $SERVICE_USERNAME: $last_error"
}

parse_access_token_claims() {
  local token="$1" client_id="$2"
  local payload decoded subject audience remainder

  if [[ ! "$token" =~ ^[^.]*\.[^.]*\.[^.]*$ ]]; then
    fail "client-credentials access token is not a usable JWT: expected a three-part JWT"
  fi

  payload="${token#*.}"
  payload="${payload%%.*}"
  payload="${payload%%=*}"
  remainder=$(( ${#payload} % 4 ))

  case "$remainder" in
    0) ;;
    2) payload+="==" ;;
    3) payload+="=" ;;
    *) fail "client-credentials access token is not a usable JWT: invalid base64 payload" ;;
  esac

  if ! decoded="$(printf '%s' "$payload" | tr '_-' '/+' | base64 -d 2>/dev/null)"; then
    fail "client-credentials access token is not a usable JWT: invalid base64 payload"
  fi

  if ! jq -e . >/dev/null 2>&1 <<< "$decoded"; then
    fail "client-credentials access token is not a usable JWT: payload is not valid JSON"
  fi

  subject="$(jq -r 'if (.sub | type) == "string" then .sub else "" end' <<< "$decoded")"

  if [[ -z "$subject" ]]; then
    fail "client-credentials access token is not a usable JWT: missing sub claim"
  fi

  audience="$(jq -r --arg client_id "$client_id" '
    [ (.aud // empty)
      | if type == "string" then .
        elif type == "array" then .[]
        else empty end
      | select(type == "string" and length > 0 and . != $client_id)
    ] | first // empty
  ' <<< "$decoded")"

  if [[ -z "$audience" ]]; then
    fail "client-credentials access token is not a usable JWT: access token has no audience distinct from the client id"
  fi

  SERVICE_AUDIENCE="$audience"
  SERVICE_SUBJECT="$subject"
}

ensure_service_account() {
  local pat="$1" user_id path body created secret client_id client_secret token

  user_id="$(find_user "$pat" "$SERVICE_USERNAME")"

  if [[ -n "$user_id" ]]; then
    path="/management/v1/users/$user_id/machine"
    body="$(jq -n --arg name "$SERVICE_NAME" --arg description "$SERVICE_DESCRIPTION" \
      '{name:$name,description:$description,accessTokenType:"ACCESS_TOKEN_TYPE_JWT"}')"

    api_call "$pat" PUT "$path" "$body"

    if [[ "$API_STATUS" =~ ^2[0-9][0-9]$ ]]; then
      :
    elif [[ "$API_STATUS" == "400" && "$API_BODY" == *NotChanged* ]]; then
      :
    else
      fail "Zitadel returned $API_STATUS for $path: $API_BODY"
    fi
  else
    body="$(jq -n --arg userName "$SERVICE_USERNAME" --arg name "$SERVICE_NAME" \
      --arg description "$SERVICE_DESCRIPTION" \
      '{userName:$userName,name:$name,description:$description,accessTokenType:"ACCESS_TOKEN_TYPE_JWT"}')"

    created="$(api_request "$pat" POST /management/v1/users/machine "$body")"

    if ! user_id="$(jq -r 'if (.userId | type) == "string" then .userId else empty end' <<< "$created")"; then
      fail "Zitadel returned an invalid machine user response"
    fi

    if [[ -z "$user_id" ]]; then
      fail "Zitadel returned invalid JSON for /management/v1/users/machine: missing userId"
    fi
  fi

  path="/management/v1/users/$user_id/secret"
  secret="$(api_request "$pat" PUT "$path" '{}')"

  if ! client_id="$(jq -r 'if (.clientId | type) == "string" then .clientId else empty end' <<< "$secret")"; then
    fail "Zitadel returned an invalid machine secret response"
  fi

  if ! client_secret="$(jq -r 'if (.clientSecret | type) == "string" then .clientSecret else empty end' <<< "$secret")"; then
    fail "Zitadel returned an invalid machine secret response"
  fi

  if [[ -z "$client_id" || -z "$client_secret" ]]; then
    fail "Zitadel returned invalid JSON for $path: missing client credentials"
  fi

  token="$(request_client_credentials_token "$client_id" "$client_secret")"
  parse_access_token_claims "$token" "$client_id"
  SERVICE_CLIENT_ID="$client_id"
}

update_env_file() {
  local env_path="$1" example_path="$2" audience="$3" subject="$4"
  local source_path temp

  if [[ -d "$env_path" ]]; then
    fail "failed to access $env_path: Is a directory"
  fi

  if [[ -f "$env_path" ]]; then
    source_path="$env_path"
  elif [[ -f "$example_path" ]]; then
    source_path="$example_path"
  else
    fail "failed to access $example_path: No such file or directory"
  fi

  if ! temp="$(mktemp "${env_path}.tmp.XXXXXX")"; then
    fail "failed to access $env_path: could not create temporary file"
  fi

  if ! awk -v issuer="$ISSUER" \
    -v jwks="$JWKS_URL" \
    -v audience="$audience" \
    -v subject="$subject" '
    BEGIN {
      n = 4
      keys[1] = "CHERRY_AUTH_ISSUER"; updates[keys[1]] = issuer
      keys[2] = "CHERRY_AUTH_JWKS_URL"; updates[keys[2]] = jwks
      keys[3] = "CHERRY_AUTH_AUDIENCE"; updates[keys[3]] = audience
      keys[4] = "CHERRY_AUTH_ADMIN_SUBJECT"; updates[keys[4]] = subject
    }
    {
      line = $0
      trimmed = line
      sub(/^[ \t]+/, "", trimmed)

      if (substr(trimmed, 1, 1) != "#" && index(line, "=") > 0) {
        eq = index(line, "=")
        key = substr(line, 1, eq - 1)
        gsub(/^[ \t]+|[ \t]+$/, "", key)

        if (key in updates) {
          if (!(key in seen)) {
            print key "=" updates[key]
            seen[key] = 1
          }
          next
        }
      }

      print line
    }
    END {
      for (i = 1; i <= n; i++) {
        key = keys[i]
        if (!(key in seen)) {
          print key "=" updates[key]
        }
      }
    }
  ' "$source_path" > "$temp"; then
    rm -f "$temp"
    fail "failed to access $source_path: could not render updated environment"
  fi

  if ! cat "$temp" > "$env_path"; then
    rm -f "$temp"
    fail "failed to access $env_path: could not write updated environment"
  fi

  rm -f "$temp"
}

wait_for_ready
PAT="$(load_pat)"
ensure_service_account "$PAT"
ADMIN_SUBJECT="$(find_user "$PAT" "$ADMIN_USERNAME")"

if [[ -z "$ADMIN_SUBJECT" ]]; then
  fail "could not find the seeded Zitadel admin user \`$ADMIN_USERNAME\`; run 'mise run auth:reset && mise run auth:up'"
fi

update_env_file "$ENV_PATH" "$ENV_EXAMPLE_PATH" "$SERVICE_AUDIENCE" "$ADMIN_SUBJECT"

printf 'local Zitadel bootstrap complete: issuer=%s service_account=%s service_subject=%s admin_subject=%s client_id=%s audience=%s\n' \
  "$ISSUER" "$SERVICE_USERNAME" "$SERVICE_SUBJECT" "$ADMIN_SUBJECT" "$SERVICE_CLIENT_ID" "$SERVICE_AUDIENCE"
