// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * Header login/logout control for the docs site. It only reads the local
 * session after hydration; the Zitadel hosted login owns signup and login.
 */

import { useEffect, useState } from 'react';
import { currentSession, logout, startLogin } from '../lib/auth';
import type { AuthSession } from '../lib/auth';

interface State {
  loaded: boolean;
  session: AuthSession | null;
  error?: string;
}

const buttonClass =
  'cursor-pointer rounded-full border border-[var(--sl-color-gray-5)] px-2.5 py-1 text-xs font-medium text-[var(--sl-color-gray-2)] transition-colors hover:text-[var(--sl-color-white)] disabled:cursor-default disabled:opacity-50';

export default function AuthControl() {
  const [state, setState] = useState<State>({ loaded: false, session: null });

  useEffect(() => {
    setState({ loaded: true, session: currentSession() });
  }, []);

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

  const label = state.session.user.email ?? state.session.user.name ?? 'Signed in';

  return (
    <div className="flex items-center gap-2">
      <span className="max-w-44 truncate text-xs text-[var(--sl-color-gray-2)]" title={label}>
        {label}
      </span>
      <button type="button" className={buttonClass} onClick={logout}>
        Log out
      </button>
    </div>
  );
}
