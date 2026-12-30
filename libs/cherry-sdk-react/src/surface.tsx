/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */

/**
 * The Cherry host for the official A2UI React renderer. It wraps one rendered
 * surface in a v1.0 `createSurface` message, owns the `MessageProcessor`, and
 * bridges Cherry's `cherry.reloadView` filter action to the host's reload
 * callback. All rendering, binding, and surface state are handled by A2UI.
 */

import { useMemo, useRef } from 'react';
import { A2uiSurface, type ReactCatalogComponent } from '@a2ui/react';

import {
  MessageProcessor,
  type ActionPayload,
  type Catalog,
} from '@a2ui/web_core';

import type { RenderedSurface } from '@cherrytop.ai/sdk-js';

/** Builds the renderer catalog for a surface's pinned catalog id. */
export type CherryCatalogFactory = (
  catalogId: string,
) => Catalog<ReactCatalogComponent>;

/** Props for [`CherrySurface`]. */
export interface CherrySurfaceProps {
  /** The materialized surface returned by the Cherry client. */
  layout: RenderedSurface;
  /** Builds the React catalog matching the surface's pinned id. */
  createCatalog: CherryCatalogFactory;
  /** Reload the saved view with the filter's query parameter values. */
  onReload?: (params: Record<string, string>) => void;
  /** Called when A2UI reports a validation or processing error. */
  onError?: (message: string) => void;
  /** Surface id used in the A2UI message; defaults to `cherry-surface`. */
  surfaceId?: string;
}

const DEFAULT_SURFACE_ID = 'cherry-surface';
const RELOAD_ACTION = 'cherry.reloadView';

/**
 * Render one Cherry A2UI surface through the official `@a2ui/react` renderer.
 * A fresh `MessageProcessor` is built for each materialized layout, and the
 * complete snapshot is sent as one inline `createSurface` message.
 */
export function CherrySurface({
  layout,
  createCatalog,
  onReload,
  onError,
  surfaceId = DEFAULT_SURFACE_ID,
}: CherrySurfaceProps) {
  // Keep callbacks fresh without recreating the processor (which would reset
  // the A2UI data model) on every parent render.
  const onReloadRef = useRef(onReload);
  const onErrorRef = useRef(onError);
  onReloadRef.current = onReload;
  onErrorRef.current = onError;

  const rendered = useMemo(() => {
    const catalog = createCatalog(layout.catalogId);

    const handleAction = (action: ActionPayload) => {
      if (action.name !== RELOAD_ACTION) {
        return;
      }

      const param = action.context['param'];
      const value = action.context['value'];

      if (typeof param === 'string' && param !== '') {
        onReloadRef.current?.({
          [param]: value === undefined || value === null ? '' : String(value),
        });
      }
    };

    const processor = new MessageProcessor<ReactCatalogComponent>(
      [catalog],
      handleAction,
      {
        version: '1.0',
        errorHandler: (error) => onErrorRef.current?.(error.error.message),
      },
    );

    const errors = processor.processMessagesWithErrors([
      {
        version: '1.0',
        createSurface: {
          surfaceId,
          catalogId: layout.catalogId,
          components: layout.components,
          dataModel: layout.dataModel,
        },
      },
    ]);

    for (const error of errors) {
      onErrorRef.current?.(error.error.message);
    }

    return {
      surface: processor.model.getSurface(surfaceId),
      errors: errors.map((error) => error.error.message),
    };
  }, [layout, createCatalog, surfaceId]);

  if (rendered.surface === undefined) {
    return (
      <div role="alert" className="text-sm text-destructive">
        {rendered.errors.length > 0
          ? rendered.errors.join('; ')
          : 'The A2UI surface could not be created.'}
      </div>
    );
  }

  return <A2uiSurface surface={rendered.surface} />;
}
