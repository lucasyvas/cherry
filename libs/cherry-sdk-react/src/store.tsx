/**
 * SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */

/**
 * The React store binding: a context per scope plus the `useCherryStore` hook.
 *
 * `CherryStore` is a built-in renderer — a scope whose props are its state.
 * Nested stores inherit their parent, and components bind to keys by name.
 */

import {
  createContext,
  useContext,
  useMemo,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from 'react';
import { createStore, storeState, type PlanValue, type Store } from 'cherry-sdk-js';

const StoreContext = createContext<Store | null>(null);

/** The nearest `CherryStore` scope, or `null` when there is none. */
export function useStoreScope(): Store | null {
  return useContext(StoreContext);
}

/** The nearest `CherryStore` scope, throwing when there is none. */
export function useStore(): Store {
  const store = useStoreScope();

  if (store === null) {
    throw new Error('no CherryStore in scope');
  }

  return store;
}

/**
 * Read a store key and get its setter. Re-renders only when that key changes.
 */
export function useCherryStore(key: string): [unknown, (value: unknown) => void] {
  const store = useStore();

  const value = useSyncExternalStore(
    (notify) => store.subscribe(key, notify),
    () => store.get(key),
  );

  const setValue = useMemo(() => (next: unknown) => store.set(key, next), [store, key]);

  return [value, setValue];
}

/**
 * The built-in `CherryStore` renderer: its props are the scope's keys and
 * initial values. Deeper `CherryStore` nodes inherit this scope.
 */
export function CherryStore({
  props,
  children,
}: {
  props: Record<string, PlanValue>;
  children?: ReactNode;
}) {
  const parent = useContext(StoreContext);
  const [store] = useState(() => createStore(storeState(props), parent));

  return <StoreContext.Provider value={store}>{children}</StoreContext.Provider>;
}
