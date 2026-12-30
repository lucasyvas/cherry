// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * Header auth control for the web app: login/logout plus copying the current
 * access token for API clients. It only reads the local session after
 * hydration; the Zitadel hosted login owns signup and login.
 */

import { useEffect, useRef, useState } from 'react';
import { Menu } from '@base-ui/react/menu';

import {
  getAccessToken,
  logout,
  resolveSessionUser,
  startLogin,
  subscribeSession,
} from '../lib/auth';

import type { AuthSession } from '../lib/auth';

interface State {
  loaded: boolean;
  session: AuthSession | null;
  error?: string;
}

type CopyStatus = 'idle' | 'copied' | 'error';

const buttonClass =
  'cursor-pointer rounded-full border border-[var(--sl-color-gray-5)] px-2.5 py-1 text-xs font-medium text-[var(--sl-color-gray-2)] transition-colors hover:text-[var(--sl-color-white)] disabled:cursor-default disabled:opacity-50';

const pillSegmentClass =
  'flex cursor-pointer items-center text-[var(--sl-color-gray-2)] no-underline transition-colors hover:bg-[color-mix(in_srgb,currentColor_10%,transparent)] hover:text-[var(--sl-color-white)] focus-visible:outline-none focus-visible:text-[var(--sl-color-white)]';

const menuItemClass =
  'flex cursor-pointer items-center rounded-md px-2.5 py-1.5 text-xs font-medium text-popover-foreground outline-none select-none data-[highlighted]:bg-muted data-[highlighted]:text-foreground';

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

  // Sessions created before the UserInfo fallback only store a subject; fill
  // the display name once so the generic "Account" label is not stuck forever.
  useEffect(() => {
    if (state.session === null || state.session.user.name !== undefined) {
      return;
    }

    void resolveSessionUser();
  }, [state.session?.accessToken, state.session?.user.name]);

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

  // `name` resolves token or UserInfo claims; email and "Account" cover
  // providers that do not expose a profile name.
  const accountLabel = state.session.user.name ?? state.session.user.email ?? 'Account';

  const onAccountPage =
    typeof window !== 'undefined' && window.location.pathname.startsWith('/account');

  return (
    <div className="inline-flex items-stretch overflow-hidden rounded-full border border-[var(--sl-color-gray-5)] text-xs font-medium text-[var(--sl-color-gray-2)]">
      <a
        href="/account/"
        title="Account"
        aria-current={onAccountPage ? 'page' : undefined}
        aria-label={`Account: ${accountLabel}`}
        className={`${pillSegmentClass} max-w-40 truncate px-2.5 py-1`}
      >
        {accountLabel}
      </a>
      <span aria-hidden="true" className="w-px shrink-0 bg-[var(--sl-color-gray-5)]" />
      <Menu.Root>
        <Menu.Trigger
          aria-label="Account menu"
          className={`${pillSegmentClass} px-1.5 py-1`}
        >
          <svg
            aria-hidden="true"
            viewBox="0 0 20 20"
            fill="none"
            className="size-3.5"
          >
            <path
              d="m5 7.5 5 5 5-5"
              stroke="currentColor"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        </Menu.Trigger>
        <Menu.Portal>
          <Menu.Positioner side="bottom" align="end" sideOffset={8} className="z-50">
            <Menu.Popup className="min-w-40 rounded-lg border border-border bg-popover p-1 text-popover-foreground shadow-lg outline-none">
              <Menu.Item
                closeOnClick={false}
                className={menuItemClass}
                onClick={() => {
                  void copyToken();
                }}
              >
                {copyLabels[copyStatus]}
              </Menu.Item>
              <Menu.Separator className="my-1 h-px bg-border" />
              <Menu.Item className={menuItemClass} onClick={logout}>
                Log out
              </Menu.Item>
            </Menu.Popup>
          </Menu.Positioner>
        </Menu.Portal>
      </Menu.Root>
    </div>
  );
}
