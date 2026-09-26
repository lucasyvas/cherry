/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { useCallback, useState } from 'react';
import { ViewReloadProvider, registry } from 'cherry-ui';
import type { CherryClient, CherryClientConfig, PlanNode } from 'cherry-sdk-react';
import { SduiProvider, SduiView, createCherryClient } from 'cherry-sdk-react';

type Status = 'idle' | 'loading' | 'done' | 'error';

const SAMPLES = [
  'show a grid of my expenses',
  'a card summarizing my expenses by category',
  'list my customers and their countries',
  'show orders with customer name and status',
] as const;

const ENV_ORGANIZATION_ID = 'VITE_CHERRY_ORGANIZATION_ID';
const ENV_APP_ID = 'VITE_CHERRY_APP_ID';
const ENV_DATABASE = 'VITE_CHERRY_DATABASE';

/** Read the playground's target org/app/database from Vite env, if all set. */
function readConfig(): CherryClientConfig | null {
  const organizationId = import.meta.env[ENV_ORGANIZATION_ID];
  const appId = import.meta.env[ENV_APP_ID];
  const database = import.meta.env[ENV_DATABASE];

  if (!organizationId || !appId || !database) {
    return null;
  }

  return { organizationId, appId, database };
}

const config = readConfig();
const client: CherryClient | null = config === null ? null : createCherryClient(config);

/** The saved view to open, read from the `?view=` query parameter. */
function initialViewId(): string {
  return new URLSearchParams(window.location.search).get('view') ?? '';
}

export default function App() {
  const [prompt, setPrompt] = useState('');
  const [viewId, setViewId] = useState(initialViewId);
  const [params, setParams] = useState<Record<string, string>>({});
  const [status, setStatus] = useState<Status>('idle');
  const [error, setError] = useState<string | null>(null);
  const [plan, setPlan] = useState<PlanNode | null>(null);

  const generate = useCallback(async () => {
    if (client === null) {
      return;
    }

    const id = viewId.trim();

    setStatus('loading');
    setError(null);

    try {
      if (id === '') {
        // Ad-hoc generation: keep the created view id so a filter can reload it.
        setPlan(await client.loadLayout(prompt, { onViewCreated: setViewId }));
      } else {
        setPlan(await client.loadView(id));
        setParams({});

        const url = new URL(window.location.href);
        url.searchParams.set('view', id);
        window.history.replaceState(null, '', url);
      }

      setStatus('done');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setStatus('error');
    }
  }, [prompt, viewId]);

  // A composite (the `filter`) asks the host to rebind the view's query params.
  const reload = useCallback(
    (next: Record<string, string>) => {
      const id = viewId.trim();

      if (client === null || id === '') {
        return;
      }

      const merged = { ...params, ...next };
      setParams(merged);
      setStatus('loading');
      setError(null);

      client
        .loadView(id, merged)
        .then((nextPlan) => {
          setPlan(nextPlan);
          setStatus('done');
        })
        .catch((err: unknown) => {
          setError(err instanceof Error ? err.message : String(err));
          setStatus('error');
        });
    },
    [viewId, params],
  );

  if (client === null) {
    return (
      <div className="app">
        <aside className="pane left">
          <header>
            <h1>Cherry</h1>
            <p className="tagline">Intent-to-SDUI playground</p>
          </header>
          <p className="error">
            Set <code>{ENV_ORGANIZATION_ID}</code>, <code>{ENV_APP_ID}</code>, and{' '}
            <code>{ENV_DATABASE}</code> to run the playground.
          </p>
        </aside>
      </div>
    );
  }

  const raw = plan === null ? '' : JSON.stringify(plan, null, 2);

  return (
    <div className="app">
      <aside className="pane left">
        <header>
          <h1>Cherry</h1>
          <p className="tagline">Intent-to-SDUI playground</p>
        </header>

        <label className="field">
          <span>Prompt</span>
          <textarea
            value={prompt}
            onChange={(event) => setPrompt(event.target.value)}
            placeholder={`e.g. ${SAMPLES[0]}`}
            rows={5}
          />
        </label>

        <label className="field">
          <span>View id (optional)</span>
          <input
            value={viewId}
            onChange={(event) => setViewId(event.target.value)}
            placeholder="open a saved view by id"
          />
        </label>

        <div className="actions">
          <button
            type="button"
            onClick={generate}
            disabled={status === 'loading' || (prompt.trim() === '' && viewId.trim() === '')}
            className="primary"
          >
            {viewId.trim() === '' ? 'Generate' : 'Open view'}
          </button>
        </div>

        <div className="chips">
          {SAMPLES.map((sample) => (
            <button type="button" key={sample} className="chip" onClick={() => setPrompt(sample)}>
              {sample}
            </button>
          ))}
        </div>

        <p className="status">status: {status}</p>
        {error !== null && <p className="error">{error}</p>}
      </aside>

      <main className="pane right">
        <section className="preview">
          {plan !== null ? (
            <SduiProvider components={registry}>
              <ViewReloadProvider
                viewId={viewId.trim() === '' ? null : viewId.trim()}
                reload={reload}
              >
                <SduiView node={plan} />
              </ViewReloadProvider>
            </SduiProvider>
          ) : (
            <p className="empty">
              {status === 'idle' ? 'Generate a layout to see it here.' : 'Working…'}
            </p>
          )}
        </section>

        <section className="json">
          <pre className="raw">{raw === '' ? '(nothing yet)' : raw}</pre>
        </section>
      </main>
    </div>
  );
}
