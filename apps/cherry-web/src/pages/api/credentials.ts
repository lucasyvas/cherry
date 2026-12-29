/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import type { APIRoute } from 'astro';

import type {
  AuthMe,
  CherryClient,
  CredentialInput,
  CredentialResult,
  ScopeInfo,
} from '../../lib/api-types';

import { CherryApiError, bearerToken, cherryData } from '../../lib/cherry-server';
import { errorResponse, json, readJsonObject } from '../../lib/http';

import {
  ZitadelError,
  createMachineUser,
  issueMachineSecret,
} from '../../lib/zitadel-provisioning';

export const prerender = false;

function validateInput(input: unknown): string | null {
  if (typeof input !== 'object' || input === null || Array.isArray(input)) {
    return 'The request body must be a JSON object.';
  }

  const candidate = input as Partial<CredentialInput>;

  if (typeof candidate.organization_id !== 'string' || candidate.organization_id === '') {
    return 'An organization is required.';
  }

  if (typeof candidate.name !== 'string' || candidate.name.trim() === '') {
    return 'A client name is required.';
  }

  if (!Array.isArray(candidate.scopes) || candidate.scopes.length === 0) {
    return 'Select at least one scope.';
  }

  if (candidate.scopes.some((scope) => typeof scope !== 'string' || scope === '')) {
    return 'Scopes must be non-empty strings.';
  }

  if (new Set(candidate.scopes).size !== candidate.scopes.length) {
    return 'Scopes must not contain duplicates.';
  }

  return null;
}

/**
 * Provision an OIDC machine-user credential: preflight access and scopes,
 * create the provider user without a secret, create Cherry's client, then
 * issue the provider secret. There is no compensation on partial failure.
 */
export const POST: APIRoute = async ({ request }) => {
  const token = bearerToken(request);

  if (token === null) {
    return errorResponse(401, 'A bearer token is required.');
  }

  const body = await readJsonObject(request);

  if (body === null) {
    return errorResponse(400, 'The request body must be a JSON object.');
  }

  const invalid = validateInput(body);

  if (invalid !== null) {
    return errorResponse(400, invalid);
  }

  const input = body as unknown as CredentialInput;

  try {
    const me = await cherryData<AuthMe>(token, '/v1/auth/me');

    if (!me.admin) {
      const organization = me.organizations.find(
        (candidate) => candidate.organization_id === input.organization_id,
      );

      if (organization === undefined || !organization.org_admin) {
        return errorResponse(403, 'You do not administer the requested organization.');
      }
    }

    const available = await cherryData<ScopeInfo[]>(token, '/v1/auth/scopes');
    const allowed = new Set(available.map((scope) => scope.name));
    const requested = new Set(input.scopes);

    if ([...requested].some((scope) => !allowed.has(scope))) {
      return errorResponse(400, 'One or more requested scopes are not available for clients.');
    }

    const subject = await createMachineUser(input.name.trim());

    const client = await cherryData<CherryClient>(token, '/v1/auth/clients', {
      method: 'POST',
      orgId: input.organization_id,
      body: {
        name: input.name.trim(),
        subject,
        scopes: input.scopes,
      },
    });

    const secret = await issueMachineSecret(subject);

    const result: CredentialResult = {
      client_id: secret.clientId,
      client_secret: secret.clientSecret,
      cherry_client: client,
    };

    return json({ data: result }, 201);
  } catch (error) {
    if (error instanceof ZitadelError) {
      return errorResponse(
        error.status === 401 || error.status === 403 ? 503 : error.status,
        error.message,
      );
    }

    if (error instanceof CherryApiError) {
      return errorResponse(error.status, error.message);
    }

    return errorResponse(500, 'Credential provisioning failed.');
  }
};
