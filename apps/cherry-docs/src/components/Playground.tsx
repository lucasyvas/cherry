/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Card, Input, Label, createCherryCatalog } from 'cherry-ui';
import type { CherryClientConfig, RenderedSurface } from 'cherry-sdk-react';
import { CherrySurface, createCherryClient } from 'cherry-sdk-react';

import { getAccessToken, startLogin, subscribeSession } from '../lib/auth';
import type { AuthSession } from '../lib/auth';

type Status = 'idle' | 'loading' | 'done' | 'error';
type Tab = 'preview' | 'surface';

const SAMPLES = [
  'show a grid of my expenses',
  'a card summarizing my expenses by category',
  'list my customers and their countries',
  'show orders with customer name and status',
] as const;

const CONFIG = {
  apiBase: import.meta.env.PUBLIC_CHERRY_API_BASE ?? '/api',
  organizationId: import.meta.env.PUBLIC_CHERRY_ORGANIZATION_ID ?? '00000000-0000-7000-8000-000000000002',
  appId: import.meta.env.PUBLIC_CHERRY_APP_ID ?? '00000000-0000-7000-8000-000000000004',
  database: import.meta.env.PUBLIC_CHERRY_DATABASE ?? 'demo',
};

/** The saved view to open, read from the `?view=` query parameter. */
function initialViewId(): string {
  if (typeof window === 'undefined') {
    return '';
  }

  return new URLSearchParams(window.location.search).get('view') ?? '';
}

export default function Playground() {
  // `undefined` means the browser session has not been read yet.
  const [session, setSession] = useState<AuthSession | null | undefined>(undefined);
  const [prompt, setPrompt] = useState('');
  const [viewId, setViewId] = useState(initialViewId);
  const [params, setParams] = useState<Record<string, string>>({});
  const [status, setStatus] = useState<Status>('idle');
  const [error, setError] = useState<string | null>(null);
  const [surface, setSurface] = useState<RenderedSurface | null>(null);
  const [tab, setTab] = useState<Tab>('preview');

  useEffect(() => {
    return subscribeSession((nextSession) => {
      setSession(nextSession);
    });
  }, []);

  const config: CherryClientConfig = useMemo(
    () => ({
      organizationId: CONFIG.organizationId,
      appId: CONFIG.appId,
      baseUrl: CONFIG.apiBase,
      accessToken: getAccessToken,
    }),
    [],
  );

  const client = useMemo(() => createCherryClient(config), [config]);

  const generate = useCallback(async () => {
    const id = viewId.trim();

    setStatus('loading');
    setError(null);
    setTab('preview');

    try {
      if (id === '') {
        // Ad-hoc generation: keep the created view id so a filter can reload it.
        setSurface(
          await client.loadLayout(prompt, {
            database: CONFIG.database,
            onViewCreated: setViewId,
          }),
        );
      } else {
        setSurface(await client.loadView(id));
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
  }, [client, prompt, viewId]);

  // A `?view=<id>` deep link opens that view as soon as the page loads.
  const autoOpened = useRef(false);

  useEffect(() => {
    if (
      autoOpened.current ||
      session === undefined ||
      session === null ||
      initialViewId() === ''
    ) {
      return;
    }

    autoOpened.current = true;
    void generate();
  }, [generate, session]);

  // The A2UI `filter` action asks the host to rebind the view's query params.
  const reload = useCallback(
    (next: Record<string, string>) => {
      const id = viewId.trim();

      if (id === '') {
        return;
      }

      const merged = { ...params, ...next };
      setParams(merged);
      setStatus('loading');
      setError(null);

      client
        .loadView(id, merged)
        .then((nextSurface) => {
          setSurface(nextSurface);
          setStatus('done');
        })
        .catch((err: unknown) => {
          setError(err instanceof Error ? err.message : String(err));
          setStatus('error');
        });
    },
    [client, viewId, params],
  );

  const raw = surface === null ? '' : JSON.stringify(surface, null, 2);
  const signedIn = session !== undefined && session !== null;
  const canSubmit =
    signedIn && status !== 'loading' && (prompt.trim() !== '' || viewId.trim() !== '');

  const login = useCallback(() => {
    setError(null);
    startLogin().catch((reason: unknown) => {
      setError(reason instanceof Error ? reason.message : String(reason));
    });
  }, []);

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
          {signedIn && error !== null && <p className="text-sm text-destructive">{error}</p>}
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
