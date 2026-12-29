/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

import { useCallback, useEffect, useState } from 'react';
import type { DemoConfig, DemoInitializeInput, DemoStatus } from './api-types';
import { BrowserApiError, errorMessage, webJson } from './browser-api';

export interface DemoController {
  status: DemoStatus | undefined;
  loading: boolean;
  error: string | null;
  refresh: () => Promise<void>;
  initialize: (input: DemoInitializeInput) => Promise<DemoConfig>;
}

/** Load and mutate the signed-in user's playground demo through `/api/demo`. */
export function useDemo(signedIn: boolean): DemoController {
  const [status, setStatus] = useState<DemoStatus | undefined>(undefined);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    if (!signedIn) {
      setStatus(undefined);
      setError(null);
      return;
    }

    setLoading(true);
    setError(null);

    try {
      setStatus(await webJson<DemoStatus>('/api/demo'));
    } catch (caught) {
      if (!(caught instanceof BrowserApiError && caught.status === 401)) {
        setError(errorMessage(caught));
      }
    } finally {
      setLoading(false);
    }
  }, [signedIn]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const initialize = useCallback(async (input: DemoInitializeInput): Promise<DemoConfig> => {
    setLoading(true);
    setError(null);

    try {
      const demo = await webJson<DemoConfig>('/api/demo', {
        method: 'POST',
        body: JSON.stringify(input),
      });

      setStatus({ status: 'ready', demo });

      return demo;
    } catch (caught) {
      setError(errorMessage(caught));
      throw caught;
    } finally {
      setLoading(false);
    }
  }, []);

  return { status, loading, error, refresh, initialize };
}
