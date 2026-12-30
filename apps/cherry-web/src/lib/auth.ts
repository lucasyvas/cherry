// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * Browser-side OIDC Authorization Code + PKCE session for the web playground.
 *
 * Tokens and pending PKCE state live in `localStorage` so the callback works in
 * a new tab (such as an activation-email link) and sign-in is shared across
 * tabs. This is a public browser client with no backend secret. The Zitadel
 * hosted login page owns account creation, email verification, and sign-in.
 */

import type { AuthMe } from './api-types';
import { apiUrl } from './api-base';

const SESSION_KEY = 'cherry-web:auth:session';
const PENDING_PREFIX = 'cherry-web:auth:pending:';
const PENDING_MAX_AGE_MS = 60 * 60 * 1000;
const SESSION_EVENT = 'cherry-web:auth:session-change';
const REFRESH_LOCK = 'cherry-web:auth:refresh';
const SCOPES = 'openid profile email offline_access';
const EXPIRY_SKEW_MS = 30_000;

export interface AuthUser {
  subject?: string;
  email?: string;
  name?: string;
}

export interface AuthSession {
  accessToken: string;
  refreshToken?: string;
  idToken?: string;
  /** Unix epoch milliseconds when the access token expires. */
  expiresAt: number;
  user: AuthUser;
}

export interface AuthConfig {
  issuer: string;
  clientId: string;
  redirectUri: string;
  postLogoutRedirectUri: string;
}

interface PendingAuth {
  state: string;
  verifier: string;
  nonce: string;
  returnTo: string;
  createdAt: number;
}

interface TokenResponse {
  access_token?: string;
  refresh_token?: string;
  id_token?: string;
  expires_in?: number;
  error?: string;
  error_description?: string;
}

interface JwtClaims {
  sub?: string;
  email?: string;
  name?: string;
  preferred_username?: string;
  nickname?: string;
  given_name?: string;
  nonce?: string;
}

/** Pick the first non-empty standard OIDC claim for display. */
function firstClaim(...values: Array<string | undefined>): string | undefined {
  const value = values.find((claim) => typeof claim === 'string' && claim.trim() !== '');
  return value?.trim();
}

const userInfoEndpoints = new Map<string, Promise<string | null>>();

/** Discover a provider's standard OIDC UserInfo endpoint from its issuer. */
function userInfoEndpoint(config: AuthConfig): Promise<string | null> {
  let pending = userInfoEndpoints.get(config.issuer);

  if (pending === undefined) {
    pending = fetch(`${config.issuer}/.well-known/openid-configuration`, {
      headers: { accept: 'application/json' },
    })
      .then(async (response) => {
        if (!response.ok) {
          return null;
        }

        const metadata = (await response.json()) as { userinfo_endpoint?: unknown };

        return typeof metadata.userinfo_endpoint === 'string' &&
          metadata.userinfo_endpoint !== ''
          ? metadata.userinfo_endpoint
          : null;
      })
      .catch(() => null);

    userInfoEndpoints.set(config.issuer, pending);
  }

  return pending;
}

/** Fetch standard OIDC profile claims for a session when tokens omit them. */
async function fetchUserInfo(config: AuthConfig, accessToken: string): Promise<JwtClaims> {
  try {
    const endpoint = await userInfoEndpoint(config);

    if (endpoint === null) {
      return {};
    }

    const response = await fetch(endpoint, {
      headers: {
        authorization: `Bearer ${accessToken}`,
        accept: 'application/json',
      },
    });

    if (!response.ok) {
      return {};
    }

    const claims = (await response.json()) as JwtClaims;
    return typeof claims === 'object' && claims !== null ? claims : {};
  } catch {
    return {};
  }
}

function userFromClaims(claims: JwtClaims): AuthUser {
  return {
    subject: firstClaim(claims.sub),
    email: firstClaim(claims.email),
    name: firstClaim(
      claims.name,
      claims.preferred_username,
      claims.email,
      claims.nickname,
      claims.given_name,
    ),
  };
}

function mergeUser(user: AuthUser, profile: AuthUser): AuthUser {
  return {
    subject: user.subject ?? profile.subject,
    email: user.email ?? profile.email,
    name: user.name ?? profile.name,
  };
}

/** Fill missing display claims from OIDC UserInfo when the token lacks them. */
async function withUserInfo(session: AuthSession, config: AuthConfig): Promise<AuthSession> {
  if (session.user.name !== undefined) {
    return session;
  }

  const claims = await fetchUserInfo(config, session.accessToken);
  const subject = firstClaim(claims.sub);

  if (
    subject !== undefined &&
    session.user.subject !== undefined &&
    subject !== session.user.subject
  ) {
    return session;
  }

  return {
    ...session,
    user: mergeUser(session.user, userFromClaims(claims)),
  };
}

/** The current auth configuration; throws when the client was not registered. */
export function authConfig(): AuthConfig {
  const origin = typeof window === 'undefined' ? 'http://localhost:5173' : window.location.origin;
  const env = import.meta.env;
  const issuer = (env.PUBLIC_CHERRY_AUTH_ISSUER ?? 'http://localhost:8080').replace(/\/+$/, '');
  const clientId = env.PUBLIC_CHERRY_AUTH_CLIENT_ID ?? '';

  if (clientId === '') {
    throw new Error(
      'Sign-in is not configured: PUBLIC_CHERRY_AUTH_CLIENT_ID is missing. Run `mise run auth:up`.',
    );
  }

  return {
    issuer,
    clientId,
    redirectUri: env.PUBLIC_CHERRY_AUTH_REDIRECT_URI ?? `${origin}/auth/callback`,
    postLogoutRedirectUri: env.PUBLIC_CHERRY_AUTH_POST_LOGOUT_REDIRECT_URI ?? `${origin}/`,
  };
}

/** Encode bytes as unpadded base64url. */
function base64Url(bytes: Uint8Array): string {
  let binary = '';

  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }

  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

/** A cryptographically random base64url string. */
function randomString(bytes = 32): string {
  const values = new Uint8Array(bytes);
  crypto.getRandomValues(values);
  return base64Url(values);
}

async function pkceChallenge(verifier: string): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier));
  return base64Url(new Uint8Array(digest));
}

/** Decode a JWT payload for display only; the server verifies the token. */
function decodeJwt(token: string | undefined): JwtClaims {
  if (token === undefined) {
    return {};
  }

  const [, payload] = token.split('.');

  if (payload === undefined) {
    return {};
  }

  try {
    const normalized = payload.replace(/-/g, '+').replace(/_/g, '/');
    const padded = normalized.padEnd(normalized.length + ((4 - (normalized.length % 4)) % 4), '=');
    const binary = atob(padded);
    const bytes = Uint8Array.from(binary, (character) => character.charCodeAt(0));
    return JSON.parse(new TextDecoder().decode(bytes)) as JwtClaims;
  } catch {
    return {};
  }
}

function userFromTokens(accessToken: string, idToken: string | undefined): AuthUser {
  // Providers put profile claims in the ID token, the access token, or both;
  // merge them so display labels do not depend on one provider's layout.
  return userFromClaims({ ...decodeJwt(accessToken), ...decodeJwt(idToken) });
}

/** Keep only same-origin app paths as post-login destinations. */
export function safeReturnTo(value: string | null | undefined): string {
  if (
    typeof value === 'string' &&
    value.startsWith('/') &&
    !value.startsWith('//') &&
    !value.startsWith('/auth/callback') &&
    !value.includes('\\')
  ) {
    return value;
  }

  return '/playground/';
}

/** Read the active session, if any. Returns null outside the browser. */
export function currentSession(): AuthSession | null {
  if (typeof window === 'undefined') {
    return null;
  }

  try {
    const raw = window.localStorage.getItem(SESSION_KEY);

    if (raw === null) {
      return null;
    }

    const parsed = JSON.parse(raw) as Partial<AuthSession>;

    if (typeof parsed.accessToken !== 'string' || typeof parsed.expiresAt !== 'number') {
      return null;
    }

    return {
      accessToken: parsed.accessToken,
      refreshToken: typeof parsed.refreshToken === 'string' ? parsed.refreshToken : undefined,
      idToken: typeof parsed.idToken === 'string' ? parsed.idToken : undefined,
      expiresAt: parsed.expiresAt,
      user: parsed.user ?? {},
    };
  } catch {
    return null;
  }
}

type SessionListener = (session: AuthSession | null) => void;

const sessionListeners = new Set<SessionListener>();

let observingStorage = false;

function notifySessionListeners(): void {
  const session = currentSession();

  for (const listener of sessionListeners) {
    listener(session);
  }
}

function observeStorage(): void {
  if (observingStorage || typeof window === 'undefined') {
    return;
  }

  observingStorage = true;

  window.addEventListener('storage', (event) => {
    if (event.storageArea !== window.localStorage) {
      return;
    }

    if (event.key === null || event.key === SESSION_KEY) {
      notifySessionListeners();
    }
  });

  window.addEventListener(SESSION_EVENT, notifySessionListeners);
}

function emitSessionChange(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new Event(SESSION_EVENT));
  }
}

/**
 * Subscribe to local and cross-tab session changes. The listener is called
 * immediately with the current session.
 */
export function subscribeSession(listener: SessionListener): () => void {
  if (typeof window === 'undefined') {
    return () => {};
  }

  observeStorage();
  sessionListeners.add(listener);
  listener(currentSession());

  return () => {
    sessionListeners.delete(listener);
  };
}

function persistSession(session: AuthSession): void {
  window.localStorage.setItem(SESSION_KEY, JSON.stringify(session));
  emitSessionChange();
}

/**
 * Upgrade a stored session with OIDC UserInfo claims when its tokens only
 * carry a subject. Safe to call repeatedly; no-ops once a display name exists.
 */
export async function resolveSessionUser(): Promise<void> {
  if (typeof window === 'undefined') {
    return;
  }

  const session = currentSession();

  if (session === null || session.user.name !== undefined) {
    return;
  }

  let config: AuthConfig;

  try {
    config = authConfig();
  } catch {
    return;
  }

  const enriched = await withUserInfo(session, config);

  if (
    enriched.user.name === session.user.name &&
    enriched.user.email === session.user.email
  ) {
    return;
  }

  const latest = currentSession();

  // Do not overwrite a logout or refresh that happened while UserInfo loaded.
  if (latest === null || latest.accessToken !== session.accessToken) {
    return;
  }

  persistSession({
    ...latest,
    user: mergeUser(latest.user, enriched.user),
  });
}

/** Clear local tokens (does not end the Zitadel SSO session). */
export function clearSession(): void {
  if (typeof window === 'undefined') {
    return;
  }

  try {
    window.localStorage.removeItem(SESSION_KEY);
  } catch {
    // Storage unavailable; still notify listeners in this tab.
  }

  emitSessionChange();
}

function pendingKey(state: string): string {
  return `${PENDING_PREFIX}${state}`;
}

function removePending(state: string): void {
  if (typeof window === 'undefined') {
    return;
  }

  try {
    window.localStorage.removeItem(pendingKey(state));
  } catch {
    // Storage unavailable; there is nothing to clean up.
  }
}

/** Drop expired or malformed pending PKCE records from earlier login attempts. */
function prunePending(): void {
  if (typeof window === 'undefined') {
    return;
  }

  const stale: string[] = [];
  const now = Date.now();

  try {
    for (let index = 0; index < window.localStorage.length; index += 1) {
      const key = window.localStorage.key(index);

      if (key === null || !key.startsWith(PENDING_PREFIX)) {
        continue;
      }

      const raw = window.localStorage.getItem(key);
      let fresh = false;

      try {
        const parsed = JSON.parse(raw ?? '') as Partial<PendingAuth>;

        fresh =
          typeof parsed.state === 'string' &&
          typeof parsed.createdAt === 'number' &&
          now - parsed.createdAt <= PENDING_MAX_AGE_MS &&
          pendingKey(parsed.state) === key;
      } catch {
        fresh = false;
      }

      if (!fresh) {
        stale.push(key);
      }
    }

    for (const key of stale) {
      window.localStorage.removeItem(key);
    }
  } catch {
    // Storage unavailable; login will report the real failure.
  }
}

/** Read and remove the pending PKCE record for exactly this callback state. */
function takePending(state: string): PendingAuth {
  if (typeof window === 'undefined') {
    throw new Error('No pending sign-in was found. Try signing in again.');
  }

  let raw: string | null;
  const key = pendingKey(state);

  try {
    raw = window.localStorage.getItem(key);
    window.localStorage.removeItem(key);
  } catch {
    throw new Error('The pending sign-in state was unreadable. Try signing in again.');
  }

  if (raw === null) {
    throw new Error('No pending sign-in was found. Try signing in again.');
  }

  let parsed: Partial<PendingAuth>;

  try {
    parsed = JSON.parse(raw) as Partial<PendingAuth>;
  } catch {
    throw new Error('The pending sign-in state was unreadable. Try signing in again.');
  }

  if (
    typeof parsed.state !== 'string' ||
    parsed.state !== state ||
    typeof parsed.verifier !== 'string' ||
    typeof parsed.nonce !== 'string' ||
    typeof parsed.returnTo !== 'string' ||
    typeof parsed.createdAt !== 'number'
  ) {
    throw new Error('The pending sign-in state was unreadable. Try signing in again.');
  }

  if (Date.now() - parsed.createdAt > PENDING_MAX_AGE_MS) {
    throw new Error('The pending sign-in expired. Try signing in again.');
  }

  return parsed as PendingAuth;
}

function sessionFromTokenResponse(
  payload: TokenResponse,
  previous?: AuthSession,
): AuthSession | null {
  if (typeof payload.access_token !== 'string' || payload.access_token === '') {
    return null;
  }

  const accessToken = payload.access_token;
  const idToken = payload.id_token ?? previous?.idToken;
  const refreshToken = payload.refresh_token ?? previous?.refreshToken;
  const expiresIn = typeof payload.expires_in === 'number' ? payload.expires_in : 3600;

  return {
    accessToken,
    refreshToken,
    idToken,
    expiresAt: Date.now() + expiresIn * 1000,
    user: previous === undefined
      ? userFromTokens(accessToken, idToken)
      : mergeUser(userFromTokens(accessToken, idToken), previous.user),
  };
}

async function tokenRequest(config: AuthConfig, body: URLSearchParams): Promise<TokenResponse> {
  const response = await fetch(`${config.issuer}/oauth/v2/token`, {
    method: 'POST',
    headers: { 'content-type': 'application/x-www-form-urlencoded' },
    body,
  });
  const text = await response.text();
  let payload: TokenResponse = {};

  try {
    payload = JSON.parse(text) as TokenResponse;
  } catch {
    // Preserve the HTTP status error below if this was not JSON.
  }

  if (!response.ok) {
    const detail = payload.error_description ?? payload.error ?? text;
    throw new Error(`Token endpoint returned ${response.status}: ${detail}`);
  }

  return payload;
}

/** Begin a PKCE login/registration redirect to Zitadel's hosted UI. */
export async function startLogin(returnTo?: string): Promise<void> {
  const config = authConfig();
  const state = randomString();
  const verifier = randomString(48);
  const nonce = randomString();

  const destination = safeReturnTo(
    returnTo ?? `${window.location.pathname}${window.location.search}`,
  );

  prunePending();

  const pending: PendingAuth = {
    state,
    verifier,
    nonce,
    returnTo: destination,
    createdAt: Date.now(),
  };

  window.localStorage.setItem(pendingKey(state), JSON.stringify(pending));

  const authorize = new URL(`${config.issuer}/oauth/v2/authorize`);

  authorize.search = new URLSearchParams({
    client_id: config.clientId,
    redirect_uri: config.redirectUri,
    response_type: 'code',
    scope: SCOPES,
    code_challenge: await pkceChallenge(verifier),
    code_challenge_method: 'S256',
    state,
    nonce,
  }).toString();

  window.location.assign(authorize.toString());
}

/** Complete the authorization-code exchange on the callback page. */
export async function handleCallback(
  search: string,
): Promise<{ session: AuthSession; returnTo: string }> {
  const params = new URLSearchParams(search);
  const error = params.get('error');
  const state = params.get('state');

  if (error !== null) {
    if (state !== null) {
      removePending(state);
    }

    throw new Error(
      `Sign-in did not complete: ${params.get('error_description') ?? error}`,
    );
  }

  const code = params.get('code');

  if (code === null || state === null) {
    throw new Error('The sign-in callback is missing its authorization code or state.');
  }

  const pending = takePending(state);
  const config = authConfig();

  const payload = await tokenRequest(
    config,
    new URLSearchParams({
      grant_type: 'authorization_code',
      code,
      redirect_uri: config.redirectUri,
      client_id: config.clientId,
      code_verifier: pending.verifier,
    }),
  );

  if (payload.id_token !== undefined) {
    const nonce = decodeJwt(payload.id_token).nonce;

    if (nonce !== undefined && nonce !== pending.nonce) {
      throw new Error('The sign-in nonce did not match. Try signing in again.');
    }
  }

  const session = sessionFromTokenResponse(payload);

  if (session === null) {
    throw new Error('The token response did not include an access token.');
  }

  const enriched = await withUserInfo(session, config);

  persistSession(enriched);

  return { session: enriched, returnTo: safeReturnTo(pending.returnTo) };
}

/** Refresh an expiring access token when a refresh token is available. */
async function refresh(session: AuthSession, config: AuthConfig): Promise<AuthSession | null> {
  if (session.refreshToken === undefined) {
    return null;
  }

  try {
    const payload = await tokenRequest(
      config,
      new URLSearchParams({
        grant_type: 'refresh_token',
        refresh_token: session.refreshToken,
        client_id: config.clientId,
        scope: SCOPES,
      }),
    );

    const next = sessionFromTokenResponse(payload, session);

    if (next === null) {
      return null;
    }

    persistSession(next);
    return next;
  } catch {
    return null;
  }
}

async function withRefreshLock<T>(task: () => Promise<T>): Promise<T> {
  if (typeof navigator === 'undefined' || navigator.locks === undefined) {
    return task();
  }

  return navigator.locks.request(REFRESH_LOCK, task);
}

/**
 * Return a valid access token, refreshing it when needed. Refreshes are
 * serialized across tabs because refresh tokens are single-use/rotated.
 * Returns null when there is no session or refreshing fails; the UI can then
 * prompt for login.
 */
export async function getAccessToken(): Promise<string | null> {
  const session = currentSession();

  if (session === null) {
    return null;
  }

  if (Date.now() < session.expiresAt - EXPIRY_SKEW_MS) {
    return session.accessToken;
  }

  let config: AuthConfig;

  try {
    config = authConfig();
  } catch {
    clearSession();
    return null;
  }

  return withRefreshLock(async () => {
    const latest = currentSession();

    if (latest === null) {
      return null;
    }

    if (Date.now() < latest.expiresAt - EXPIRY_SKEW_MS) {
      return latest.accessToken;
    }

    const refreshed = await refresh(latest, config);

    if (refreshed !== null) {
      return refreshed.accessToken;
    }

    const current = currentSession();

    if (current === null) {
      return null;
    }

    // Another tab may have rotated the token while this tab was refreshing.
    if (current.accessToken !== latest.accessToken) {
      return Date.now() < current.expiresAt - EXPIRY_SKEW_MS ? current.accessToken : null;
    }

    clearSession();

    return null;
  });
}

/** Ask the generic server to resolve this token's principal.
 *
 * `/v1/auth/me` is read-only: it returns capabilities and accessible
 * organizations without provisioning policies or other side effects.
 */
export async function verifyPrincipal(accessToken: string): Promise<AuthMe> {
  const response = await fetch(apiUrl('/v1/auth/me'), {
    headers: {
      authorization: `Bearer ${accessToken}`,
      accept: 'application/json',
    },
  });

  if (!response.ok) {
    throw new Error(
      response.status === 401
        ? 'The server rejected the access token. Check the OIDC audience configuration.'
        : `The server returned ${response.status} while resolving the authenticated principal.`,
    );
  }

  const body = (await response.json()) as { data?: AuthMe };

  if (body.data === undefined) {
    throw new Error('The server returned an unexpected principal response.');
  }

  return body.data;
}

/** Clear local tokens and end the Zitadel session. */
export function logout(): void {
  if (typeof window === 'undefined') {
    return;
  }

  const session = currentSession();

  clearSession();

  try {
    const config = authConfig();
    const end = new URL(`${config.issuer}/oidc/v1/end_session`);

    if (session?.idToken !== undefined) {
      end.searchParams.set('id_token_hint', session.idToken);
    }

    end.searchParams.set('client_id', config.clientId);
    end.searchParams.set('post_logout_redirect_uri', config.postLogoutRedirectUri);
    window.location.assign(end.toString());
  } catch {
    window.location.assign('/');
  }
}
