// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * Header auth control for the docs site: login/logout plus copying the current
 * access token for API clients. It only reads the local session after
 * hydration; the Zitadel hosted login owns signup and login.
 */

import { useEffect, useRef, useState } from 'react';
import { getAccessToken, logout, startLogin, subscribeSession } from '../lib/auth';
import type { AuthSession } from '../lib/auth';

interface State {
  loaded: boolean;
  session: AuthSession | null;
  error?: string;
}

type CopyStatus = 'idle' | 'copied' | 'error';

const buttonClass =
  'cursor-pointer rounded-full border border-[var(--sl-color-gray-5)] px-2.5 py-1 text-xs font-medium text-[var(--sl-color-gray-2)] transition-colors hover:text-[var(--sl-color-white)] disabled:cursor-default disabled:opacity-50';

const copyLabels: Record<CopyStatus, string> = {
  idle: 'Copy token',
  copied: 'Copied',
  error: 'Copy failed',
};

export default function AuthControl() {
  const [state, setState] = useState<State>({ loaded: false, session: null });
  const [copyStatus, setCopyStatus] = useState<CopyStatus>('idle');
  const copyTimer = useRef<number | undefined>(undefined);

  useEffect(() => {
    return subscribeSession((session) => {
      setState((previous) => ({
        loaded: true,
        session,
        error: session === null ? previous.error : undefined,
      }));
    });
  }, []);

  useEffect(() => {
    return () => {
      window.clearTimeout(copyTimer.current);
    };
  }, []);

  async function copyToken(): Promise<void> {
    let token: string | null;

    try {
      token = await getAccessToken();
    } catch {
      token = null;
    }

    if (token === null) {
      setState({ loaded: true, session: null });
      return;
    }

    try {
      await navigator.clipboard.writeText(token);
      setCopyStatus('copied');
    } catch {
      setCopyStatus('error');
    }

    window.clearTimeout(copyTimer.current);
    copyTimer.current = window.setTimeout(() => setCopyStatus('idle'), 2000);
  }

  if (!state.loaded) {
    return null;
  }

  if (state.session === null) {
    return (
      <div className="flex items-center gap-2">
        {state.error !== undefined && (
          <span
            className="max-w-52 truncate text-xs text-[var(--sl-color-gray-3)]"
            title={state.error}
          >
            {state.error}
          </span>
        )}
        <button
          type="button"
          className={buttonClass}
          onClick={() => {
            setState({ loaded: true, session: null });
            startLogin().catch((reason: unknown) => {
              setState({
                loaded: true,
                session: null,
                error: reason instanceof Error ? reason.message : String(reason),
              });
            });
          }}
        >
          Log in / Create account
        </button>
      </div>
    );
  }

  return (
    <div className="flex items-center gap-2">
      <button
        type="button"
        className={buttonClass}
        onClick={() => {
          void copyToken();
        }}
      >
        {copyLabels[copyStatus]}
      </button>
      <button type="button" className={buttonClass} onClick={logout}>
        Log out
      </button>
    </div>
  );
}
