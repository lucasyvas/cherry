/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * View-reload context: composite components (e.g. `filter`) use it to ask the
 * host to reload the current saved view with extra query parameters. The host
 * owns the client and the plan state; the registry only expresses the intent,
 * so no action DSL leaks into the SDUI envelope.
 */

import { createContext, useContext, type ReactNode } from 'react';

/** The host's view controls exposed to registered components. */
export interface ViewReload {
  /** The saved view currently rendered, or `null` for an ad-hoc layout. */
  viewId: string | null;
  /** Reload the view, binding `params` into its stored `{{name}}` tokens. */
  reload: (params: Record<string, string>) => void;
}

const ViewReloadContext = createContext<ViewReload>({
  viewId: null,
  reload: () => {},
});

/** Provide the current view's reload controls to a subtree. */
export function ViewReloadProvider({
  viewId,
  reload,
  children,
}: ViewReload & { children: ReactNode }) {
  return (
    <ViewReloadContext.Provider value={{ viewId, reload }}>
      {children}
    </ViewReloadContext.Provider>
  );
}

/** The view reload controls in scope. */
export function useViewReload(): ViewReload {
  return useContext(ViewReloadContext);
}
