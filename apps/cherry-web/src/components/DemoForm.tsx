/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { useEffect, useState, type SyntheticEvent } from 'react';

import type {
  AccessibleOrganization,
  DemoInitializeInput,
  DemoStatus,
} from '../lib/api-types';

import {
  DEMO_APP_NAME,
  DEMO_CATALOGUE_NAME,
  DEMO_DATABASE_NAME,
} from '../lib/demo-config';

import { Button, Input, Label } from '../ui';

interface DemoFormProps {
  status: DemoStatus | undefined;
  organizations?: AccessibleOrganization[];
  defaultOrganizationId?: string;
  busy?: boolean;
  /** Require explicit confirmation to replace an already-configured demo. */
  forceReplace?: boolean;
  onSubmit: (input: DemoInitializeInput) => Promise<void>;
}

/** Provider configuration and confirmation controls for demo initialization. */
export default function DemoForm({
  status,
  organizations = [],
  defaultOrganizationId,
  busy = false,
  forceReplace = false,
  onSubmit,
}: DemoFormProps) {
  const mismatchOrganization =
    status?.status === 'mismatch' ? status.organization_id : undefined;

  const initialOrganization =
    mismatchOrganization ?? defaultOrganizationId ?? organizations[0]?.organization_id ?? '';

  const [organizationId, setOrganizationId] = useState(initialOrganization);
  const [baseUrl, setBaseUrl] = useState('');
  const [model, setModel] = useState('');
  const [apiKey, setApiKey] = useState('');
  const [confirmReplace, setConfirmReplace] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    setOrganizationId(initialOrganization);
  }, [initialOrganization]);

  const replacing = forceReplace || status?.status === 'mismatch';

  const canSubmit =
    !busy &&
    !submitting &&
    baseUrl.trim() !== '' &&
    model.trim() !== '' &&
    apiKey.trim() !== '' &&
    (!replacing || confirmReplace);

  async function submit(event: SyntheticEvent<HTMLFormElement>): Promise<void> {
    event.preventDefault();

    if (!canSubmit) {
      return;
    }

    setSubmitting(true);

    try {
      await onSubmit({
        provider: {
          base_url: baseUrl.trim(),
          model: model.trim(),
          api_key: apiKey,
        },
        ...(organizationId === '' ? {} : { organization_id: organizationId }),
        ...(replacing ? { confirm_replace: true } : {}),
      });

      setApiKey('');
      setConfirmReplace(false);
    } catch {
      // The parent surfaces the request error; keep the entered values.
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <form className="flex flex-col gap-4" onSubmit={submit}>
      <div className="flex flex-col gap-1">
        <h3 className="text-base font-semibold">
          {replacing ? 'Reset playground' : 'Initialize demo'}
        </h3>
        <p className="text-sm text-muted-foreground">
          {replacing
            ? `Resetting deletes the existing "${DEMO_APP_NAME}" app and its views, then recreates the demo catalogue, database binding, and model.`
            : `Creates the "${DEMO_APP_NAME}" app, the "${DEMO_CATALOGUE_NAME}" catalogue, the "${DEMO_DATABASE_NAME}" database binding, and a model bound to your provider.`}
        </p>
      </div>

      {mismatchOrganization === undefined && organizations.length > 1 && (
        <div className="flex flex-col gap-2">
          <Label htmlFor="demo-organization">Organization</Label>
          <select
            id="demo-organization"
            className="h-9 w-full rounded-md border border-input bg-transparent px-3 text-sm"
            value={organizationId}
            onChange={(event) => setOrganizationId(event.target.value)}
            disabled={busy || submitting}
          >
            {organizations.map((organization) => (
              <option key={organization.organization_id} value={organization.organization_id}>
                {organization.name}
              </option>
            ))}
          </select>
        </div>
      )}

      <div className="flex flex-col gap-2">
        <Label htmlFor="demo-base-url">Provider base URL</Label>
        <Input
          id="demo-base-url"
          type="url"
          placeholder="https://api.openai.com/v1"
          value={baseUrl}
          onChange={(event) => setBaseUrl(event.target.value)}
          required
          disabled={busy || submitting}
        />
      </div>

      <div className="flex flex-col gap-2">
        <Label htmlFor="demo-model">Model</Label>
        <Input
          id="demo-model"
          placeholder="gpt-4o-mini"
          value={model}
          onChange={(event) => setModel(event.target.value)}
          required
          disabled={busy || submitting}
        />
      </div>

      <div className="flex flex-col gap-2">
        <Label htmlFor="demo-api-key">Provider API key</Label>
        <Input
          id="demo-api-key"
          type="password"
          autoComplete="off"
          value={apiKey}
          onChange={(event) => setApiKey(event.target.value)}
          required
          disabled={busy || submitting}
        />
        <p className="text-xs text-muted-foreground">
          Stored encrypted by Cherry for this organization. It is never shown again or returned
          by this site.
        </p>
      </div>

      {replacing && (
        <label className="flex items-start gap-2 text-sm">
          <input
            type="checkbox"
            className="mt-1"
            checked={confirmReplace}
            onChange={(event) => setConfirmReplace(event.target.checked)}
            disabled={busy || submitting}
          />
          <span>
            I understand that resetting deletes the existing app named &quot;{DEMO_APP_NAME}&quot;
            and its views and replaces them.
          </span>
        </label>
      )}

      <div className="flex items-center gap-2">
        <Button type="submit" disabled={!canSubmit}>
          {submitting || busy ? 'Working…' : replacing ? 'Reset playground' : 'Initialize demo'}
        </Button>
      </div>
    </form>
  );
}
