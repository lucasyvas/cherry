/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */

/**
 * The rendered A2UI v1.0 surface served by Cherry: a pinned catalog id, the
 * complete flat component graph, and the composed data model (`/data` from the
 * view query, `/ui` from filter state).
 */

/** One A2UI component in the flat surface graph. */
export interface A2uiComponent {
  /** Unique component id within the surface; the root is `root`. */
  id: string;
  /** Catalog component name, e.g. `screen` or `table_row`. */
  component: string;
  /** Additional A2UI component properties. */
  [key: string]: unknown;
}

/** A materialized A2UI surface, ready to wrap in a `createSurface` message. */
export interface RenderedSurface {
  /** The pinned A2UI catalog id the surface was validated against. */
  catalogId: string;
  /** The flat A2UI component graph. */
  components: A2uiComponent[];
  /** The resolved data model. */
  dataModel: Record<string, unknown>;
}
