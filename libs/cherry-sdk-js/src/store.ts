/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */

/**
 * The Cherry client store: a tiny, framework-agnostic scope chain. A
 * `CherryStore` node creates a scope; nested stores inherit their parent's
 * keys, and components bind to keys by name.
 */

import type { PlanValue } from './types';

/** The reserved plan components that declares a scope. */
export const CHERRY_STORE = 'CherryStore';

/** A client-side store scope. */
export interface Store {
  /** Read a key, walking to the nearest scope that declares it. */
  get(key: string): unknown;
  /** Write a key in the scope that owns it. Throws for an undeclared key. */
  set(key: string, value: unknown): void;
  /** Update a key from its current value. */
  update(key: string, fn: (old: unknown) => unknown): void;
  /** Subscribe to a key; the returned function unsubscribes. */
  subscribe(key: string, notify: () => void): () => void;
  /** Create a child scope that inherits this one. */
  scope(initial: Record<string, unknown>): Store;
}

/** Build a store scope from its initial keys and an optional parent. */
export function createStore(
  initial: Record<string, unknown> = {},
  parent: Store | null = null,
): Store {
  const values = new Map(Object.entries(initial));
  const listeners = new Map<string, Set<() => void>>();

  function notify(key: string): void {
    for (const listener of listeners.get(key) ?? []) {
      listener();
    }
  }

  const store: Store = {
    get(key) {
      return values.has(key) ? values.get(key) : parent?.get(key);
    },

    set(key, value) {
      if (values.has(key)) {
        values.set(key, value);
        notify(key);
        return;
      }

      if (parent !== null) {
        parent.set(key, value);
        return;
      }

      throw new Error(`no CherryStore declares "${key}"`);
    },

    update(key, fn) {
      store.set(key, fn(store.get(key)));
    },

    subscribe(key, listener) {
      if (!values.has(key)) {
        return parent?.subscribe(key, listener) ?? (() => {});
      }

      const subscribers = listeners.get(key) ?? new Set();
      subscribers.add(listener);
      listeners.set(key, subscribers);

      return () => {
        subscribers.delete(listener);
      };
    },

    scope(childInitial) {
      return createStore(childInitial, store);
    },
  };

  return store;
}

/**
 * Extract a `CherryStore` node's initial state from its plan props. The schema
 * guarantees scalar values; anything else is ignored.
 */
export function storeState(props: Record<string, PlanValue>): Record<string, unknown> {
  const state: Record<string, unknown> = {};

  for (const [key, value] of Object.entries(props)) {
    if (value.kind === 'scalar') {
      state[key] = value.value;
    }
  }

  return state;
}
