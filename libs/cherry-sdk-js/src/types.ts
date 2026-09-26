/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

/**
 * The render plan, as produced by `cherry-sdk`'s `parseNode`. Every prop value
 * is tagged with its kind, so a nested node is unambiguous from an
 * object-shaped value.
 */

/** A primitive prop value. */
export type Scalar = string | number | boolean;

/** A tagged prop value in the render plan. */
export type PlanValue =
  | { kind: 'scalar'; value: Scalar }
  | { kind: 'node'; value: PlanNode }
  | { kind: 'array'; value: PlanValue[] }
  | { kind: 'object'; value: Record<string, PlanValue> };

/** A node in the render plan. */
export interface PlanNode {
  /** The catalogue components name. */
  type: string;
  /** The node's typed props, keyed by prop name. */
  props: Record<string, PlanValue>;
  /**
   * Bound props: a prop name mapped to a `CherryStore` key declared by an
   * enclosing store. The binder resolves the key's value into the prop instead
   * of reading it from `props`.
   */
  bind?: Record<string, string>;
  /** The node's children. */
  children: PlanNode[];
}

/** Read a scalar prop value, or `undefined` for a non-scalar/absent value. */
export function scalar(value: PlanValue | undefined): Scalar | undefined {
  return value?.kind === 'scalar' ? value.value : undefined;
}
