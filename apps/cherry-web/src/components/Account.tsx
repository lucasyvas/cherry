/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { useCallback, useEffect, useState } from 'react';

import type {
  AccessibleOrganization,
  AuthMe,
  CredentialResult,
  DemoInitializeInput,
  ScopeInfo,
} from '../lib/api-types';

import { startLogin, subscribeSession } from '../lib/auth';
import type { AuthSession } from '../lib/auth';

import {
  BrowserApiError,
  authMe,
  cherryJson,
  cherryList,
  errorMessage,
  webJson,
} from '../lib/browser-api';

import { useDemo } from '../lib/use-demo';
import { Button, Card, Input, Label } from '../ui';
import DemoForm from './DemoForm';

function administrableOrganizations(me: AuthMe | null): AccessibleOrganization[] {
  if (me === null) {
    return [];
  }

  return me.organizations.filter((organization) => me.admin || organization.org_admin);
}

export default function Account() {
  const [session, setSession] = useState<AuthSession | null | undefined>(undefined);
  const [me, setMe] = useState<AuthMe | null>(null);
  const [scopes, setScopes] = useState<ScopeInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [newOrgName, setNewOrgName] = useState('');
  const [creatingOrg, setCreatingOrg] = useState(false);
  const [orgError, setOrgError] = useState<string | null>(null);

  const [showDemoForm, setShowDemoForm] = useState(false);

  const [credentialOrgId, setCredentialOrgId] = useState('');
  const [credentialName, setCredentialName] = useState('');
  const [selectedScopes, setSelectedScopes] = useState<string[]>([]);
  const [credentialBusy, setCredentialBusy] = useState(false);
  const [credentialError, setCredentialError] = useState<string | null>(null);
  const [credentialResult, setCredentialResult] = useState<CredentialResult | null>(null);

  useEffect(() => subscribeSession(setSession), []);

  const signedIn = session !== undefined && session !== null;
  const demoState = useDemo(signedIn);

  const loadIdentity = useCallback(async () => {
    if (!signedIn) {
      setMe(null);
      setScopes([]);
      setCredentialOrgId('');
      setSelectedScopes([]);
      setCredentialResult(null);
      return;
    }

    setLoading(true);
    setLoadError(null);

    try {
      const [principal, availableScopes] = await Promise.all([
        authMe(),
        cherryJson<ScopeInfo[]>('/v1/auth/scopes'),
      ]);

      // `/v1/auth/me` does not synthesize an all-tenant list for global admins;
      // admins load organizations explicitly from the paginated admin API.
      const effectivePrincipal = principal.admin
        ? {
            ...principal,
            organizations: (
              await cherryList<{ id: string; name: string }>('/v1/organizations')
            ).map((organization) => ({
              organization_id: organization.id,
              name: organization.name,
              org_admin: true,
              scopes: [],
            })),
          }
        : principal;

      setMe(effectivePrincipal);
      setScopes(availableScopes);

      const adminOrgs = administrableOrganizations(effectivePrincipal);

      setCredentialOrgId((current) =>
        adminOrgs.some((organization) => organization.organization_id === current)
          ? current
          : (adminOrgs[0]?.organization_id ?? ''),
      );

      setSelectedScopes((current) =>
        current.filter((scope) => availableScopes.some((candidate) => candidate.name === scope)),
      );
    } catch (error) {
      if (!(error instanceof BrowserApiError && error.status === 401)) {
        setLoadError(errorMessage(error));
      }
    } finally {
      setLoading(false);
    }
  }, [signedIn]);

  useEffect(() => {
    void loadIdentity();
  }, [loadIdentity]);

  const createOrganization = useCallback(async () => {
    const name = newOrgName.trim();

    if (name === '') {
      return;
    }

    setCreatingOrg(true);
    setOrgError(null);

    try {
      await cherryJson<{ id: string }>('/v1/organizations', {
        method: 'POST',
        body: JSON.stringify({ name }),
      });

      setNewOrgName('');

      await Promise.all([loadIdentity(), demoState.refresh()]);
    } catch (error) {
      setOrgError(errorMessage(error));
    } finally {
      setCreatingOrg(false);
    }
  }, [demoState.refresh, loadIdentity, newOrgName]);

  const initializeDemo = useCallback(
    async (input: DemoInitializeInput): Promise<void> => {
      await demoState.initialize(input);
      setShowDemoForm(false);
    },
    [demoState.initialize],
  );

  const toggleScope = useCallback((name: string, checked: boolean) => {
    setSelectedScopes((current) => {
      const remaining = current.filter((scope) => scope !== name);
      return checked ? [...remaining, name] : remaining;
    });
  }, []);

  const createCredential = useCallback(async () => {
    setCredentialBusy(true);
    setCredentialError(null);
    setCredentialResult(null);

    try {
      const result = await webJson<CredentialResult>('/api/credentials', {
        method: 'POST',
        body: JSON.stringify({
          organization_id: credentialOrgId,
          name: credentialName.trim(),
          scopes: selectedScopes,
        }),
      });

      setCredentialResult(result);
      setCredentialName('');
      setSelectedScopes([]);
    } catch (error) {
      setCredentialError(errorMessage(error));
    } finally {
      setCredentialBusy(false);
    }
  }, [credentialName, credentialOrgId, selectedScopes]);

  const login = useCallback(() => {
    startLogin('/account/').catch((error: unknown) => {
      setLoadError(errorMessage(error));
    });
  }, []);

  const adminOrgs = administrableOrganizations(me);
  const demo = demoState.status?.status === 'ready' ? demoState.status.demo : null;

  const demoOrganizationId =
    demoState.status?.status === 'mismatch'
      ? demoState.status.organization_id
      : (demo?.organization_id ?? undefined);

  const credentialScopesSelected = new Set(selectedScopes);

  const canCreateCredential =
    !credentialBusy &&
    credentialOrgId !== '' &&
    credentialName.trim() !== '' &&
    selectedScopes.length > 0;

  if (session === undefined) {
    return (
      <div className="not-content mx-auto w-full max-w-5xl px-4 py-6">
        <Card className="min-h-48 p-6" />
      </div>
    );
  }

  if (session === null) {
    return (
      <div className="not-content mx-auto flex w-full max-w-5xl flex-col gap-4 px-4 py-6">
        <Card className="flex flex-col items-center gap-3 p-8 text-center">
          <h2 className="text-xl font-semibold tracking-tight">Your Cherry account</h2>
          <p className="max-w-xl text-sm text-muted-foreground">
            Sign in to manage organizations, initialize the playground demo, and create scoped
            API client credentials.
          </p>
          <Button type="button" onClick={login}>
            Log in / Create account
          </Button>
          {loadError !== null && <p className="text-sm text-destructive">{loadError}</p>}
        </Card>
      </div>
    );
  }

  return (
    <div className="not-content mx-auto flex w-full max-w-5xl flex-col gap-4 px-4 py-6">
      <Card className="flex flex-col gap-2 p-5">
        <h2 className="text-xl font-semibold tracking-tight">Your Cherry account</h2>
        {me !== null ? (
          <p className="text-sm text-muted-foreground">
            Signed in as <span className="font-mono">{me.subject}</span>. Principal{' '}
            <span className="font-mono">{me.principal_id}</span>.
          </p>
        ) : (
          <p className="text-sm text-muted-foreground">
            {loading ? 'Loading your account…' : 'Your account is signed in.'}
          </p>
        )}
        {loadError !== null && <p className="text-sm text-destructive">{loadError}</p>}
      </Card>

      <Card className="flex flex-col gap-4 p-5">
        <div className="flex flex-col gap-1">
          <h3 className="text-lg font-semibold tracking-tight">Organizations</h3>
          <p className="text-sm text-muted-foreground">
            Organizations you can administer. New organizations automatically make you their
            organization admin.
          </p>
        </div>

        {adminOrgs.length === 0 ? (
          <p className="text-sm text-muted-foreground">You do not administer any organizations yet.</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {adminOrgs.map((organization) => (
              <li
                key={organization.organization_id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-input px-3 py-2 text-sm"
              >
                <span>{organization.name}</span>
                <span className="font-mono text-xs text-muted-foreground">
                  {organization.organization_id}
                </span>
              </li>
            ))}
          </ul>
        )}

        <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
          <div className="flex flex-1 flex-col gap-2">
            <Label htmlFor="new-organization">New organization name</Label>
            <Input
              id="new-organization"
              value={newOrgName}
              onChange={(event) => setNewOrgName(event.target.value)}
              placeholder="Acme"
              disabled={creatingOrg || !me?.can_create_organization}
            />
          </div>
          <Button
            type="button"
            onClick={createOrganization}
            disabled={creatingOrg || newOrgName.trim() === '' || !me?.can_create_organization}
          >
            {creatingOrg ? 'Creating…' : 'Create organization'}
          </Button>
        </div>
        {me !== null && !me.admin && !me.can_create_organization && (
          <p className="text-xs text-muted-foreground">
            Your account cannot create organizations.
          </p>
        )}
        {orgError !== null && <p className="text-sm text-destructive">{orgError}</p>}
      </Card>

      <Card className="flex flex-col gap-4 p-5">
        <div className="flex flex-col gap-1">
          <h3 className="text-lg font-semibold tracking-tight">Playground demo</h3>
          <p className="text-sm text-muted-foreground">
            The demo uses your own OpenAI-compatible provider key and the shared demo dataset.
            The key is write-only.
          </p>
        </div>

        {demoState.error !== null && (
          <p className="text-sm text-destructive">{demoState.error}</p>
        )}

        {demo !== null && !showDemoForm ? (
          <div className="flex flex-col gap-3">
            <p className="text-sm text-muted-foreground">
              Demo ready in organization <span className="font-mono">{demo.organization_id}</span>{' '}
              (app <span className="font-mono">{demo.app_id}</span>, database{' '}
              <span className="font-mono">{demo.database}</span>).
            </p>
            <div className="flex flex-wrap gap-2">
              <Button type="button" onClick={() => window.location.assign('/playground/')}>
                Open playground
              </Button>
              <Button type="button" variant="outline" onClick={() => setShowDemoForm(true)}>
                Reset playground
              </Button>
            </div>
          </div>
        ) : demoState.status === undefined && demoState.loading ? (
          <p className="text-sm text-muted-foreground">Checking your demo…</p>
        ) : (
          <>
            {demo !== null && (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="self-start"
                onClick={() => setShowDemoForm(false)}
              >
                Cancel
              </Button>
            )}
            <DemoForm
              status={demoState.status}
              organizations={adminOrgs}
              defaultOrganizationId={demoOrganizationId}
              busy={demoState.loading}
              forceReplace={demo !== null}
              onSubmit={initializeDemo}
            />
          </>
        )}
      </Card>

      <Card className="flex flex-col gap-4 p-5">
        <div className="flex flex-col gap-1">
          <h3 className="text-lg font-semibold tracking-tight">API client credentials</h3>
          <p className="text-sm text-muted-foreground">
            Create a scoped OIDC machine-user credential for API access. The client secret is
            shown once and cannot be retrieved later.
          </p>
        </div>

        {credentialResult !== null ? (
          <div className="flex flex-col gap-3 rounded-md border border-input p-4">
            <p className="text-sm font-medium">
              Credential created. Copy the client secret now; it will not be shown again.
            </p>
            <div className="flex flex-col gap-2 text-sm">
              <div className="flex flex-col gap-1">
                <span className="text-muted-foreground">Client ID</span>
                <code className="break-all rounded bg-muted px-2 py-1">{credentialResult.client_id}</code>
              </div>
              <div className="flex flex-col gap-1">
                <span className="text-muted-foreground">Client secret</span>
                <code className="break-all rounded bg-muted px-2 py-1">
                  {credentialResult.client_secret}
                </code>
              </div>
              <p className="text-xs text-muted-foreground">
                Cherry client <span className="font-mono">{credentialResult.cherry_client.id}</span>{' '}
                bound to subject{' '}
                <span className="font-mono">{credentialResult.cherry_client.subject}</span>.
              </p>
            </div>
            <Button
              type="button"
              variant="outline"
              className="self-start"
              onClick={() => setCredentialResult(null)}
            >
              Create another credential
            </Button>
          </div>
        ) : (
          <>
            <div className="flex flex-col gap-2">
              <Label htmlFor="credential-organization">Organization</Label>
              <select
                id="credential-organization"
                className="h-9 w-full rounded-md border border-input bg-transparent px-3 text-sm"
                value={credentialOrgId}
                onChange={(event) => setCredentialOrgId(event.target.value)}
                disabled={credentialBusy || adminOrgs.length === 0}
              >
                {adminOrgs.length === 0 && <option value="">No administrable organizations</option>}
                {adminOrgs.map((organization) => (
                  <option
                    key={organization.organization_id}
                    value={organization.organization_id}
                  >
                    {organization.name}
                  </option>
                ))}
              </select>
            </div>

            <div className="flex flex-col gap-2">
              <Label htmlFor="credential-name">Client name</Label>
              <Input
                id="credential-name"
                value={credentialName}
                onChange={(event) => setCredentialName(event.target.value)}
                placeholder="Reporting integration"
                disabled={credentialBusy}
              />
            </div>

            <fieldset className="flex flex-col gap-2">
              <legend className="mb-1 text-sm font-medium">Scopes</legend>
              {scopes.map((scope) => (
                <label key={scope.name} className="flex items-start gap-2 text-sm">
                  <input
                    type="checkbox"
                    className="mt-1"
                    checked={credentialScopesSelected.has(scope.name)}
                    onChange={(event) => toggleScope(scope.name, event.target.checked)}
                    disabled={credentialBusy}
                  />
                  <span>
                    <span className="font-mono">{scope.name}</span>
                    <span className="block text-xs text-muted-foreground">{scope.description}</span>
                  </span>
                </label>
              ))}
            </fieldset>

            {credentialError !== null && (
              <p className="text-sm text-destructive">{credentialError}</p>
            )}

            <Button
              type="button"
              className="self-start"
              onClick={createCredential}
              disabled={!canCreateCredential}
            >
              {credentialBusy ? 'Creating…' : 'Create credential'}
            </Button>
          </>
        )}
      </Card>
    </div>
  );
}
