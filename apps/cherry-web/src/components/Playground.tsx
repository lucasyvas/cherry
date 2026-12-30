/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { CherryClientConfig, RenderedSurface } from '@cherrytop.ai/sdk-react';
import { CherrySurface, createCherryClient } from '@cherrytop.ai/sdk-react';

import { apiBase } from '../lib/api-base';
import type { DemoInitializeInput } from '../lib/api-types';
import { errorMessage } from '../lib/browser-api';
import { getAccessToken, startLogin, subscribeSession } from '../lib/auth';
import type { AuthSession } from '../lib/auth';
import { useDemo } from '../lib/use-demo';
import { Button, Card, Input, Label, createCherryCatalog } from '../ui';
import DemoForm from './DemoForm';

type Status = 'idle' | 'loading' | 'done' | 'error';
type Tab = 'preview' | 'surface';

const SAMPLES = [
  'show a grid of my expenses',
  'a card summarizing my expenses by category',
  'list my customers and their countries',
  'show orders with customer name and status',
] as const;

const VIEW_PARAM = 'view';

interface UrlState {
  viewId: string;
  params: Record<string, string>;
}

/** Read the saved view id and filter params from the address bar. */
function readUrlState(): UrlState {
  if (typeof window === 'undefined') {
    return { viewId: '', params: {} };
  }

  const query = new URLSearchParams(window.location.search);
  const viewId = query.get(VIEW_PARAM) ?? '';
  const params: Record<string, string> = {};

  query.delete(VIEW_PARAM);

  for (const [key, value] of query) {
    params[key] = value;
  }

  return { viewId, params };
}

/** Keep the saved view id and non-empty filter params in the address bar. */
function writeUrlState(viewId: string, params: Record<string, string>): void {
  if (typeof window === 'undefined') {
    return;
  }

  const url = new URL(window.location.href);

  for (const key of [...url.searchParams.keys()]) {
    url.searchParams.delete(key);
  }

  url.searchParams.set(VIEW_PARAM, viewId);

  for (const [key, value] of Object.entries(params)) {
    if (value !== '') {
      url.searchParams.set(key, value);
    }
  }

  window.history.replaceState(null, '', url);
}

export default function Playground() {
  // `undefined` means the browser session has not been read yet.
  const [session, setSession] = useState<AuthSession | null | undefined>(undefined);
  const [prompt, setPrompt] = useState('');
  const [viewId, setViewId] = useState(() => readUrlState().viewId);
  const [params, setParams] = useState<Record<string, string>>(() => readUrlState().params);
  const [status, setStatus] = useState<Status>('idle');
  const [error, setError] = useState<string | null>(null);
  const [surface, setSurface] = useState<RenderedSurface | null>(null);
  const [tab, setTab] = useState<Tab>('preview');
  const [showDemoForm, setShowDemoForm] = useState(false);

  // The saved view to auto-open comes from the initial address bar state only.
  const initialViewId = useRef(viewId).current;
  const paramsRef = useRef(params);
  paramsRef.current = params;

  useEffect(() => {
    return subscribeSession((nextSession) => {
      setSession(nextSession);
    });
  }, []);

  const signedIn = session !== undefined && session !== null;
  const demoState = useDemo(signedIn);
  const demo = demoState.status?.status === 'ready' ? demoState.status.demo : null;

  const config: CherryClientConfig | null = useMemo(
    () =>
      demo === null
        ? null
        : {
            organizationId: demo.organization_id,
            appId: demo.app_id,
            baseUrl: apiBase(),
            accessToken: getAccessToken,
          },
    [demo],
  );

  const client = useMemo(() => (config === null ? null : createCherryClient(config)), [config]);

  const initialize = useCallback(
    async (input: DemoInitializeInput): Promise<void> => {
      await demoState.initialize(input);
      setShowDemoForm(false);
      setSurface(null);
      setStatus('idle');
      setError(null);
    },
    [demoState.initialize],
  );

  const generate = useCallback(async () => {
    if (client === null || demo === null) {
      return;
    }

    const id = viewId.trim();

    setStatus('loading');
    setError(null);
    setTab('preview');

    try {
      if (id === '') {
        // Ad-hoc generation starts with a fresh filter state and URL.
        paramsRef.current = {};

        setParams({});

        setSurface(
          await client.loadLayout(prompt, {
            database: demo.database,
            onViewCreated: (createdId) => {
              setViewId(createdId);
              writeUrlState(createdId, {});
            },
          }),
        );
      } else {
        // Deep links carry filter params in the URL; only apply them to the same
        // saved view so manually opening another view starts from defaults.
        const urlState = readUrlState();
        const activeParams = urlState.viewId === id ? urlState.params : {};

        setSurface(await client.loadView(id, activeParams));
        paramsRef.current = activeParams;
        setParams(activeParams);
        writeUrlState(id, activeParams);
      }

      setStatus('done');
    } catch (err) {
      setError(errorMessage(err));
      setStatus('error');
    }
  }, [client, demo, prompt, viewId]);

  // A `?view=<id>` deep link opens that view as soon as the page loads.
  const autoOpened = useRef(false);

  useEffect(() => {
    if (
      autoOpened.current ||
      demo === null ||
      demoState.status?.status !== 'ready' ||
      initialViewId === ''
    ) {
      return;
    }

    autoOpened.current = true;
    void generate();
  }, [demo, demoState.status, generate, initialViewId]);

  // The A2UI `filter` action asks the host to rebind the view's query params.
  const reload = useCallback(
    (next: Record<string, string>) => {
      const id = viewId.trim();

      if (id === '' || client === null) {
        return;
      }

      const merged = { ...paramsRef.current, ...next };

      paramsRef.current = merged;

      setParams(merged);
      writeUrlState(id, merged);
      setStatus('loading');
      setError(null);

      client
        .loadView(id, merged)
        .then((nextSurface) => {
          setSurface(nextSurface);
          setStatus('done');
        })
        .catch((err: unknown) => {
          setError(errorMessage(err));
          setStatus('error');
        });
    },
    [client, viewId],
  );

  const raw = surface === null ? '' : JSON.stringify(surface, null, 2);

  const canSubmit =
    demo !== null && status !== 'loading' && (prompt.trim() !== '' || viewId.trim() !== '');

  const login = useCallback(() => {
    setError(null);
    startLogin().catch((reason: unknown) => {
      setError(errorMessage(reason));
    });
  }, []);

  const demoMessage =
    demoState.status === undefined && demoState.loading
      ? 'Checking your playground demo…'
      : demoState.status?.status === 'mismatch'
        ? 'Your demo configuration is missing or out of date. Reinitialize it to continue.'
        : 'Initialize a playground demo to start generating views.';

  return (
    <div className="not-content mx-auto grid w-full max-w-7xl gap-4 px-4 py-6 lg:grid-cols-[minmax(0,22rem)_minmax(0,1fr)]">
      <aside className="flex min-w-0 flex-col gap-4">
        <Card className="gap-4 p-5">
          <div className="flex flex-col gap-1">
            <h2 className="text-lg font-semibold tracking-tight">Playground</h2>
            <p className="text-sm text-muted-foreground">
              Describe an interface and Cherry compiles it into a validated A2UI surface from
              your data.
            </p>
          </div>

          {demo === null ? (
            <div className="flex flex-col gap-3">
              {demoState.error !== null && (
                <p className="text-sm text-destructive">{demoState.error}</p>
              )}
              <p className="text-sm text-muted-foreground">{demoMessage}</p>
            </div>
          ) : (
            <>
              <div className="flex flex-col gap-2">
                <Label htmlFor="prompt">Prompt</Label>
                <textarea
                  id="prompt"
                  className="min-h-24 w-full resize-y rounded-md border border-input bg-transparent px-3 py-2 text-sm shadow-xs outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
                  value={prompt}
                  onChange={(event) => setPrompt(event.target.value)}
                  placeholder={`e.g. ${SAMPLES[0]}`}
                />
              </div>

              <div className="flex flex-wrap gap-1.5">
                {SAMPLES.map((sample) => (
                  <Button
                    key={sample}
                    type="button"
                    variant="outline"
                    size="sm"
                    className="h-auto rounded-full px-3 py-1 text-xs font-normal"
                    onClick={() => setPrompt(sample)}
                  >
                    {sample}
                  </Button>
                ))}
              </div>

              <div className="flex flex-col gap-2">
                <Label htmlFor="view">Saved view id (optional)</Label>
                <Input
                  id="view"
                  value={viewId}
                  onChange={(event) => setViewId(event.target.value)}
                  placeholder="open a saved view by id"
                />
              </div>

              <div className="flex items-center gap-2">
                <Button type="button" onClick={generate} disabled={!canSubmit}>
                  {viewId.trim() === '' ? 'Generate' : 'Open view'}
                </Button>
              </div>

              <p className="text-xs text-muted-foreground">
                status: <span className="font-mono">{status}</span>
              </p>
              {error !== null && <p className="text-sm text-destructive">{error}</p>}
              {!showDemoForm && (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="self-start"
                  disabled={status === 'loading'}
                  onClick={() => setShowDemoForm(true)}
                >
                  Reset playground
                </Button>
              )}
            </>
          )}

          <p className="text-xs text-muted-foreground">
            Need API credentials or another organization?{' '}
            <a className="underline" href="/account/">
              Open your account
            </a>
            .
          </p>
        </Card>
      </aside>

      <section className="flex min-w-0 flex-col gap-3">
        {session === undefined ? (
          <Card className="min-h-[32rem] p-4" />
        ) : session === null ? (
          <Card className="flex min-h-[32rem] flex-col items-center justify-center gap-3 p-6 text-center">
            <p className="text-sm text-muted-foreground">Sign in to generate views.</p>
            <Button type="button" onClick={login}>
              Log in / Create account
            </Button>
            {error !== null && <p className="text-sm text-destructive">{error}</p>}
          </Card>
        ) : demo !== null && showDemoForm ? (
          <Card className="flex min-h-[32rem] flex-col gap-4 p-6">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="self-start"
              onClick={() => setShowDemoForm(false)}
            >
              Cancel
            </Button>
            <DemoForm
              status={demoState.status}
              defaultOrganizationId={demo.organization_id}
              busy={demoState.loading}
              forceReplace
              onSubmit={initialize}
            />
          </Card>
        ) : demo === null ? (
          <Card className="flex min-h-[32rem] flex-col justify-center gap-4 p-6">
            {demoState.status === undefined && demoState.loading ? (
              <p className="text-sm text-muted-foreground">{demoMessage}</p>
            ) : (
              <>
                {demoState.error !== null && (
                  <p className="text-sm text-destructive">{demoState.error}</p>
                )}
                <DemoForm
                  status={demoState.status}
                  busy={demoState.loading}
                  onSubmit={initialize}
                />
              </>
            )}
          </Card>
        ) : (
          <>
            <div className="flex gap-1">
              {(['preview', 'surface'] as const).map((value) => (
                <Button
                  key={value}
                  type="button"
                  variant={tab === value ? 'secondary' : 'ghost'}
                  size="sm"
                  onClick={() => setTab(value)}
                >
                  {value === 'preview' ? 'Preview' : 'A2UI'}
                </Button>
              ))}
            </div>

            <Card className="relative min-h-[32rem] p-4">
              {status === 'loading' && (
                <div className="absolute inset-0 z-10 flex items-center justify-center rounded-xl bg-background/60 backdrop-blur-[1px]">
                  <span
                    role="status"
                    aria-label="Loading"
                    className="size-8 animate-spin rounded-full border-2 border-muted-foreground/30 border-t-foreground"
                  />
                </div>
              )}
              {tab === 'preview' ? (
                surface !== null ? (
                  <CherrySurface
                    layout={surface}
                    createCatalog={createCherryCatalog}
                    onReload={reload}
                  />
                ) : (
                  status === 'idle' && (
                    <p className="text-sm text-muted-foreground">
                      Generate a view to see its A2UI surface here.
                    </p>
                  )
                )
              ) : (
                <pre className="overflow-auto font-mono text-xs leading-relaxed">
                  {raw === '' ? '(nothing yet)' : raw}
                </pre>
              )}
            </Card>
          </>
        )}
      </section>
    </div>
  );
}
